import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type SegmentViewDto,
  type SpeakingScoreViewDto,
  type WordTimingViewDto,
} from "../../bindings.js";

interface SpeakingPanelProps {
  activeSegment: SegmentViewDto | null;
  onPlayReference: () => void;
}

function buildF0Path(contour: (number | null)[], width: number, height: number): string {
  const len = contour.length;
  if (len === 0) return "";
  const minHz = 70;
  const maxHz = 400;
  let d = "";
  let penDown = false;
  for (let i = 0; i < len; i += 1) {
    const hz = contour[i];
    if (hz === null || hz === undefined) {
      penDown = false;
      continue;
    }
    const x = (i / Math.max(1, len - 1)) * width;
    const norm = Math.max(0, Math.min(1, (hz - minHz) / (maxHz - minHz)));
    const y = height - norm * (height - 16) - 8;
    d += `${penDown ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)} `;
    penDown = true;
  }
  return d.trim();
}

function recordingAudioUrl(recordingId: string): string {
  const path = `recording/${encodeURIComponent(recordingId)}.wav`;
  const isWindows =
    typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  return isWindows ? `http://el.localhost/${path}` : `el://${path}`;
}

function buildWaveBars(
  minmax: (number | null)[],
  width: number,
  yCenter: number,
  maxHalfH: number,
): string {
  const bins = Math.floor(minmax.length / 2);
  if (bins === 0) return "";
  const step = width / bins;
  let d = "";
  for (let i = 0; i < bins; i += 1) {
    const lo = Math.max(-1, Math.min(0, minmax[i * 2] ?? 0));
    const hi = Math.max(0, Math.min(1, minmax[i * 2 + 1] ?? 0));
    const yTop = yCenter - Math.max(0.03, hi) * maxHalfH;
    const yBot = yCenter - Math.min(-0.03, lo) * maxHalfH;
    const x = i * step + step * 0.5;
    d += `M${x.toFixed(1)},${yTop.toFixed(1)} L${x.toFixed(1)},${yBot.toFixed(1)} `;
  }
  return d.trim();
}

