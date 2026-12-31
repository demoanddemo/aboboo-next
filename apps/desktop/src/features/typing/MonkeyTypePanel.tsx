import { Award, Hash, Keyboard, RotateCcw, Sparkles, Timer, Volume2, VolumeX } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commands, type SegmentViewDto } from "../../bindings.js";
import {
  computeMonkeyMetrics,
  generateMonkeyWords,
  type TypingMetrics,
} from "./english200.js";

interface MonkeyTypePanelProps {
  segments: SegmentViewDto[];
}

type MonkeyMode = "time" | "words" | "transcript" | "vocab";

const TIME_OPTIONS = [15, 30, 60] as const;
const WORD_OPTIONS = [15, 30, 60] as const;

let mtAudioCtx: AudioContext | null = null;
function playKeyClick(isError: boolean): void {
  if (typeof window === "undefined") return;
  if (mtAudioCtx === null) {
    const Ctor = window.AudioContext;
    if (typeof Ctor === "function") mtAudioCtx = new Ctor();
  }
  if (mtAudioCtx === null) return;
  if (mtAudioCtx.state === "suspended") void mtAudioCtx.resume().catch(() => {});
  const now = mtAudioCtx.currentTime;
  const osc = mtAudioCtx.createOscillator();
  const gain = mtAudioCtx.createGain();
  osc.type = isError ? "sawtooth" : "triangle";
  osc.frequency.setValueAtTime(isError ? 175 : 540 + Math.random() * 90, now);
  osc.frequency.exponentialRampToValueAtTime(isError ? 120 : 190, now + 0.035);
  gain.gain.setValueAtTime(isError ? 0.065 : 0.05, now);
  gain.gain.exponentialRampToValueAtTime(0.001, now + 0.04);
  osc.connect(gain);
  gain.connect(mtAudioCtx.destination);
  osc.start(now);
  osc.stop(now + 0.045);
}

