import {
  Activity,
  Cloud,
  Cpu,
  Download,
  History,
  MessageSquare,
  Mic,
  Pause,
  Play,
  Radio,
  Repeat,
  SkipBack,
  SkipForward,
  Sparkles,
  Square,
  Target,
  Trash2,
  X,
} from "lucide-react";
import { type RefObject, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type AzurePronunciationDto,
  type CtcGopScoreDto,
  type DictationCheckDto,
  type RecordingHistoryViewDto,
  type SegmentViewDto,
  type SpeakingScoreViewDto,
  type WordTimingViewDto,
} from "../../bindings.js";
import { askAiProsodyMarks, askAiSpeakingCoach, formatAiError } from "../ai/aiClient.js";
import { AiRoleplayDrawer } from "./AiRoleplayDrawer.js";
import { lookupPhonemeDrill } from "./phonemeDrills.js";

const SPEED_PRESETS = [0.5, 0.75, 0.85, 1.0, 1.25, 1.5] as const;

interface SpeakingPanelProps {
  activeSegment: SegmentViewDto | null;
  playbackRate: number;
  isPlaying: boolean;
  playbackPhase: string;
  playheadMsRef: RefObject<number>;
  onRateChange: (rate: number) => void;
  onTogglePlay: () => void;
  onPlayFromStart: () => void;
  onPrevSegment: () => void;
  onNextSegment: () => void;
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

export function SpeakingPanel({
  activeSegment,
  playbackRate,
  isPlaying,
  playbackPhase,
  playheadMsRef,
  onRateChange,
  onTogglePlay,
  onPlayFromStart,
  onPrevSegment,
  onNextSegment,
}: SpeakingPanelProps) {
  const { t } = useTranslation();
  const [recording, setRecording] = useState(false);
  const [scoring, setScoring] = useState(false);
  const [shadowing, setShadowing] = useState(false);
  const [savedId, setSavedId] = useState<string | null>(null);
  const [score, setScore] = useState<SpeakingScoreViewDto | null>(null);
  const [refWave, setRefWave] = useState<(number | null)[]>([]);
  const [words, setWords] = useState<WordTimingViewDto[]>([]);
  const [selectedWordIdx, setSelectedWordIdx] = useState<number | null>(null);
  const [pimsleurActive, setPimsleurActive] = useState(false);
  const [waveOverlay, setWaveOverlay] = useState(false);
  const [showScoreDetails, setShowScoreDetails] = useState(false);
  const [kidMode, setKidMode] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.speaking.kidMode") === "1";
    } catch {
      return false;
    }
  });
  const [inspectedWordIdx, setInspectedWordIdx] = useState<number | null>(null);
  const [abComparePhase, setAbComparePhase] = useState<"off" | "ref" | "user">("off");
  const [errMsg, setErrMsg] = useState<string | null>(null);
  const [aiProsodyMap, setAiProsodyMap] = useState<Record<string, string>>({});
  const [aiProsodyLoading, setAiProsodyLoading] = useState(false);
  const [aiCoachMap, setAiCoachMap] = useState<Record<string, string>>({});
  const [aiCoachLoading, setAiCoachLoading] = useState(false);
  const [aiErrMsg, setAiErrMsg] = useState<string | null>(null);
  const [vadAutoStop, setVadAutoStop] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.speaking.vad") === "1";
    } catch {
      return false;
    }
  });
  const [recHistory, setRecHistory] = useState<RecordingHistoryViewDto[]>([]);
  const [showRecHistory, setShowRecHistory] = useState(false);
  const [showRoleplay, setShowRoleplay] = useState(false);
  const [inputDevices, setInputDevices] = useState<string[]>([]);
  const [selectedMic, setSelectedMic] = useState<string>(() => {
    try {
      return window.localStorage.getItem("echoloop.speaking.mic") ?? "";
    } catch {
      return "";
    }
  });
  const [selectedPhoneme, setSelectedPhoneme] = useState<string | null>(null);
  const [gopResult, setGopResult] = useState<CtcGopScoreDto | null>(null);
  const [gopDiff, setGopDiff] = useState<DictationCheckDto | null>(null);
  const [gopLoading, setGopLoading] = useState(false);
  const [azureResult, setAzureResult] = useState<AzurePronunciationDto | null>(null);
  const [azureLoading, setAzureLoading] = useState(false);
  const [dubNotice, setDubNotice] = useState<string | null>(null);

  const vadSpokeRef = useRef(false);
  const vadSilenceTicksRef = useRef(0);
  const stopAndScoreRef = useRef<() => void>(() => {});

  const userAudioRef = useRef<HTMLAudioElement | null>(null);

  const playCursorLineRef = useRef<SVGLineElement | null>(null);
  const liveWavePathRef = useRef<SVGPathElement | null>(null);
  const liveCursorLineRef = useRef<SVGLineElement | null>(null);
  const levelBarRef = useRef<HTMLDivElement | null>(null);
  const liveWaveBufRef = useRef<number[]>([]);

  const selectedWord =
    selectedWordIdx !== null ? (words[selectedWordIdx] ?? null) : null;
  const hasWordRegionRef = useRef(false);
  hasWordRegionRef.current = selectedWord !== null;
  const isRecordingRef = useRef(false);
  isRecordingRef.current = recording;
  const activeSegmentId = activeSegment?.id ?? null;
  const activeSegmentStartMs = activeSegment?.startMs ?? 0;
  const activeSegmentEndMs = activeSegment?.endMs ?? 0;
  const selectedWordStartMs = selectedWord?.startMs ?? null;
  const selectedWordEndMs = selectedWord?.endMs ?? null;

  useEffect(() => {
    void commands
      .listInputDevices()
      .then(setInputDevices)
      .catch(() => {});
  }, []);

  useEffect(() => {
    return () => {
      if (isRecordingRef.current) {
        void commands.cancelRecording();
      }
      if (hasWordRegionRef.current) {
        void commands.clearRegion();
      }
    };
  }, []);

  useEffect(() => {
    if (isRecordingRef.current) {
      setRecording(false);
      setShadowing(false);
      void commands.cancelRecording();
    }
    setSelectedWordIdx(null);
    setInspectedWordIdx(null);
    setSelectedPhoneme(null);
    setScore(null);
    setGopResult(null);
    setGopDiff(null);
    setAzureResult(null);
    setAiErrMsg(null);
    setAbComparePhase("off");
    if (activeSegmentId === null) {
      setWords([]);
      setRecHistory([]);
      return;
    }
    let cancelled = false;
    void commands
      .getSegmentWords(activeSegmentId)
      .then((list) => {
        if (!cancelled) setWords(list);
      })
      .catch(() => {
        if (!cancelled) setWords([]);
      });
    void commands
      .listSegmentRecordings(activeSegmentId)
      .then((rows) => {
        if (!cancelled) setRecHistory(rows);
      })
      .catch(() => {
        if (!cancelled) setRecHistory([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSegmentId]);

  useEffect(() => {
    if (activeSegmentId === null) {
      setRefWave([]);
      return;
    }
    let cancelled = false;
    void commands
      .getReferenceWaveform(activeSegmentId, selectedWordStartMs, selectedWordEndMs)
      .then((wave) => {
        if (!cancelled) setRefWave(wave);
      })
      .catch(() => {
        if (!cancelled) setRefWave([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeSegmentId, selectedWordStartMs, selectedWordEndMs]);

  useEffect(() => {
    if (!recording) return;
    vadSpokeRef.current = false;
    vadSilenceTicksRef.current = 0;
    let inFlight = false;
    let cancelled = false;
    let autoStopped = false;
    const targetMs =
      selectedWordStartMs !== null && selectedWordEndMs !== null
        ? selectedWordEndMs - selectedWordStartMs
        : activeSegmentEndMs - activeSegmentStartMs;

    const timer = window.setInterval(() => {
      if (inFlight || cancelled) return;
      inFlight = true;
      void commands
        .pollRecordingLevel()
        .then((v) => {
          if (cancelled) return;
          const amp = v ?? 0;
          if (levelBarRef.current !== null) {
            levelBarRef.current.style.width = `${String(Math.min(100, Math.round(amp * 300)))}%`;
          }
          const buf = liveWaveBufRef.current;
          buf.push(Math.min(1, amp * 3.5));
          if (buf.length > 400) {
            buf.splice(0, buf.length - 400);
          }
          const totalSlots = Math.max(20, Math.round(targetMs / 50), buf.length);
          const step = 600 / totalSlots;
          const yBase = waveOverlay ? 50 : 75;
          const maxH = waveOverlay ? 42 : 22;
          let d = "";
          for (let idx = 0; idx < buf.length; idx += 1) {
            const h = Math.max(0.03, Math.min(1, buf[idx] ?? 0)) * maxH;
            const x = idx * step + step * 0.5;
            d += `M${x.toFixed(1)},${(yBase - h).toFixed(1)} L${x.toFixed(1)},${(yBase + h).toFixed(1)} `;
          }
          if (liveWavePathRef.current !== null) {
            liveWavePathRef.current.setAttribute("d", d.trim());
          }
          if (liveCursorLineRef.current !== null) {
            const cx = Math.min(600, buf.length * step);
            liveCursorLineRef.current.setAttribute("x1", cx.toFixed(1));
            liveCursorLineRef.current.setAttribute("x2", cx.toFixed(1));
          }
          if (vadAutoStop && !autoStopped) {
            if (amp > 0.032) {
              vadSpokeRef.current = true;
              vadSilenceTicksRef.current = 0;
            } else if (vadSpokeRef.current) {
              vadSilenceTicksRef.current += 1;
              if (vadSilenceTicksRef.current >= 23) {
                autoStopped = true;
                stopAndScoreRef.current();
              }
            }
          }
        })
        .finally(() => {
          inFlight = false;
        });
    }, 60);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [
    recording,
    vadAutoStop,
    waveOverlay,
    activeSegmentStartMs,
    activeSegmentEndMs,
    selectedWordStartMs,
    selectedWordEndMs,
  ]);

  useEffect(() => {
    if (!pimsleurActive || activeSegmentId === null) return;
    const segDur = Math.max(1200, activeSegmentEndMs - activeSegmentStartMs);
    const timer = window.setInterval(() => {
      void commands.dispatchRepeatAction("segment.next");
    }, (segDur * 2) / Math.max(0.3, playbackRate) + 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [pimsleurActive, activeSegmentId, activeSegmentStartMs, activeSegmentEndMs, playbackRate]);

  useEffect(() => {
    const line = playCursorLineRef.current;
    if (!isPlaying || activeSegmentId === null) {
      if (line !== null) line.style.display = "none";
      return;
    }
    const targetStart = selectedWordStartMs ?? activeSegmentStartMs;
    const targetEnd = selectedWordEndMs ?? activeSegmentEndMs;
    const span = Math.max(1, targetEnd - targetStart);
    let raf = 0;
    const tick = (): void => {
      const el = playCursorLineRef.current;
      if (el !== null) {
        const pos = playheadMsRef.current;
        if (pos >= targetStart && pos <= targetEnd) {
          const x = (((pos - targetStart) / span) * 600).toFixed(1);
          el.style.display = "";
          el.setAttribute("x1", x);
          el.setAttribute("x2", x);
        } else {
          el.style.display = "none";
        }
      }
      raf = window.requestAnimationFrame(tick);
    };
    raf = window.requestAnimationFrame(tick);
    return () => {
      window.cancelAnimationFrame(raf);
    };
  }, [
    isPlaying,
    activeSegmentId,
    activeSegmentStartMs,
    activeSegmentEndMs,
    selectedWordStartMs,
    selectedWordEndMs,
    playheadMsRef,
  ]);

  useEffect(() => {
    if (abComparePhase !== "ref" || activeSegmentId === null) return;
    if (selectedWordStartMs !== null && selectedWordEndMs !== null) {
      void commands.playRegion(selectedWordStartMs, selectedWordEndMs);
    } else {
      onPlayFromStart();
    }
    const spanMs =
      selectedWordStartMs !== null && selectedWordEndMs !== null
        ? Math.max(300, selectedWordEndMs - selectedWordStartMs)
        : Math.max(400, activeSegmentEndMs - activeSegmentStartMs);
    const waitMs = Math.round(spanMs / Math.max(0.3, playbackRate)) + 350;
    const timer = window.setTimeout(() => {
      setAbComparePhase("user");
      const audioEl = userAudioRef.current;
      if (audioEl !== null) {
        audioEl.currentTime = 0;
        void audioEl.play().catch(() => {
          setAbComparePhase("off");
        });
      } else {
        setAbComparePhase("off");
      }
    }, waitMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [
    abComparePhase,
    activeSegmentId,
    activeSegmentStartMs,
    activeSegmentEndMs,
    selectedWordStartMs,
    selectedWordEndMs,
    playbackRate,
    onPlayFromStart,
  ]);

  const refWaveData = score?.refWave ?? refWave;
  const refWavePath = useMemo(
    () => buildWaveBars(refWaveData, 600, waveOverlay ? 50 : 25, waveOverlay ? 42 : 22),
    [refWaveData, waveOverlay],
  );
  const userWaveData = score?.userWave ?? null;
  const userWavePath = useMemo(
    () =>
      userWaveData !== null
        ? buildWaveBars(userWaveData, 600, waveOverlay ? 50 : 75, waveOverlay ? 42 : 22)
        : "",
    [userWaveData, waveOverlay],
  );
  const refF0Data = score?.refF0 ?? null;
  const userF0Data = score?.userF0 ?? null;
  const refF0Path = useMemo(
    () => (refF0Data !== null ? buildF0Path(refF0Data, 600, 120) : ""),
    [refF0Data],
  );
  const userF0Path = useMemo(
    () => (userF0Data !== null ? buildF0Path(userF0Data, 600, 120) : ""),
    [userF0Data],
  );

  if (activeSegment === null) {
    return (
      <section className="rounded-lg border border-dashed border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-400">
        {t("speaking.noSegment")}
      </section>
    );
  }

  const handleStart = (withShadowing: boolean): void => {
    if (scoring) return;
    setErrMsg(null);
    setScore(null);
    setAbComparePhase("off");
    setPimsleurActive(false);
    liveWaveBufRef.current = [];
    if (liveWavePathRef.current !== null) liveWavePathRef.current.setAttribute("d", "");
    if (levelBarRef.current !== null) levelBarRef.current.style.width = "0%";
    setShadowing(withShadowing);
    if (!withShadowing && isPlaying) {
      onTogglePlay();
    }
    void commands
      .startRecording(selectedMic.trim().length > 0 ? selectedMic : null)
      .then(() => {
        setRecording(true);
        if (withShadowing) {
          if (selectedWord !== null) {
            void commands
              .playRegion(selectedWord.startMs, selectedWord.endMs)
              .catch((err: unknown) => {
                setErrMsg(err instanceof Error ? err.message : String(err));
              });
          } else {
            onPlayFromStart();
          }
        }
      })
      .catch((err: unknown) => {
        setShadowing(false);
        setErrMsg(err instanceof Error ? err.message : String(err));
      });
  };

  const handlePlayPause = (): void => {
    if (isPlaying) {
      onTogglePlay();
      return;
    }
    if (playbackPhase === "pausedPlaying" || playbackPhase === "pausedAfterWait") {
      onTogglePlay();
      return;
    }
    if (selectedWord !== null) {
      void commands.playRegion(selectedWord.startMs, selectedWord.endMs).catch((err: unknown) => {
        setErrMsg(err instanceof Error ? err.message : String(err));
      });
    } else {
      onPlayFromStart();
    }
  };

  const handleStopAndScore = (): void => {
    setRecording(false);
    setShadowing(false);
    setScoring(true);
    if (isPlaying) {
      onTogglePlay();
    }
    void commands
      .stopRecordingAndScore(
        activeSegment.id,
        selectedWord?.startMs ?? null,
        selectedWord?.endMs ?? null,
      )
      .then((res) => {
        setScore(res);
        void commands
          .listSegmentRecordings(activeSegment.id)
          .then(setRecHistory)
          .catch(() => {});
      })
      .catch((err: unknown) => {
        setErrMsg(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        setScoring(false);
      });
  };
  stopAndScoreRef.current = handleStopAndScore;

  const handleCancelRecording = (): void => {
    setRecording(false);
    setShadowing(false);
    if (isPlaying) {
      onTogglePlay();
    }
    void commands.cancelRecording();
  };

  const playBtnLabel = isPlaying
    ? t("speaking.pauseReference")
    : playbackPhase === "pausedPlaying" || playbackPhase === "pausedAfterWait"
      ? t("speaking.resumeReference")
      : selectedWord !== null
        ? t("speaking.loopWord")
        : t("speaking.playReference");

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <h2 className="text-sm font-semibold text-zinc-200">{t("speaking.title")}</h2>
          <div className="el-group">
            <button
              type="button"
              disabled={recording || scoring}
              onClick={onPrevSegment}
              className="el-group-btn"
            >
              <SkipBack className="h-3.5 w-3.5" strokeWidth={1.85} />
              {t("player.prevSegment")}
            </button>
            <button
              type="button"
              disabled={recording || scoring}
              onClick={onNextSegment}
              className="el-group-btn"
            >
              {t("player.nextSegment")}
              <SkipForward className="h-3.5 w-3.5" strokeWidth={1.85} />
            </button>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="el-group">
            <span className="px-2 text-[11px] text-zinc-400">{t("speaking.speed")}</span>
            {SPEED_PRESETS.map((r) => {
              const active = Math.abs(playbackRate - r) < 0.02;
              return (
                <button
                  key={String(r)}
                  type="button"
                  data-active={active}
                  onClick={() => {
                    onRateChange(r);
                  }}
                  className="el-group-btn px-2 text-[11px]"
                >
                  {r}x
                </button>
              );
            })}
          </div>
          {inputDevices.length > 0 && (
            <select
              aria-label="选择录音麦克风"
              value={selectedMic}
              disabled={recording || scoring}
              onChange={(e) => {
                const v = e.target.value;
                setSelectedMic(v);
                try {
                  window.localStorage.setItem("echoloop.speaking.mic", v);
                } catch {
                  // ignore
                }
              }}
              className="h-8 max-w-40 truncate rounded-lg border border-zinc-700 bg-zinc-950 px-2 text-[11px] text-zinc-200"
            >
              <option value="">默认麦克风</option>
              {inputDevices.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
            </select>
          )}
          <button
            type="button"
            onClick={() => {
              setVadAutoStop((v) => {
                const next = !v;
                try {
                  window.localStorage.setItem("echoloop.speaking.vad", next ? "1" : "0");
                } catch {
                  // ignore
                }
                return next;
              });
            }}
            title="检测到说话后停顿约 1.4 秒自动停止并评分"
            className={`el-btn ${vadAutoStop ? "el-btn-primary" : ""}`}
          >
            <Activity className="h-3.5 w-3.5" strokeWidth={1.85} />
            {vadAutoStop ? "VAD 自动停录：开" : "VAD 自动停录"}
          </button>
          <button
            type="button"
            onClick={() => {
              setShowRecHistory((v) => !v);
            }}
            className={`el-btn ${showRecHistory ? "el-btn-primary" : ""}`}
          >
            <History className="h-3.5 w-3.5" strokeWidth={1.85} />
            录音历史 ({recHistory.length})
          </button>
          <button
            type="button"
            onClick={() => {
              setShowRoleplay((v) => !v);
            }}
            className={`el-btn ${showRoleplay ? "el-btn-primary" : "el-btn-accent-soft"}`}
          >
            <MessageSquare className="h-3.5 w-3.5" strokeWidth={1.85} />
            AI 情景对话
          </button>
          <button
            type="button"
            title="将当前素材已录制的全部句段拼接导出为一个完整 WAV 配音文件"
            onClick={() => {
              setDubNotice(null);
              void commands.pickSaveWav().then((outPath) => {
                if (outPath === null) return;
                void commands
                  .exportWorkspaceDubbing(outPath, 400)
                  .then((count) => {
                    setDubNotice(`✓ 已拼接导出 ${String(count)} 句个人配音至 ${outPath}`);
                  })
                  .catch((err: unknown) => {
                    setDubNotice(`× 导出配音失败：${formatAiError(err)}`);
                  });
              });
            }}
            className="el-btn"
          >
            <Download className="h-3.5 w-3.5" strokeWidth={1.85} />
            导出全文配音
          </button>
          <button
            type="button"
            onClick={() => {
              setKidMode((v) => {
                const next = !v;
                try {
                  window.localStorage.setItem("echoloop.speaking.kidMode", next ? "1" : "0");
                } catch {
                  // ignore storage errors
                }
                return next;
              });
            }}
            className={`el-btn ${kidMode ? "el-btn-amber" : ""}`}
          >
            <Sparkles className="h-3.5 w-3.5" strokeWidth={1.85} />
            {kidMode ? "儿童模式：开" : "儿童模式"}
          </button>
          <button
            type="button"
            onClick={() => {
              setPimsleurActive((v) => {
                const next = !v;
                if (next) onPlayFromStart();
                else if (isPlaying) onTogglePlay();
                return next;
              });
            }}
            className={`el-btn ${pimsleurActive ? "el-btn-amber" : ""}`}
          >
            <Repeat className="h-3.5 w-3.5" strokeWidth={1.85} />
            {pimsleurActive ? t("speaking.pimsleurStop") : t("speaking.pimsleurStart")}
          </button>
          <button
            type="button"
            onClick={handlePlayPause}
            className={`el-btn ${isPlaying ? "el-btn-amber" : ""}`}
          >
            {isPlaying ? (
              <Pause className="h-3.5 w-3.5 fill-current" strokeWidth={1.85} />
            ) : (
              <Play className="h-3.5 w-3.5 fill-current" strokeWidth={1.85} />
            )}
            {playBtnLabel}
          </button>
          {!recording ? (
            <>
              <button
                type="button"
                disabled={scoring}
                onClick={() => {
                  handleStart(true);
                }}
                className="el-btn el-btn-primary"
              >
                <Radio className="h-3.5 w-3.5" strokeWidth={1.85} />
                {scoring ? "评分中..." : t("speaking.shadowStart")}
              </button>
              <button
                type="button"
                disabled={scoring}
                onClick={() => {
                  handleStart(false);
                }}
                className="el-btn el-btn-danger"
              >
                <Mic className="h-3.5 w-3.5" strokeWidth={1.85} />
                {t("speaking.startRecord")}
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                onClick={handleCancelRecording}
                className="el-btn"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.85} />
                取消
              </button>
              <button
                type="button"
                onClick={handleStopAndScore}
                className="el-btn el-btn-play"
              >
                <Square className="h-3.5 w-3.5 fill-current" strokeWidth={1.85} />
                {t("speaking.stopAndScore")}
              </button>
            </>
          )}
        </div>
      </div>

      {dubNotice !== null && (
        <div className="flex items-center justify-between rounded border border-emerald-800/60 bg-emerald-950/30 px-3 py-1.5 text-xs text-emerald-200">
          <span>{dubNotice}</span>
          <button
            type="button"
            onClick={() => {
              setDubNotice(null);
            }}
            className="text-emerald-400 hover:underline"
          >
            关闭
          </button>
        </div>
      )}

      {showRoleplay && <AiRoleplayDrawer contextSentence={activeSegment.text} />}

      {showRecHistory && (
        <div className="flex flex-col gap-2 rounded-md border border-zinc-800 bg-zinc-950/75 p-3 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="font-semibold text-zinc-200">
              本句录音历史与进步对比（共 {recHistory.length} 次）
            </span>
            {recHistory.length >= 2 && (() => {
              const latest = Math.round(recHistory[0]?.overall ?? 0);
              const first = Math.round(recHistory[recHistory.length - 1]?.overall ?? 0);
              const delta = latest - first;
              return (
                <span className={delta >= 0 ? "text-emerald-400" : "text-amber-300"}>
                  首次 {first} 分 → 最新 {latest} 分（{delta >= 0 ? `+${String(delta)}` : String(delta)}）
                </span>
              );
            })()}
          </div>
          {recHistory.length === 0 ? (
            <p className="text-zinc-500">本句暂无历史录音，完成一次跟读评分后自动记录。</p>
          ) : (
            <div className="flex max-h-52 flex-col gap-1.5 overflow-y-auto">
              {recHistory.map((item, idx) => (
                <div
                  key={item.recordingId}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-zinc-800/80 bg-zinc-900/60 px-2.5 py-1.5"
                >
                  <div className="flex items-center gap-2">
                    <span className="rounded bg-zinc-800 px-1.5 py-0.5 font-mono text-[11px] text-zinc-300">
                      #{recHistory.length - idx}
                    </span>
                    <span className="font-semibold text-emerald-400">
                      {Math.round(item.overall ?? 0)} 分
                    </span>
                    <span className="text-zinc-500">
                      {new Date((item.createdAt ?? 0) * 1000).toLocaleString("zh-CN", {
                        month: "2-digit",
                        day: "2-digit",
                        hour: "2-digit",
                        minute: "2-digit",
                      })}
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <audio
                      controls
                      src={recordingAudioUrl(item.recordingId)}
                      className="h-7 w-48"
                    />
                    <button
                      type="button"
                      title="删除这条录音"
                      onClick={() => {
                        void commands.deleteRecording(item.recordingId).then(() => {
                          setRecHistory((prev) =>
                            prev.filter((r) => r.recordingId !== item.recordingId),
                          );
                        });
                      }}
                      className="rounded p-1 text-zinc-500 hover:bg-zinc-800 hover:text-rose-400"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      <div className="flex flex-col gap-2 rounded bg-zinc-950/70 px-3 py-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-sm text-zinc-200">
            {activeSegment.text.length > 0 ? activeSegment.text : t("player.noText")}
          </p>
          {activeSegment.text.trim().length > 0 && (
            <button
              type="button"
              disabled={aiProsodyLoading}
              onClick={() => {
                setAiErrMsg(null);
                setAiProsodyLoading(true);
                void askAiProsodyMarks(activeSegment.text)
                  .then((txt) => {
                    setAiProsodyMap((prev) => ({ ...prev, [activeSegment.id]: txt }));
                  })
                  .catch((err: unknown) => {
                    setAiErrMsg(formatAiError(err));
                  })
                  .finally(() => {
                    setAiProsodyLoading(false);
                  });
              }}
              className="el-btn el-btn-sm el-btn-accent-soft disabled:opacity-40"
            >
              <Sparkles className="h-3.5 w-3.5" strokeWidth={1.85} />
              {aiProsodyLoading ? "AI 标注中..." : "AI 标注重音与连读"}
            </button>
          )}
        </div>
        {aiProsodyMap[activeSegment.id] !== undefined && (
          <div className="rounded border border-sky-800/60 bg-sky-950/25 px-2.5 py-1.5 text-xs leading-relaxed whitespace-pre-wrap text-sky-100">
            {aiProsodyMap[activeSegment.id]}
          </div>
        )}
        {aiErrMsg !== null && (
          <p className="text-xs text-rose-300">{aiErrMsg}</p>
        )}
      </div>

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
                disabled={recording || scoring}
                onClick={() => {
                  setSelectedWordIdx(idx);
                  void commands.playRegion(w.startMs, w.endMs).catch((err: unknown) => {
                    setErrMsg(err instanceof Error ? err.message : String(err));
                  });
                }}
                className={`rounded px-2.5 py-1 text-xs font-medium transition disabled:opacity-50 ${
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
        <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
          <div className="flex items-center gap-4">
            <span>{t("speaking.waveChart")}</span>
            <span className="text-sky-400">● {t("speaking.refCurve")}</span>
            <span className="text-emerald-400">● {t("speaking.userCurve")}</span>
          </div>
          <button
            type="button"
            onClick={() => {
              setWaveOverlay((v) => !v);
            }}
            className="rounded border border-zinc-700 px-2 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-800"
          >
            {waveOverlay ? t("speaking.waveSplit") : t("speaking.waveOverlay")}
          </button>
        </div>
        <svg viewBox="0 0 600 100" className="h-28 w-full rounded bg-zinc-900/90">
          <line x1="0" y1="50" x2="600" y2="50" stroke="#3f3f46" strokeWidth="1" />
          <path
            d={refWavePath}
            stroke="#38bdf8"
            strokeOpacity={waveOverlay ? 0.7 : 1}
            strokeWidth="2.5"
            strokeLinecap="round"
          />
          <line
            ref={playCursorLineRef}
            x1="0"
            y1="0"
            x2="0"
            y2={waveOverlay ? "100" : "50"}
            stroke="#f59e0b"
            strokeWidth="1.5"
            style={{ display: "none" }}
          />
          {recording && (
            <>
              <path
                ref={liveWavePathRef}
                d=""
                stroke="#34d399"
                strokeOpacity={waveOverlay ? 0.75 : 1}
                strokeWidth="2.5"
                strokeLinecap="round"
              />
              <line
                ref={liveCursorLineRef}
                x1="0"
                y1="0"
                x2="0"
                y2="100"
                stroke="#f43f5e"
                strokeWidth="1.5"
              />
            </>
          )}
          {!recording && score !== null && (
            <path
              d={userWavePath}
              stroke="#34d399"
              strokeOpacity={waveOverlay ? 0.75 : 1}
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
        <div className="flex flex-col gap-1.5">
          {shadowing && (
            <p className="rounded border border-sky-800/70 bg-sky-950/40 px-3 py-1.5 text-xs text-sky-300">
              {t("speaking.shadowHint")}
            </p>
          )}
          <div className="flex items-center gap-3 text-xs text-zinc-400">
            <span>{t("speaking.micLevel")}</span>
            <div className="h-2 flex-1 overflow-hidden rounded bg-zinc-800">
              <div
                ref={levelBarRef}
                className="h-full bg-emerald-500 transition-[width] duration-75"
                style={{ width: "0%" }}
              />
            </div>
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
          <div className="flex flex-wrap items-center gap-3 rounded bg-zinc-950/50 px-3 py-2 text-xs text-zinc-300">
            <button type="button" className="el-btn el-btn-sm el-btn-accent-soft"
              disabled={savedId === activeSegment.id}
              onClick={() => {
                void commands.starHardSentence(activeSegment.id, activeSegment.text, "speaking")
                  .then(() => { setSavedId(activeSegment.id); })
                  .catch(() => { setErrMsg(t("library.saveFailed")); });
              }}>{t(savedId === activeSegment.id ? "library.saved" : "library.save")}</button>
            <span>{t("speaking.playMine")}</span>
            <audio
              ref={userAudioRef}
              controls
              src={recordingAudioUrl(score.recordingId)}
              onEnded={() => {
                if (abComparePhase === "user") {
                  window.setTimeout(() => {
                    setAbComparePhase((prev) => (prev === "user" ? "ref" : prev));
                  }, 350);
                }
              }}
              className="h-8 flex-1"
            />
            <button
              type="button"
              onClick={() => {
                if (abComparePhase === "off") {
                  setAbComparePhase("ref");
                } else {
                  setAbComparePhase("off");
                  if (userAudioRef.current !== null) {
                    userAudioRef.current.pause();
                  }
                  if (isPlaying) {
                    onTogglePlay();
                  }
                }
              }}
              className={`el-btn el-btn-sm ${abComparePhase !== "off" ? "el-btn-amber" : "el-btn-accent-soft"}`}
            >
              <Repeat className="h-3.5 w-3.5" strokeWidth={1.85} />
              {abComparePhase === "off"
                ? "原音 ↔ 录音交替对比"
                : abComparePhase === "ref"
                  ? "停止（播放原音中）"
                  : "停止（播放录音中）"}
            </button>
          </div>

          <div>
            <div className="mb-1 flex items-center gap-4 text-xs text-zinc-400">
              <span>{t("speaking.f0Chart")}</span>
              <span className="text-sky-400">● {t("speaking.refCurve")}</span>
              <span className="text-emerald-400">● {t("speaking.userCurve")}</span>
            </div>
            <svg viewBox="0 0 600 120" className="h-32 w-full rounded bg-zinc-900/90">
              <path
                d={refF0Path}
                fill="none"
                stroke="#38bdf8"
                strokeWidth="2"
              />
              <path
                d={userF0Path}
                fill="none"
                stroke="#34d399"
                strokeWidth="2"
              />
            </svg>
          </div>

          {score.wordScores.length > 0 && (() => {
            const weakest = score.wordScores.reduce(
              (best, cur, i) =>
                (cur.score ?? 100) < (best.item?.score ?? 101) ? { idx: i, item: cur } : best,
              { idx: -1, item: null as (typeof score.wordScores)[number] | null },
            );
            const activeInspected =
              inspectedWordIdx !== null
                ? (score.wordScores[inspectedWordIdx] ?? null)
                : weakest.item;
            return (
              <div className="flex flex-col gap-2 rounded-md border border-zinc-800/80 bg-zinc-900/60 p-2.5 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-zinc-200">
                    逐词发音诊断（点击单词查看音素得分并强化跟读）
                  </span>
                  {weakest.item !== null && (
                    <button
                      type="button"
                      onClick={() => {
                        const w = weakest.item;
                        if (w === null) return;
                        setInspectedWordIdx(weakest.idx);
                        const matchIdx = words.findIndex(
                          (item) => item.word.toLowerCase() === w.word.toLowerCase(),
                        );
                        if (matchIdx >= 0) setSelectedWordIdx(matchIdx);
                        void commands.playRegion(w.startMs, w.endMs);
                      }}
                      className="el-btn el-btn-sm el-btn-amber"
                    >
                      <Target className="h-3.5 w-3.5" strokeWidth={1.85} />
                      强化最弱词：{weakest.item.word}
                    </button>
                  )}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {score.wordScores.map((ws, wIdx) => {
                    const s = Math.round(ws.score ?? 0);
                    const tone =
                      s >= 80
                        ? "border-emerald-700/70 bg-emerald-950/40 text-emerald-300"
                        : s >= 60
                          ? "border-amber-700/70 bg-amber-950/40 text-amber-300"
                          : "border-rose-700/70 bg-rose-950/40 text-rose-300";
                    return (
                      <button
                        key={`${ws.word}-${String(wIdx)}`}
                        type="button"
                        onClick={() => {
                          setInspectedWordIdx(wIdx);
                          const matchIdx = words.findIndex(
                            (item) => item.word.toLowerCase() === ws.word.toLowerCase(),
                          );
                          if (matchIdx >= 0) setSelectedWordIdx(matchIdx);
                          void commands.playRegion(ws.startMs, ws.endMs);
                        }}
                        className={`inline-flex items-center gap-1 rounded border px-2 py-1 font-medium transition hover:brightness-125 ${tone} ${
                          kidMode ? "text-sm" : "text-xs"
                        }`}
                      >
                        <span>{ws.word}</span>
                        {!kidMode && <span className="opacity-80">{s}</span>}
                      </button>
                    );
                  })}
                </div>
                {activeInspected !== null && activeInspected.phonemes.length > 0 && (
                  <div className="flex flex-wrap items-center gap-1.5 border-t border-zinc-800/70 pt-2">
                    <span className="text-zinc-400">
                      「{activeInspected.word}」音素拆解：
                    </span>
                    {activeInspected.phonemes.map((ph, pIdx) => {
                      const ps = Math.round(ph.score ?? 0);
                      const phCls =
                        ps >= 80
                          ? "bg-emerald-950/50 text-emerald-300 border-emerald-800/60"
                          : ps >= 60
                            ? "bg-amber-950/50 text-amber-300 border-amber-800/60"
                            : "bg-rose-950/50 text-rose-300 border-rose-800/60";
                      return (
                        <button
                          key={`${ph.phoneme}-${String(pIdx)}`}
                          type="button"
                          onClick={() => {
                            setSelectedPhoneme((prev) =>
                              prev === ph.phoneme ? null : ph.phoneme,
                            );
                          }}
                          title="点击查看该音素口型要点与最小对立词对比"
                          className={`rounded border px-1.5 py-0.5 font-mono text-[11px] transition hover:brightness-125 ${phCls} ${
                            selectedPhoneme === ph.phoneme ? "ring-1 ring-sky-400" : ""
                          }`}
                        >
                          /{ph.phoneme}/ {!kidMode ? ps : ps >= 75 ? "★" : "○"}
                        </button>
                      );
                    })}
                  </div>
                )}
                {selectedPhoneme !== null && (() => {
                  const drill = lookupPhonemeDrill(selectedPhoneme);
                  const speakPair = (w: string): void => {
                    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
                    window.speechSynthesis.cancel();
                    const u = new SpeechSynthesisUtterance(w);
                    u.lang = "en-US";
                    u.rate = 0.85;
                    window.speechSynthesis.speak(u);
                  };
                  return (
                    <div className="flex flex-col gap-1.5 rounded border border-sky-800/60 bg-sky-950/25 p-2 text-xs text-sky-100">
                      <div className="flex items-center justify-between">
                        <span className="font-semibold text-sky-300">
                          音素 /{drill.symbol}/ 专项口型与对立词训练
                        </span>
                        <button
                          type="button"
                          onClick={() => {
                            setSelectedPhoneme(null);
                          }}
                          className="text-zinc-400 hover:text-zinc-200"
                        >
                          收起
                        </button>
                      </div>
                      <p className="text-zinc-200">{drill.tipZh}</p>
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-zinc-400">最小对立词（点击听对比）：</span>
                        {drill.pairs.map(([a, b]) => (
                          <span
                            key={`${a}-${b}`}
                            className="inline-flex items-center gap-1 rounded border border-zinc-700 bg-zinc-900 px-1.5 py-0.5"
                          >
                            <button
                              type="button"
                              onClick={() => {
                                speakPair(a);
                              }}
                              className="font-mono text-emerald-300 hover:underline"
                            >
                              {a}
                            </button>
                            <span className="text-zinc-500">↔</span>
                            <button
                              type="button"
                              onClick={() => {
                                speakPair(b);
                              }}
                              className="font-mono text-amber-300 hover:underline"
                            >
                              {b}
                            </button>
                          </span>
                        ))}
                      </div>
                    </div>
                  );
                })()}
              </div>
            );
          })()}

          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800/80 pt-2 text-xs">
            <span className="text-zinc-400">
              高精度核对与 AI 私教（本地 Wav2Vec2 音素 + 文字核对 / Azure 云评测 / AI 纠音）
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                disabled={gopLoading}
                onClick={() => {
                  setAiErrMsg(null);
                  setGopLoading(true);
                  void commands
                    .scoreRecordingCtcGop(score.recordingId, activeSegment.text)
                    .then((res) => {
                      setGopResult(res);
                      if (res.recognizedText.trim().length > 0) {
                        void commands
                          .checkDictationSentence(activeSegment.text, res.recognizedText, "en", null)
                          .then(setGopDiff);
                      }
                    })
                    .catch((err: unknown) => {
                      setAiErrMsg(formatAiError(err));
                    })
                    .finally(() => {
                      setGopLoading(false);
                    });
                }}
                className="el-btn el-btn-sm el-btn-accent-soft disabled:opacity-40"
              >
                <Cpu className="h-3.5 w-3.5" strokeWidth={1.85} />
                {gopLoading ? "Wav2Vec2 推理中..." : "本地 Wav2Vec2 音素+文字核对"}
              </button>
              <button
                type="button"
                disabled={azureLoading}
                onClick={() => {
                  setAiErrMsg(null);
                  let key = "";
                  let reg = "eastus";
                  try {
                    key = window.localStorage.getItem("echoloop.azure.key") ?? "";
                    reg = window.localStorage.getItem("echoloop.azure.region") ?? "eastus";
                  } catch {
                    // ignore
                  }
                  setAzureLoading(true);
                  void commands
                    .azurePronunciationAssess(score.recordingId, activeSegment.text, key, reg)
                    .then(setAzureResult)
                    .catch((err: unknown) => {
                      setAiErrMsg(formatAiError(err));
                    })
                    .finally(() => {
                      setAzureLoading(false);
                    });
                }}
                className="el-btn el-btn-sm disabled:opacity-40"
              >
                <Cloud className="h-3.5 w-3.5" strokeWidth={1.85} />
                {azureLoading ? "Azure 评测中..." : "Azure 云评测"}
              </button>
              <button
                type="button"
                disabled={aiCoachLoading}
                onClick={() => {
                  setAiErrMsg(null);
                  setAiCoachLoading(true);
                  void askAiSpeakingCoach(
                    activeSegment.text,
                    score.overall ?? 0,
                    score.intonation ?? 0,
                    score.fluency ?? 0,
                    score.wordScores,
                  )
                    .then((txt) => {
                      setAiCoachMap((prev) => ({ ...prev, [score.recordingId]: txt }));
                    })
                    .catch((err: unknown) => {
                      setAiErrMsg(formatAiError(err));
                    })
                    .finally(() => {
                      setAiCoachLoading(false);
                    });
                }}
                className="el-btn el-btn-sm el-btn-primary disabled:opacity-40"
              >
                <Sparkles className="h-3.5 w-3.5" strokeWidth={1.85} />
                {aiCoachLoading ? "AI 点评中..." : "AI 发音私教点评"}
              </button>
            </div>
          </div>
          {gopResult !== null && (
            <div className="flex flex-col gap-2 rounded-lg border border-sky-800/60 bg-sky-950/25 p-3 text-xs">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-semibold text-sky-300">
                  🧠 本地 Wav2Vec2 CTC-GOP 深度核对（设备：{gopResult.device.toUpperCase()}）
                </span>
                <span className="font-semibold text-emerald-400">
                  GOP 综合：{Math.round(gopResult.overall ?? 0)} 分
                </span>
              </div>
              <div className="text-zinc-300">
                <span className="text-zinc-400">实际识别出你读的内容：</span>
                <span className="font-mono text-sky-200">
                  {gopResult.recognizedText || "（未识别到清晰语音）"}
                </span>
              </div>
              {gopDiff !== null && (
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-zinc-400">漏读/错读比对（内容准确度 {gopDiff.score}%）：</span>
                  {gopDiff.items.map((it, i) => (
                    <span
                      key={`${it.reference}-${String(i)}`}
                      className={
                        it.status === "correct"
                          ? "text-emerald-300"
                          : it.status === "missing"
                            ? "rounded bg-rose-950/60 px-1 text-rose-300 line-through"
                            : "rounded bg-amber-950/60 px-1 text-amber-300"
                      }
                    >
                      {it.status === "missing" ? `[漏:${it.reference}]` : it.reference}
                    </span>
                  ))}
                </div>
              )}
              {gopResult.words.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {gopResult.words.map((w, idx) => (
                    <span
                      key={`${w.word}-${String(idx)}`}
                      className={`rounded border px-1.5 py-0.5 font-mono text-[11px] ${
                        (w.score ?? 0) >= 80
                          ? "border-emerald-700/60 text-emerald-300"
                          : (w.score ?? 0) >= 60
                            ? "border-amber-700/60 text-amber-300"
                            : "border-rose-700/60 text-rose-300"
                      }`}
                    >
                      {w.word} {Math.round(w.score ?? 0)}
                    </span>
                  ))}
                </div>
              )}
            </div>
          )}
          {azureResult !== null && (
            <div className="flex flex-col gap-1.5 rounded-lg border border-indigo-800/60 bg-indigo-950/25 p-3 text-xs">
              <div className="font-semibold text-indigo-300">☁️ Azure 音素级云评测结果</div>
              <div className="flex flex-wrap gap-3 text-zinc-200">
                <span>综合 {Math.round(azureResult.pronScore ?? 0)}</span>
                <span>准确度 {Math.round(azureResult.accuracyScore ?? 0)}</span>
                <span>流利度 {Math.round(azureResult.fluencyScore ?? 0)}</span>
                <span>完整度 {Math.round(azureResult.completenessScore ?? 0)}</span>
                <span>韵律 {Math.round(azureResult.prosodyScore ?? 0)}</span>
              </div>
              {azureResult.recognizedText.length > 0 && (
                <p className="text-zinc-400">识别文本：{azureResult.recognizedText}</p>
              )}
            </div>
          )}
          {aiCoachMap[score.recordingId] !== undefined && (
            <div className="rounded-lg border border-emerald-800/60 bg-emerald-950/25 px-3 py-2 text-xs leading-relaxed whitespace-pre-wrap text-emerald-100">
              <div className="mb-1 font-semibold text-emerald-300">🎙️ AI 发音私教点评</div>
              {aiCoachMap[score.recordingId]}
            </div>
          )}

          {kidMode ? (
            (() => {
              const ov = Math.round(score.overall ?? 0);
              const stars = ov >= 90 ? 5 : ov >= 78 ? 4 : ov >= 65 ? 3 : ov >= 45 ? 2 : 1;
              const cheer =
                stars >= 5
                  ? "太棒了！发音像母语者一样清晰！"
                  : stars === 4
                    ? "很厉害！语调已经非常接近原音啦！"
                    : stars === 3
                      ? "不错哦！再跟着原音读一遍会更顺畅！"
                      : "加油！点击上面的红色单词单独听一听吧！";
              return (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-700/60 bg-amber-950/25 px-3 py-2 text-sm text-amber-200">
                  <span className="text-base tracking-widest text-amber-400">
                    {"★".repeat(stars)}
                    {"☆".repeat(5 - stars)}
                  </span>
                  <span className="font-medium">{cheer}</span>
                </div>
              );
            })()
          ) : (
            <>
              <div className="flex items-center justify-between border-t border-zinc-800/80 pt-2 text-xs">
                <span className="text-zinc-400">
                  {t("speaking.overall")}：
                  <strong className="text-emerald-400">{Math.round(score.overall ?? 0)}</strong>
                </span>
                <button
                  type="button"
                  onClick={() => {
                    setShowScoreDetails((v) => !v);
                  }}
                  className="rounded border border-zinc-700 px-2.5 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-800"
                >
                  {showScoreDetails ? "收起详细评分" : "展开详细评分"}
                </button>
              </div>

              {showScoreDetails && (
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
              )}
            </>
          )}
        </div>
      )}
    </section>
  );
}