export function SpeakingPanel({ activeSegment, onPlayReference }: SpeakingPanelProps) {
  const { t } = useTranslation();
  const [recording, setRecording] = useState(false);
  const [level, setLevel] = useState(0);
  const [score, setScore] = useState<SpeakingScoreViewDto | null>(null);
  const [refWave, setRefWave] = useState<(number | null)[]>([]);
  const [liveWave, setLiveWave] = useState<number[]>([]);
  const [words, setWords] = useState<WordTimingViewDto[]>([]);
  const [selectedWordIdx, setSelectedWordIdx] = useState<number | null>(null);
  const [pimsleurActive, setPimsleurActive] = useState(false);
  const [errMsg, setErrMsg] = useState<string | null>(null);

  const selectedWord =
    selectedWordIdx !== null ? (words[selectedWordIdx] ?? null) : null;

  useEffect(() => {
    setSelectedWordIdx(null);
    setScore(null);
    if (activeSegment === null) {
      setWords([]);
      return;
    }
    let cancelled = false;
    void commands
      .getSegmentWords(activeSegment.id)
      .then((list) => {
        if (!cancelled) setWords(list);
      })
      .catch(() => {
        if (!cancelled) setWords([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSegment]);

  useEffect(() => {
    if (activeSegment === null) {
      setRefWave([]);
      return;
    }
    let cancelled = false;
    void commands
      .getReferenceWaveform(
        activeSegment.id,
        selectedWord?.startMs ?? null,
        selectedWord?.endMs ?? null,
      )
      .then((wave) => {
        if (!cancelled) setRefWave(wave);
      })
      .catch(() => {
        if (!cancelled) setRefWave([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSegment, selectedWord]);

  useEffect(() => {
    if (!recording) return;
    const timer = window.setInterval(() => {
      void commands.pollRecordingLevel().then((v) => {
        const amp = v ?? 0;
        setLevel(amp);
        setLiveWave((prev) => {
          const next = [...prev, Math.min(1, amp * 3.5)];
          return next.length > 400 ? next.slice(next.length - 400) : next;
        });
      });
    }, 50);
    return () => {
      window.clearInterval(timer);
    };
  }, [recording]);

  useEffect(() => {
    if (!pimsleurActive || activeSegment === null) return;
    const segDur = Math.max(
      1200,
      (activeSegment.endMs ?? 0) - (activeSegment.startMs ?? 0),
    );
    const timer = window.setInterval(() => {
      void commands.dispatchRepeatAction("segment.next");
    }, segDur * 2 + 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [pimsleurActive, activeSegment]);

  useEffect(() => {
    if (!pimsleurActive || activeSegment === null) return;
    const segDur = Math.max(
      1200,
      (activeSegment.endMs ?? 0) - (activeSegment.startMs ?? 0),
    );
    const timer = window.setInterval(() => {
      void commands.dispatchRepeatAction("segment.next");
    }, segDur * 2 + 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [pimsleurActive, activeSegment]);

  if (activeSegment === null) {
    return (
      <section className="rounded-lg border border-dashed border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-400">
        {t("speaking.noSegment")}
      </section>
    );
  }

  const handleStart = (): void => {
    setErrMsg(null);
    setScore(null);
    setLiveWave([]);
    void commands
      .startRecording()
      .then(() => {
        setRecording(true);
      })
      .catch((err: unknown) => {
        setErrMsg(err instanceof Error ? err.message : String(err));
      });
  };

  const handlePlayTarget = (): void => {
    if (selectedWord !== null) {
      void commands.playRegion(selectedWord.startMs, selectedWord.endMs).catch((err: unknown) => {
        setErrMsg(err instanceof Error ? err.message : String(err));
      });
    } else {
      onPlayReference();
    }
  };

  const handleStopAndScore = (): void => {
    setRecording(false);
    setLevel(0);
    void commands
      .stopRecordingAndScore(
        activeSegment.id,
        selectedWord?.startMs ?? null,
        selectedWord?.endMs ?? null,
      )
      .then(setScore)
      .catch((err: unknown) => {
        setErrMsg(err instanceof Error ? err.message : String(err));
      });
  };

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-zinc-200">{t("speaking.title")}</h2>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              setPimsleurActive((v) => {
                const next = !v;
                if (next) onPlayReference();
                return next;
              });
            }}
            className={`rounded px-3 py-1 text-xs font-medium ${
              pimsleurActive
                ? "bg-amber-500 text-zinc-950"
                : "border border-zinc-700 text-zinc-200 hover:bg-zinc-800"
            }`}
          >
            {pimsleurActive ? t("speaking.pimsleurStop") : t("speaking.pimsleurStart")}
          </button>
          <button
            type="button"
            onClick={handlePlayTarget}
            className="rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
          >
            {selectedWord !== null ? t("speaking.loopWord") : t("speaking.playReference")}
          </button>
          {!recording ? (
            <button
              type="button"
              onClick={handleStart}
              className="rounded bg-rose-600 px-3 py-1 text-xs font-medium text-white hover:bg-rose-500"
            >
              {t("speaking.startRecord")}
            </button>
          ) : (
            <button
              type="button"
              onClick={handleStopAndScore}
              className="rounded bg-emerald-600 px-3 py-1 text-xs font-medium text-white hover:bg-emerald-500"
            >
              {t("speaking.stopAndScore")}
            </button>
          )}
        </div>
      </div>

      <p className="rounded bg-zinc-950/70 px-3 py-2 text-sm text-zinc-200">
        {activeSegment.text.length > 0 ? activeSegment.text : t("player.noText")}
      </p>

      {words.length > 0 && (
        <div className="flex flex-col gap-2 rounded bg-zinc-950/50 p-3">
          <div className="flex items-center justify-between text-xs text-zinc-400">
            <span>{t("speaking.wordDrill")}</span>
            <button
              type="button"
              onClick={() => {
                setSelectedWordIdx(null);
                void commands.clearRegion();
              }}
              className={`rounded px-2 py-0.5 text-xs ${
                selectedWordIdx === null
                  ? "bg-sky-600 text-white"
                  : "border border-zinc-700 text-zinc-300 hover:bg-zinc-800"
              }`}
            >
              {t("speaking.fullSentence")}
            </button>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {words.map((w, idx) => (
              <button
                key={`${w.word}-${String(idx)}`}
                type="button"
                onClick={() => {
                  setSelectedWordIdx(idx);
                  void commands.playRegion(w.startMs, w.endMs).catch((err: unknown) => {
                    setErrMsg(err instanceof Error ? err.message : String(err));
                  });
                }}
                className={`rounded px-2.5 py-1 text-xs font-medium transition ${
                  selectedWordIdx === idx
                    ? "bg-amber-500 text-zinc-950"
                    : "border border-zinc-700 bg-zinc-900 text-zinc-200 hover:border-sky-500 hover:text-sky-300"
                }`}
              >
                {w.word}
              </button>
            ))}
          </div>
        </div>
      )}

      <div className="rounded bg-zinc-950/60 p-3">
        <div className="mb-1 flex items-center gap-4 text-xs text-zinc-400">
          <span>{t("speaking.waveChart")}</span>
          <span className="text-sky-400">● {t("speaking.refCurve")}</span>
          <span className="text-emerald-400">● {t("speaking.userCurve")}</span>
        </div>
        <svg viewBox="0 0 600 100" className="h-28 w-full rounded bg-zinc-900/90">
          <line x1="0" y1="50" x2="600" y2="50" stroke="#3f3f46" strokeWidth="1" />
          <path
            d={buildWaveBars(score?.refWave ?? refWave, 600, 25, 22)}
            stroke="#38bdf8"
            strokeWidth="2.5"
            strokeLinecap="round"
          />
          {recording && (() => {
            const targetMs =
              selectedWord !== null
                ? (selectedWord.endMs ?? 0) - (selectedWord.startMs ?? 0)
                : (activeSegment.endMs ?? 0) - (activeSegment.startMs ?? 0);
            const totalSlots = Math.max(20, Math.round(targetMs / 50), liveWave.length);
            const step = 600 / totalSlots;
            const livePath = liveWave
              .map((amp, idx) => {
                const h = Math.max(0.03, Math.min(1, amp)) * 22;
                const x = idx * step + step * 0.5;
                return `M${x.toFixed(1)},${(75 - h).toFixed(1)} L${x.toFixed(1)},${(75 + h).toFixed(1)}`;
              })
              .join(" ");
            const cursorX = Math.min(600, liveWave.length * step);
            return (
              <>
                <path
                  d={livePath}
                  stroke="#34d399"
                  strokeWidth="2.5"
                  strokeLinecap="round"
                />
                <line
                  x1={cursorX}
                  y1="0"
                  x2={cursorX}
                  y2="100"
                  stroke="#f43f5e"
                  strokeWidth="1.5"
                />
              </>
            );
          })()}
          {!recording && score !== null && (
            <path
              d={buildWaveBars(score.userWave, 600, 75, 22)}
              stroke="#34d399"
              strokeWidth="2.5"
              strokeLinecap="round"
            />
          )}
        </svg>
        {score === null && !recording && (
          <p className="mt-1.5 text-center text-xs text-zinc-500">
            {t("speaking.wavePending")}
          </p>
        )}
      </div>

      {recording && (
        <div className="flex items-center gap-3 text-xs text-zinc-400">
          <span>{t("speaking.micLevel")}</span>
          <div className="h-2 flex-1 overflow-hidden rounded bg-zinc-800">
            <div
              className="h-full bg-emerald-500 transition-all"
              style={{ width: `${String(Math.min(100, Math.round(level * 300)))}%` }}
            />
          </div>
        </div>
      )}

      {errMsg !== null && (
        <p className="rounded border border-rose-800 bg-rose-950/40 px-3 py-2 text-xs text-rose-300">
          {errMsg}
        </p>
      )}

      {score !== null && (
        <div className="flex flex-col gap-3 rounded-md border border-zinc-800 bg-zinc-950/70 p-3">
          <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-5">
            <div className="rounded bg-zinc-900 p-2">
              <div className="text-zinc-400">{t("speaking.overall")}</div>
              <div className="text-lg font-semibold text-emerald-400">
                {Math.round(score.overall ?? 0)}
              </div>
            </div>
            <div className="rounded bg-zinc-900 p-2">
              <div className="text-zinc-400">{t("speaking.intonation")}</div>
              <div className="text-base font-medium text-sky-400">
                {Math.round(score.intonation ?? 0)}
              </div>
            </div>
            <div className="rounded bg-zinc-900 p-2">
              <div className="text-zinc-400">{t("speaking.fluency")}</div>
              <div className="text-base font-medium text-zinc-200">
                {Math.round(score.fluency ?? 0)}
              </div>
            </div>
            <div className="rounded bg-zinc-900 p-2">
              <div className="text-zinc-400">{t("speaking.volume")}</div>
              <div className="text-base font-medium text-zinc-200">
                {Math.round(score.volume ?? 0)}
              </div>
            </div>
            <div className="rounded bg-zinc-900 p-2">
              <div className="text-zinc-400">{t("speaking.completeness")}</div>
              <div className="text-base font-medium text-zinc-200">
                {Math.round(score.completeness ?? 0)}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-3 rounded bg-zinc-950/50 px-3 py-2 text-xs text-zinc-300">
            <span>{t("speaking.playMine")}</span>
            <audio
              controls
              src={recordingAudioUrl(score.recordingId)}
              className="h-8 flex-1"
            />
          </div>

          <div>
            <div className="mb-1 flex items-center gap-4 text-xs text-zinc-400">
              <span>{t("speaking.f0Chart")}</span>
              <span className="text-sky-400">● {t("speaking.refCurve")}</span>
              <span className="text-emerald-400">● {t("speaking.userCurve")}</span>
            </div>
            <svg viewBox="0 0 600 120" className="h-32 w-full rounded bg-zinc-900/90">
              <path
                d={buildF0Path(score.refF0, 600, 120)}
                fill="none"
                stroke="#38bdf8"
                strokeWidth="2"
              />
              <path
                d={buildF0Path(score.userF0, 600, 120)}
                fill="none"
                stroke="#34d399"
                strokeWidth="2"
              />
            </svg>
          </div>
        </div>
      )}
    </section>
  );
}