function buildChartPath(values: number[], width: number, height: number, maxVal: number): string {
  if (values.length === 0) return "";
  const safeMax = Math.max(20, maxVal);
  return values
    .map((v, i) => {
      const x = values.length === 1 ? width / 2 : (i / (values.length - 1)) * width;
      const y = height - Math.max(0, Math.min(1, v / safeMax)) * (height - 16) - 8;
      return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

export function MonkeyTypePanel({ segments }: MonkeyTypePanelProps) {
  const [mode, setMode] = useState<MonkeyMode>("time");
  const [timeLimit, setTimeLimit] = useState<number>(30);
  const [wordLimit, setWordLimit] = useState<number>(30);
  const [punctuation, setPunctuation] = useState(false);
  const [numbers, setNumbers] = useState(false);
  const [soundOn, setSoundOn] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.monkey.sound") !== "0";
    } catch {
      return true;
    }
  });
  const [vocabWords, setVocabWords] = useState<string[]>([]);

  const [words, setWords] = useState<string[]>([]);
  const [typedWords, setTypedWords] = useState<string[]>([""]);
  const [wordIdx, setWordIdx] = useState(0);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [finished, setFinished] = useState(false);
  const [wpmTimeline, setWpmTimeline] = useState<number[]>([]);
  const [rawTimeline, setRawTimeline] = useState<number[]>([]);
  const [weakKeyCounts, setWeakKeyCounts] = useState<Record<string, number>>({});
  const [finalMetrics, setFinalMetrics] = useState<TypingMetrics | null>(null);
  const [pbWpm, setPbWpm] = useState<number>(() => {
    try {
      return Number.parseInt(window.localStorage.getItem("echoloop.monkey.pb") ?? "0", 10) || 0;
    } catch {
      return 0;
    }
  });
  const [isNewPb, setIsNewPb] = useState(false);

  const inputRef = useRef<HTMLInputElement | null>(null);
  const correctKeysRef = useRef(0);
  const totalKeysRef = useRef(0);
  const secCharsRef = useRef(0);
  const secCorrectRef = useRef(0);
  const typedWordsRef = useRef<string[]>([""]);
  const wordsRef = useRef<string[]>([]);

  typedWordsRef.current = typedWords;
  wordsRef.current = words;

  const transcriptWords = useMemo(
    () =>
      segments
        .map((s) => s.text.trim())
        .filter((s) => s.length > 0)
        .join(" ")
        .split(/\s+/)
        .filter((w) => w.length > 0),
    [segments],
  );

  useEffect(() => {
    void commands
      .getVocabEntries()
      .then((list) => {
        setVocabWords(list.map((v) => v.word.trim()).filter((w) => w.length > 0));
      })
      .catch(() => {});
  }, []);

  const finishTest = useCallback(
    (endElapsedSec: number, finalRawSeries: number[]) => {
      const m = computeMonkeyMetrics(
        wordsRef.current,
        typedWordsRef.current,
        Math.max(1, endElapsedSec),
        correctKeysRef.current,
        totalKeysRef.current,
        finalRawSeries,
      );
      setFinalMetrics(m);
      setFinished(true);
      if (m.wpm > pbWpm && m.accuracy >= 70) {
        setPbWpm(m.wpm);
        setIsNewPb(true);
        try {
          window.localStorage.setItem("echoloop.monkey.pb", String(m.wpm));
        } catch {
          // ignore
        }
      } else {
        setIsNewPb(false);
      }
    },
    [pbWpm],
  );

  const resetTest = useCallback(() => {
    let nextWords: string[];
    if (mode === "transcript" && transcriptWords.length > 0) {
      nextWords = transcriptWords.slice(0, 120);
    } else if (mode === "vocab" && vocabWords.length > 0) {
      nextWords = generateMonkeyWords(Math.max(wordLimit, 25), {
        punctuation: false,
        numbers: false,
        customPool: vocabWords,
      });
    } else {
      const count = mode === "time" ? Math.max(80, timeLimit * 3) : wordLimit;
      nextWords = generateMonkeyWords(count, { punctuation, numbers });
    }
    setWords(nextWords);
    setTypedWords([""]);
    setWordIdx(0);
    setStartedAt(null);
    setElapsedSec(0);
    setFinished(false);
    setWpmTimeline([]);
    setRawTimeline([]);
    setWeakKeyCounts({});
    setFinalMetrics(null);
    setIsNewPb(false);
    correctKeysRef.current = 0;
    totalKeysRef.current = 0;
    secCharsRef.current = 0;
    secCorrectRef.current = 0;
    window.setTimeout(() => {
      inputRef.current?.focus();
    }, 20);
  }, [mode, timeLimit, wordLimit, punctuation, numbers, transcriptWords, vocabWords]);

  useEffect(() => {
    resetTest();
  }, [resetTest]);

  // 1-second ticker for countdown & per-second WPM chart
  useEffect(() => {
    if (startedAt === null || finished) return;
    const timer = window.setInterval(() => {
      const nowSec = Math.max(1, Math.floor((Date.now() - startedAt) / 1000));
      setElapsedSec(nowSec);
      const instantRaw = Math.round((secCharsRef.current / 5) * 60);
      const instantNet = Math.round((secCorrectRef.current / 5) * 60);
      secCharsRef.current = 0;
      secCorrectRef.current = 0;

      setWpmTimeline((prev) => [...prev, instantNet]);
      setRawTimeline((prev) => {
        const nextSeries = [...prev, instantRaw];
        if (mode === "time" && nowSec >= timeLimit) {
          finishTest(timeLimit, nextSeries);
        }
        return nextSeries;
      });
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [startedAt, finished, mode, timeLimit, finishTest]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>): void => {
    if (e.key === "Escape") {
      e.preventDefault();
      resetTest();
      return;
    }
    if (finished) {
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        resetTest();
      }
      return;
    }

    if (e.key === " ") {
      e.preventDefault();
      const curTyped = typedWords[wordIdx] ?? "";
      if (curTyped.length === 0) return;

      if (startedAt === null) setStartedAt(Date.now());
      totalKeysRef.current += 1;
      secCharsRef.current += 1;
      const target = words[wordIdx] ?? "";
      if (curTyped === target) {
        correctKeysRef.current += 1;
        secCorrectRef.current += 1;
      }
      if (soundOn) playKeyClick(curTyped !== target);

      const nextIdx = wordIdx + 1;
      if (nextIdx >= words.length) {
        const sec = startedAt !== null ? Math.max(1, (Date.now() - startedAt) / 1000) : 1;
        finishTest(sec, rawTimeline);
        return;
      }
      setWordIdx(nextIdx);
      setTypedWords((prev) => {
        const copy = [...prev];
        if (copy[nextIdx] === undefined) copy[nextIdx] = "";
        return copy;
      });
      return;
    }

    if (e.key === "Backspace") {
      const cur = typedWords[wordIdx] ?? "";
      if (cur.length === 0 && wordIdx > 0) {
        e.preventDefault();
        setWordIdx(wordIdx - 1);
      }
    }
  };

  const handleInputChange = (val: string): void => {
    if (finished) return;
    const cleaned = val.replace(/\s+/g, "");
    const prevVal = typedWords[wordIdx] ?? "";
    if (startedAt === null && cleaned.length > 0) {
      setStartedAt(Date.now());
    }

    if (cleaned.length > prevVal.length) {
      const addedChar = cleaned[cleaned.length - 1] ?? "";
      const target = words[wordIdx] ?? "";
      const expectedChar = target[cleaned.length - 1];
      totalKeysRef.current += 1;
      secCharsRef.current += 1;
      const isRight = expectedChar !== undefined && addedChar === expectedChar;
      if (isRight) {
        correctKeysRef.current += 1;
        secCorrectRef.current += 1;
      } else if (expectedChar !== undefined) {
        const keyLabel = expectedChar.toLowerCase();
        setWeakKeyCounts((prev) => ({ ...prev, [keyLabel]: (prev[keyLabel] ?? 0) + 1 }));
      }
      if (soundOn) playKeyClick(!isRight);
    }

    const nextTyped = [...typedWords];
    nextTyped[wordIdx] = cleaned;
    setTypedWords(nextTyped);

    // Auto-finish on last word in non-time modes when exact match reached
    if (mode !== "time" && wordIdx === words.length - 1 && cleaned === (words[wordIdx] ?? "")) {
      typedWordsRef.current = nextTyped;
      const sec = startedAt !== null ? Math.max(1, (Date.now() - startedAt) / 1000) : 1;
      finishTest(sec, rawTimeline);
    }
  };

  const liveWpm =
    startedAt !== null && elapsedSec > 0
      ? Math.max(0, Math.round(correctKeysRef.current / 5 / (elapsedSec / 60)))
      : 0;

  const weakestKeys = Object.entries(weakKeyCounts)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 5);

  // Windowed visible words (keep active word comfortably in view)
  const windowStart = Math.max(0, Math.floor(wordIdx / 12) * 12);
  const visibleWords = words.slice(windowStart, windowStart + 36);

  return (
    <section className="flex flex-col gap-5 rounded-xl border border-zinc-800 bg-zinc-950/90 p-5">
      {/* Monkeytype Minimalist Config Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-zinc-800/80 bg-zinc-900/70 px-3 py-2 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1.5 font-semibold text-amber-400">
            <Keyboard className="h-4 w-4" />
            Monkeytype 打字练习
          </span>

          <div className="flex items-center gap-1 rounded bg-zinc-950 p-0.5">
            {(
              [
                ["time", "计时"],
                ["words", "计词"],
                ["transcript", `当前字幕 (${String(transcriptWords.length)})`],
                ["vocab", `生词本 (${String(vocabWords.length)})`],
              ] as const
            ).map(([m, label]) => (
              <button
                key={m}
                type="button"
                onClick={() => {
                  setMode(m);
                }}
                className={`rounded px-2 py-0.5 ${
                  mode === m ? "bg-amber-500 font-medium text-zinc-950" : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {mode === "time" && (
            <div className="flex items-center gap-1 rounded bg-zinc-950 p-0.5">
              <Timer className="ml-1 h-3 w-3 text-zinc-500" />
              {TIME_OPTIONS.map((sec) => (
                <button
                  key={sec}
                  type="button"
                  onClick={() => {
                    setTimeLimit(sec);
                  }}
                  className={`rounded px-2 py-0.5 font-mono ${
                    timeLimit === sec ? "text-amber-400 font-semibold" : "text-zinc-500 hover:text-zinc-200"
                  }`}
                >
                  {sec}s
                </button>
              ))}
            </div>
          )}

          {mode === "words" && (
            <div className="flex items-center gap-1 rounded bg-zinc-950 p-0.5">
              {WORD_OPTIONS.map((cnt) => (
                <button
                  key={cnt}
                  type="button"
                  onClick={() => {
                    setWordLimit(cnt);
                  }}
                  className={`rounded px-2 py-0.5 font-mono ${
                    wordLimit === cnt ? "text-amber-400 font-semibold" : "text-zinc-500 hover:text-zinc-200"
                  }`}
                >
                  {cnt}
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2 text-zinc-400">
          {(mode === "time" || mode === "words") && (
            <>
              <button
                type="button"
                onClick={() => {
                  setPunctuation((v) => !v);
                }}
                className={`rounded px-2 py-0.5 ${
                  punctuation ? "bg-zinc-800 text-amber-300" : "hover:text-zinc-200"
                }`}
              >
                @ 标点
              </button>
              <button
                type="button"
                onClick={() => {
                  setNumbers((v) => !v);
                }}
                className={`inline-flex items-center gap-0.5 rounded px-2 py-0.5 ${
                  numbers ? "bg-zinc-800 text-amber-300" : "hover:text-zinc-200"
                }`}
              >
                <Hash className="h-3 w-3" />
                数字
              </button>
            </>
          )}
          <button
            type="button"
            onClick={() => {
              setSoundOn((v) => {
                const next = !v;
                try {
                  window.localStorage.setItem("echoloop.monkey.sound", next ? "1" : "0");
                } catch {
                  // ignore
                }
                return next;
              });
            }}
            className="el-btn el-btn-sm"
          >
            {soundOn ? <Volume2 className="h-3.5 w-3.5" /> : <VolumeX className="h-3.5 w-3.5" />}
            音效
          </button>
          {pbWpm > 0 && (
            <span className="inline-flex items-center gap-1 rounded bg-amber-950/50 px-2 py-0.5 font-mono text-amber-300">
              <Award className="h-3 w-3" />
              PB {pbWpm} WPM
            </span>
          )}
        </div>
      </div>

      {finished && finalMetrics !== null ? (
        /* Monkeytype Results Dashboard */
        <div className="flex flex-col gap-5 py-4">
          <div className="grid grid-cols-2 gap-4 sm:grid-cols-4">
            <div className="rounded-xl border border-amber-700/50 bg-amber-950/20 p-4">
              <div className="flex items-center gap-1.5 text-xs text-zinc-400">
                <span>wpm</span>
                {isNewPb && (
                  <span className="inline-flex items-center gap-0.5 rounded bg-amber-500 px-1.5 py-0.5 text-[10px] font-bold text-zinc-950">
                    <Sparkles className="h-2.5 w-2.5" />
                    NEW PB
                  </span>
                )}
              </div>
              <div className="mt-1 font-mono text-4xl font-bold text-amber-400">
                {finalMetrics.wpm}
              </div>
            </div>
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
              <div className="text-xs text-zinc-400">acc</div>
              <div className="mt-1 font-mono text-4xl font-bold text-emerald-400">
                {finalMetrics.accuracy}%
              </div>
            </div>
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
              <div className="text-xs text-zinc-400">raw</div>
              <div className="mt-1 font-mono text-3xl font-semibold text-zinc-200">
                {finalMetrics.rawWpm}
              </div>
            </div>
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
              <div className="text-xs text-zinc-400">consistency</div>
              <div className="mt-1 font-mono text-3xl font-semibold text-sky-400">
                {finalMetrics.consistency}%
              </div>
            </div>
          </div>

          {wpmTimeline.length > 1 && (
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3">
              <div className="mb-1.5 flex items-center justify-between text-xs text-zinc-400">
                <span>每秒 WPM 节奏曲线</span>
                <div className="flex items-center gap-3">
                  <span className="text-amber-400">● 净 WPM</span>
                  <span className="text-zinc-500">● Raw WPM</span>
                </div>
              </div>
              <svg viewBox="0 0 600 120" className="h-32 w-full">
                <path
                  d={buildChartPath(rawTimeline, 600, 120, Math.max(...rawTimeline, ...wpmTimeline, 40))}
                  fill="none"
                  stroke="#71717a"
                  strokeDasharray="4 3"
                  strokeWidth="1.5"
                />
                <path
                  d={buildChartPath(wpmTimeline, 600, 120, Math.max(...rawTimeline, ...wpmTimeline, 40))}
                  fill="none"
                  stroke="#f59e0b"
                  strokeWidth="2.5"
                />
              </svg>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 text-xs text-zinc-400">
            <span>
              字符明细：正确 {finalMetrics.correctChars} / 错误 {finalMetrics.incorrectChars} /
              溢出 {finalMetrics.extraChars} / 漏打 {finalMetrics.missedChars}
            </span>
            {weakestKeys.length > 0 && (
              <div className="flex items-center gap-1.5">
                <span>易错键位：</span>
                {weakestKeys.map(([k, cnt]) => (
                  <span
                    key={k}
                    className="rounded border border-rose-800/70 bg-rose-950/40 px-1.5 py-0.5 font-mono text-rose-300"
                  >
                    {k} ({cnt})
                  </span>
                ))}
              </div>
            )}
          </div>

          <div className="flex items-center justify-center gap-3">
            <button
              type="button"
              onClick={resetTest}
              className="el-btn el-btn-primary h-9 px-5 text-sm"
            >
              <RotateCcw className="h-4 w-4" />
              再来一局 (Enter / Esc)
            </button>
          </div>
        </div>
      ) : (
        /* Monkeytype Active Typing Canvas */
        <div
          className="flex flex-col gap-4 py-3"
          onClick={() => {
            inputRef.current?.focus();
          }}
        >
          <div className="flex items-center justify-between font-mono text-xl font-semibold">
            <span className="text-amber-400">
              {mode === "time"
                ? `${String(Math.max(0, timeLimit - elapsedSec))}s`
                : `${String(wordIdx)}/${String(words.length)}`}
            </span>
            <span className="text-sm text-zinc-400">
              {startedAt !== null ? `${String(liveWpm)} WPM` : "开始敲击任意字母即自动计时"}
            </span>
          </div>

          <div className="relative min-h-[9rem] cursor-text select-none rounded-xl border border-zinc-800/80 bg-zinc-900/40 p-5 font-mono text-2xl leading-[2.6rem] tracking-wide">
            <div className="flex flex-wrap gap-x-3 gap-y-1">
              {visibleWords.map((targetWord, localIdx) => {
                const absIdx = windowStart + localIdx;
                const typed = typedWords[absIdx] ?? "";
                const isCurrent = absIdx === wordIdx;
                const extra = typed.length > targetWord.length ? typed.slice(targetWord.length) : "";
                const isPastWrong = absIdx < wordIdx && typed !== targetWord;

                return (
                  <span
                    key={`${targetWord}-${String(absIdx)}`}
                    className={`inline-flex ${isPastWrong ? "underline decoration-rose-500 decoration-wavy" : ""}`}
                  >
                    {Array.from(targetWord).map((ch, cIdx) => {
                      const typedChar = typed[cIdx];
                      const isCaretHere = isCurrent && cIdx === typed.length;
                      const cls =
                        typedChar === undefined
                          ? "text-zinc-500"
                          : typedChar === ch
                            ? "text-zinc-100"
                            : "text-rose-400";
                      return (
                        <span
                          key={cIdx}
                          className={`relative ${cls}`}
                        >
                          {isCaretHere && (
                            <span className="absolute top-1 bottom-1 -left-[1px] w-[2px] animate-pulse bg-amber-400" />
                          )}
                          {ch}
                        </span>
                      );
                    })}
                    {extra.length > 0 &&
                      Array.from(extra).map((ech, eIdx) => (
                        <span key={`ex-${String(eIdx)}`} className="text-rose-600">
                          {ech}
                        </span>
                      ))}
                    {isCurrent && typed.length >= targetWord.length && (
                      <span className="relative inline-block w-0">
                        <span className="absolute top-1 bottom-1 left-0 w-[2px] animate-pulse bg-amber-400" />
                      </span>
                    )}
                  </span>
                );
              })}
            </div>

            <input
              ref={inputRef}
              type="text"
              lang="en"
              autoComplete="off"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              aria-label="Monkeytype 打字输入框"
              value={typedWords[wordIdx] ?? ""}
              onChange={(e) => {
                handleInputChange(e.target.value);
              }}
              onKeyDown={handleKeyDown}
              className="pointer-events-none absolute h-0 w-0 opacity-0"
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-500">
            <span>空格切词 · Backspace 退格 · Esc 一键重开（高频词库源自开源项目 Monkeytype MIT）</span>
            <button type="button" onClick={resetTest} className="el-btn el-btn-sm">
              <RotateCcw className="h-3.5 w-3.5" />
              重开 (Esc)
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
