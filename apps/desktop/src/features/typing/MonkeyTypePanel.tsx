import {
  Award,
  Globe,
  Hash,
  History,
  Keyboard,
  Lock,
  Palette,
  Quote,
  RotateCcw,
  Sparkles,
  Timer,
  Type,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { commands, type SegmentViewDto } from "../../bindings.js";
import {
  computeMonkeyMetrics,
  ENGLISH_200_WORDS,
  generateMonkeyWords,
  type TypingMetrics,
} from "./english200.js";
import {
  ENGLISH_1K_WORDS,
  MONKEY_QUOTES,
  type MonkeyQuote,
  type QuoteLength,
} from "./monkeyData.js";

interface MonkeyTypePanelProps {
  segments: SegmentViewDto[];
}

type MonkeyMode = "time" | "words" | "quote" | "zen" | "transcript" | "vocab";
type WordsetId = "english_200" | "english_1k";
type CaretStyle = "line" | "block" | "underline";
type FontScale = "sm" | "md" | "lg";

interface MonkeyTheme {
  id: string;
  name: string;
  bg: string;
  subAlt: string;
  main: string;
  sub: string;
  text: string;
  error: string;
  errorExtra: string;
}

const MONKEY_THEMES: readonly MonkeyTheme[] = [
  {
    id: "serika_dark",
    name: "serika dark",
    bg: "#323437",
    subAlt: "#2c2e31",
    main: "#e2b714",
    sub: "#646669",
    text: "#d1d0c5",
    error: "#ca4754",
    errorExtra: "#7e2a33",
  },
  {
    id: "dracula",
    name: "dracula",
    bg: "#282a36",
    subAlt: "#21222c",
    main: "#bd93f9",
    sub: "#6272a4",
    text: "#f8f8f2",
    error: "#ff5555",
    errorExtra: "#9b2c2c",
  },
  {
    id: "nord",
    name: "nord",
    bg: "#242933",
    subAlt: "#1e222a",
    main: "#88c0d0",
    sub: "#617b94",
    text: "#eceff4",
    error: "#bf616a",
    errorExtra: "#793e44",
  },
  {
    id: "catppuccin",
    name: "catppuccin",
    bg: "#1e1e2e",
    subAlt: "#181825",
    main: "#cba6f7",
    sub: "#6c7086",
    text: "#cdd6f4",
    error: "#f38ba8",
    errorExtra: "#a14a63",
  },
  {
    id: "matrix",
    name: "matrix",
    bg: "#000000",
    subAlt: "#061406",
    main: "#15ff00",
    sub: "#006500",
    text: "#d1ffcd",
    error: "#da3333",
    errorExtra: "#791717",
  },
  {
    id: "serika_light",
    name: "serika light",
    bg: "#e1e1e3",
    subAlt: "#d1d3d8",
    main: "#e2b714",
    sub: "#8f9399",
    text: "#323437",
    error: "#da3333",
    errorExtra: "#791717",
  },
];

interface RunHistoryItem {
  id: string;
  modeLabel: string;
  wpm: number;
  rawWpm: number;
  accuracy: number;
  consistency: number;
  at: number;
}

const TIME_OPTIONS = [15, 30, 60, 120] as const;
const WORD_OPTIONS = [10, 25, 50, 100] as const;
const QUOTE_LENGTHS: readonly QuoteLength[] = ["all", "short", "medium", "long", "thicc"];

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
  osc.frequency.setValueAtTime(isError ? 170 : 530 + Math.random() * 90, now);
  osc.frequency.exponentialRampToValueAtTime(isError ? 115 : 185, now + 0.032);
  gain.gain.setValueAtTime(isError ? 0.065 : 0.048, now);
  gain.gain.exponentialRampToValueAtTime(0.001, now + 0.038);
  osc.connect(gain);
  gain.connect(mtAudioCtx.destination);
  osc.start(now);
  osc.stop(now + 0.042);
}

function buildChartPath(values: number[], width: number, height: number, maxVal: number): string {
  if (values.length === 0) return "";
  const safeMax = Math.max(20, maxVal);
  return values
    .map((v, i) => {
      const x = values.length === 1 ? width / 2 : (i / (values.length - 1)) * width;
      const y = height - Math.max(0, Math.min(1, v / safeMax)) * (height - 20) - 10;
      return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

function pickRandomQuote(len: QuoteLength): MonkeyQuote {
  const pool =
    len === "all"
      ? [
          ...MONKEY_QUOTES.short,
          ...MONKEY_QUOTES.medium,
          ...MONKEY_QUOTES.long,
          ...MONKEY_QUOTES.thicc,
        ]
      : MONKEY_QUOTES[len];
  return (
    pool[Math.floor(Math.random() * pool.length)] ?? {
      id: 1,
      text: "The only way to do great work is to love what you do.",
      source: "Steve Jobs",
      length: 54,
    }
  );
}

export function MonkeyTypePanel({ segments }: MonkeyTypePanelProps) {
  const [themeId, setThemeId] = useState<string>(() => {
    try {
      return window.localStorage.getItem("echoloop.monkey.theme") ?? "serika_dark";
    } catch {
      return "serika_dark";
    }
  });
  const [mode, setMode] = useState<MonkeyMode>("time");
  const [wordset, setWordset] = useState<WordsetId>("english_200");
  const [timeLimit, setTimeLimit] = useState<number>(30);
  const [wordLimit, setWordLimit] = useState<number>(25);
  const [quoteLength, setQuoteLength] = useState<QuoteLength>("medium");
  const [activeQuote, setActiveQuote] = useState<MonkeyQuote | null>(null);
  const [punctuation, setPunctuation] = useState(false);
  const [numbers, setNumbers] = useState(false);
  const [caretStyle, setCaretStyle] = useState<CaretStyle>("line");
  const [fontScale, setFontScale] = useState<FontScale>("md");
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
  const [capsLock, setCapsLock] = useState(false);
  const [tabArmed, setTabArmed] = useState(false);

  const [wpmTimeline, setWpmTimeline] = useState<number[]>([]);
  const [rawTimeline, setRawTimeline] = useState<number[]>([]);
  const [errTimeline, setErrTimeline] = useState<number[]>([]);
  const [weakKeyCounts, setWeakKeyCounts] = useState<Record<string, number>>({});
  const [finalMetrics, setFinalMetrics] = useState<TypingMetrics | null>(null);
  const [isNewPb, setIsNewPb] = useState(false);
  const [showHistory, setShowHistory] = useState(false);
  const [history, setHistory] = useState<RunHistoryItem[]>(() => {
    try {
      const raw = window.localStorage.getItem("echoloop.monkey.history");
      return raw !== null ? (JSON.parse(raw) as RunHistoryItem[]) : [];
    } catch {
      return [];
    }
  });
  const [pbMap, setPbMap] = useState<Record<string, number>>(() => {
    try {
      const raw = window.localStorage.getItem("echoloop.monkey.pbs");
      return raw !== null ? (JSON.parse(raw) as Record<string, number>) : {};
    } catch {
      return {};
    }
  });

  // Smooth caret & 3-line viewport scroll state
  const wordsBoxRef = useRef<HTMLDivElement | null>(null);
  const activeAnchorRef = useRef<HTMLSpanElement | null>(null);
  const [caretPos, setCaretPos] = useState<{ left: number; top: number; height: number; width: number }>({
    left: 0,
    top: 4,
    height: 30,
    width: 2,
  });
  const [scrollOffsetY, setScrollOffsetY] = useState(0);

  const inputRef = useRef<HTMLInputElement | null>(null);
  const correctKeysRef = useRef(0);
  const totalKeysRef = useRef(0);
  const secCharsRef = useRef(0);
  const secCorrectRef = useRef(0);
  const secErrorsRef = useRef(0);
  const typedWordsRef = useRef<string[]>([""]);
  const wordsRef = useRef<string[]>([]);

  typedWordsRef.current = typedWords;
  wordsRef.current = words;

  const theme = useMemo((): MonkeyTheme => {
    const fallback: MonkeyTheme = {
      id: "serika_dark",
      name: "serika dark",
      bg: "#323437",
      subAlt: "#2c2e31",
      main: "#e2b714",
      sub: "#646669",
      text: "#d1d0c5",
      error: "#ca4754",
      errorExtra: "#7e2a33",
    };
    return MONKEY_THEMES.find((t) => t.id === themeId) ?? MONKEY_THEMES[0] ?? fallback;
  }, [themeId]);

  const modeKey =
    mode === "time"
      ? `time ${String(timeLimit)}`
      : mode === "words"
        ? `words ${String(wordLimit)}`
        : mode === "quote"
          ? `quote ${quoteLength}`
          : mode;

  const currentPb = pbMap[modeKey] ?? 0;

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
      const m =
        mode === "zen"
          ? (() => {
              const allText = typedWordsRef.current.join(" ").trim();
              const mins = Math.max(1 / 60, endElapsedSec / 60);
              const wpm = Math.round(allText.length / 5 / mins);
              return {
                wpm,
                rawWpm: wpm,
                accuracy: 100,
                consistency: 100,
                correctChars: allText.length,
                incorrectChars: 0,
                extraChars: 0,
                missedChars: 0,
              };
            })()
          : computeMonkeyMetrics(
              wordsRef.current,
              typedWordsRef.current,
              Math.max(1, endElapsedSec),
              correctKeysRef.current,
              totalKeysRef.current,
              finalRawSeries,
            );
      setFinalMetrics(m);
      setFinished(true);

      const prevPb = pbMap[modeKey] ?? 0;
      if (m.wpm > prevPb && m.accuracy >= 70) {
        setIsNewPb(true);
        const nextPbs = { ...pbMap, [modeKey]: m.wpm };
        setPbMap(nextPbs);
        try {
          window.localStorage.setItem("echoloop.monkey.pbs", JSON.stringify(nextPbs));
        } catch {
          // ignore
        }
      } else {
        setIsNewPb(false);
      }

      const item: RunHistoryItem = {
        id: `${String(Date.now())}-${String(m.wpm)}`,
        modeLabel: `${modeKey}${mode === "time" || mode === "words" ? ` · ${wordset === "english_1k" ? "en 1k" : "en 200"}` : ""}`,
        wpm: m.wpm,
        rawWpm: m.rawWpm,
        accuracy: m.accuracy,
        consistency: m.consistency,
        at: Date.now(),
      };
      setHistory((prev) => {
        const next = [item, ...prev].slice(0, 15);
        try {
          window.localStorage.setItem("echoloop.monkey.history", JSON.stringify(next));
        } catch {
          // ignore
        }
        return next;
      });
    },
    [mode, modeKey, pbMap, wordset],
  );

  const resetTest = useCallback(() => {
    const basePool = wordset === "english_1k" ? ENGLISH_1K_WORDS : ENGLISH_200_WORDS;
    let nextWords: string[] = [];
    let nextQuote: MonkeyQuote | null = null;

    if (mode === "zen") {
      nextWords = [];
    } else if (mode === "quote") {
      nextQuote = pickRandomQuote(quoteLength);
      nextWords = nextQuote.text.split(/\s+/).filter((w) => w.length > 0);
    } else if (mode === "transcript" && transcriptWords.length > 0) {
      nextWords = transcriptWords.slice(0, 200);
    } else if (mode === "vocab" && vocabWords.length > 0) {
      nextWords = generateMonkeyWords(Math.max(wordLimit, 25), {
        punctuation: false,
        numbers: false,
        customPool: vocabWords,
      });
    } else {
      const count = mode === "time" ? Math.max(120, timeLimit * 3) : wordLimit;
      nextWords = generateMonkeyWords(count, {
        punctuation,
        numbers,
        customPool: basePool,
      });
    }

    setActiveQuote(nextQuote);
    setWords(nextWords);
    setTypedWords([""]);
    setWordIdx(0);
    setStartedAt(null);
    setElapsedSec(0);
    setFinished(false);
    setTabArmed(false);
    setWpmTimeline([]);
    setRawTimeline([]);
    setErrTimeline([]);
    setWeakKeyCounts({});
    setFinalMetrics(null);
    setIsNewPb(false);
    setScrollOffsetY(0);
    correctKeysRef.current = 0;
    totalKeysRef.current = 0;
    secCharsRef.current = 0;
    secCorrectRef.current = 0;
    secErrorsRef.current = 0;
    window.setTimeout(() => {
      inputRef.current?.focus();
    }, 20);
  }, [mode, wordset, timeLimit, wordLimit, quoteLength, punctuation, numbers, transcriptWords, vocabWords]);

  useEffect(() => {
    resetTest();
  }, [resetTest]);

  // Smooth caret position & 3-line viewport scrolling
  useLayoutEffect(() => {
    if (finished || mode === "zen") return;
    const anchor = activeAnchorRef.current;
    const box = wordsBoxRef.current;
    if (anchor === null || box === null) return;
    const left = anchor.offsetLeft;
    const top = anchor.offsetTop;
    const height = Math.max(24, anchor.offsetHeight - 4);
    const width = Math.max(10, anchor.offsetWidth);
    setCaretPos({ left, top: top + 2, height, width });

    // Keep active line in the middle of the 3-line window
    const lineHeight = fontScale === "lg" ? 48 : fontScale === "sm" ? 34 : 42;
    if (top > lineHeight * 1.4) {
      setScrollOffsetY(Math.max(0, top - lineHeight));
    } else {
      setScrollOffsetY(0);
    }
  }, [wordIdx, typedWords, words, finished, fontScale, mode]);

  // 1-second timer for countdown + WPM/Raw/Error timeline
  useEffect(() => {
    if (startedAt === null || finished) return;
    const timer = window.setInterval(() => {
      const nowSec = Math.max(1, Math.floor((Date.now() - startedAt) / 1000));
      setElapsedSec(nowSec);
      const instantRaw = Math.round((secCharsRef.current / 5) * 60);
      const instantNet = Math.round((secCorrectRef.current / 5) * 60);
      const instantErr = secErrorsRef.current;
      secCharsRef.current = 0;
      secCorrectRef.current = 0;
      secErrorsRef.current = 0;

      setWpmTimeline((prev) => [...prev, instantNet]);
      setErrTimeline((prev) => [...prev, instantErr]);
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
    if (typeof e.getModifierState === "function") {
      setCapsLock(e.getModifierState("CapsLock"));
    }

    // Monkeytype signature Tab + Enter quick restart
    if (e.key === "Tab") {
      e.preventDefault();
      setTabArmed(true);
      return;
    }
    if (tabArmed && e.key === "Enter") {
      e.preventDefault();
      resetTest();
      return;
    }
    if (tabArmed) {
      setTabArmed(false);
    }

    if (e.key === "Escape") {
      e.preventDefault();
      resetTest();
      return;
    }

    if (finished) {
      if (e.key === "Enter") {
        e.preventDefault();
        resetTest();
      }
      return;
    }

    if (mode === "zen" && e.shiftKey && e.key === "Enter") {
      e.preventDefault();
      const sec = startedAt !== null ? Math.max(1, (Date.now() - startedAt) / 1000) : 1;
      finishTest(sec, rawTimeline);
      return;
    }

    if (e.key === " ") {
      e.preventDefault();
      const curTyped = typedWords[wordIdx] ?? "";
      if (curTyped.length === 0) return;

      if (startedAt === null) setStartedAt(Date.now());
      totalKeysRef.current += 1;
      secCharsRef.current += 1;

      if (mode === "zen") {
        correctKeysRef.current += 1;
        secCorrectRef.current += 1;
        if (soundOn) playKeyClick(false);
        const nextIdx = wordIdx + 1;
        setWordIdx(nextIdx);
        setTypedWords((prev) => [...prev, ""]);
        return;
      }

      const target = words[wordIdx] ?? "";
      const isRight = curTyped === target;
      if (isRight) {
        correctKeysRef.current += 1;
        secCorrectRef.current += 1;
      } else {
        secErrorsRef.current += 1;
      }
      if (soundOn) playKeyClick(!isRight);

      const nextIdx = wordIdx + 1;
      // Append more words dynamically in time mode if user types super fast!
      if (mode === "time" && nextIdx > words.length - 30) {
        const pool = wordset === "english_1k" ? ENGLISH_1K_WORDS : ENGLISH_200_WORDS;
        const extra = generateMonkeyWords(50, { punctuation, numbers, customPool: pool });
        setWords((prev) => [...prev, ...extra]);
      } else if (nextIdx >= words.length) {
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
      if (e.ctrlKey) {
        e.preventDefault();
        const next = [...typedWords];
        next[wordIdx] = "";
        setTypedWords(next);
        return;
      }
      if (cur.length === 0 && wordIdx > 0) {
        // Monkeytype allows backspacing into previous word if it was incorrect (or in zen mode)
        const prevWord = typedWords[wordIdx - 1] ?? "";
        const prevTarget = words[wordIdx - 1] ?? "";
        if (mode === "zen" || prevWord !== prevTarget) {
          e.preventDefault();
          setWordIdx(wordIdx - 1);
        }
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
      totalKeysRef.current += 1;
      secCharsRef.current += 1;
      if (mode === "zen") {
        correctKeysRef.current += 1;
        secCorrectRef.current += 1;
        if (soundOn) playKeyClick(false);
      } else {
        const target = words[wordIdx] ?? "";
        const expectedChar = target[cleaned.length - 1];
        const isRight = expectedChar !== undefined && addedChar === expectedChar;
        if (isRight) {
          correctKeysRef.current += 1;
          secCorrectRef.current += 1;
        } else {
          secErrorsRef.current += 1;
          if (expectedChar !== undefined) {
            const k = expectedChar.toLowerCase();
            setWeakKeyCounts((prev) => ({ ...prev, [k]: (prev[k] ?? 0) + 1 }));
          }
        }
        if (soundOn) playKeyClick(!isRight);
      }
    }

    const nextTyped = [...typedWords];
    nextTyped[wordIdx] = cleaned;
    setTypedWords(nextTyped);

    if (
      mode !== "time" &&
      mode !== "zen" &&
      wordIdx === words.length - 1 &&
      cleaned === (words[wordIdx] ?? "")
    ) {
      typedWordsRef.current = nextTyped;
      const sec = startedAt !== null ? Math.max(1, (Date.now() - startedAt) / 1000) : 1;
      finishTest(sec, rawTimeline);
    }
  };

  const liveWpm =
    startedAt !== null && elapsedSec > 0
      ? Math.max(0, Math.round(correctKeysRef.current / 5 / (elapsedSec / 60)))
      : 0;
  const liveAcc =
    totalKeysRef.current > 0
      ? Math.max(0, Math.min(100, Math.round((correctKeysRef.current / totalKeysRef.current) * 100)))
      : 100;

  const weakestKeys = Object.entries(weakKeyCounts)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 5);

  const fontClass =
    fontScale === "lg"
      ? "text-3xl leading-[3rem]"
      : fontScale === "sm"
        ? "text-xl leading-[2.15rem]"
        : "text-2xl leading-[2.6rem]";
  const viewportHeightPx = fontScale === "lg" ? 148 : fontScale === "sm" ? 108 : 130;

  return (
    <section
      style={{ backgroundColor: theme.bg, color: theme.text }}
      className="flex flex-col gap-5 rounded-xl border border-zinc-800/80 p-5 shadow-xl transition-colors"
    >
      {/* Official Monkeytype Pill Config Bar */}
      <div
        style={{ backgroundColor: theme.subAlt }}
        className="flex flex-wrap items-center justify-between gap-2 rounded-lg px-3 py-2 text-xs"
      >
        <div className="flex flex-wrap items-center gap-2">
          {(mode === "time" || mode === "words") && (
            <>
              <button
                type="button"
                onClick={() => {
                  setPunctuation((v) => !v);
                }}
                style={{ color: punctuation ? theme.main : theme.sub }}
                className="rounded px-1.5 py-0.5 font-medium transition hover:opacity-90"
              >
                @ punctuation
              </button>
              <button
                type="button"
                onClick={() => {
                  setNumbers((v) => !v);
                }}
                style={{ color: numbers ? theme.main : theme.sub }}
                className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 font-medium transition hover:opacity-90"
              >
                <Hash className="h-3 w-3" />
                numbers
              </button>
              <span style={{ backgroundColor: theme.bg }} className="h-4 w-[2px] rounded-full" />
            </>
          )}

          {/* Mode Selector */}
          {(
            [
              ["time", "time", Timer],
              ["words", "words", Type],
              ["quote", "quote", Quote],
              ["zen", "zen", Sparkles],
              ["transcript", `字幕(${String(transcriptWords.length)})`, Keyboard],
              ["vocab", `生词(${String(vocabWords.length)})`, Award],
            ] as const
          ).map(([m, label, Icon]) => (
            <button
              key={m}
              type="button"
              onClick={() => {
                setMode(m);
              }}
              style={{ color: mode === m ? theme.main : theme.sub }}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium transition hover:opacity-90"
            >
              <Icon className="h-3 w-3" />
              {label}
            </button>
          ))}

          <span style={{ backgroundColor: theme.bg }} className="h-4 w-[2px] rounded-full" />

          {/* Sub-options */}
          {mode === "time" &&
            TIME_OPTIONS.map((sec) => (
              <button
                key={sec}
                type="button"
                onClick={() => {
                  setTimeLimit(sec);
                }}
                style={{ color: timeLimit === sec ? theme.main : theme.sub }}
                className="rounded px-1.5 py-0.5 font-mono font-medium"
              >
                {sec}
              </button>
            ))}

          {mode === "words" &&
            WORD_OPTIONS.map((cnt) => (
              <button
                key={cnt}
                type="button"
                onClick={() => {
                  setWordLimit(cnt);
                }}
                style={{ color: wordLimit === cnt ? theme.main : theme.sub }}
                className="rounded px-1.5 py-0.5 font-mono font-medium"
              >
                {cnt}
              </button>
            ))}

          {mode === "quote" &&
            QUOTE_LENGTHS.map((ql) => (
              <button
                key={ql}
                type="button"
                onClick={() => {
                  setQuoteLength(ql);
                }}
                style={{ color: quoteLength === ql ? theme.main : theme.sub }}
                className="rounded px-1.5 py-0.5 font-medium"
              >
                {ql}
              </button>
            ))}
        </div>

        {/* Right utility bar: wordset, theme, caret, font, sound, history */}
        <div className="flex flex-wrap items-center gap-2">
          {(mode === "time" || mode === "words") && (
            <button
              type="button"
              onClick={() => {
                setWordset((w) => (w === "english_200" ? "english_1k" : "english_200"));
              }}
              style={{ color: theme.sub }}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 hover:opacity-80"
              title="切换 English 200 / English 1k 词库"
            >
              <Globe className="h-3 w-3" />
              {wordset === "english_1k" ? "english 1k" : "english 200"}
            </button>
          )}

          <label className="inline-flex items-center gap-1" style={{ color: theme.sub }}>
            <Palette className="h-3 w-3" />
            <select
              value={themeId}
              onChange={(e) => {
                const next = e.target.value;
                setThemeId(next);
                try {
                  window.localStorage.setItem("echoloop.monkey.theme", next);
                } catch {
                  // ignore
                }
              }}
              style={{ backgroundColor: theme.bg, color: theme.text }}
              className="rounded px-1.5 py-0.5 text-[11px] outline-none"
            >
              {MONKEY_THEMES.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          </label>

          <button
            type="button"
            onClick={() => {
              setCaretStyle((c) => (c === "line" ? "block" : c === "block" ? "underline" : "line"));
            }}
            style={{ color: theme.sub }}
            className="rounded px-1.5 py-0.5 text-[11px] hover:opacity-80"
            title="切换光标样式（竖线 / 方块 / 下划线）"
          >
            光标:{caretStyle === "line" ? "|" : caretStyle === "block" ? "█" : "_"}
          </button>

          <button
            type="button"
            onClick={() => {
              setFontScale((s) => (s === "sm" ? "md" : s === "md" ? "lg" : "sm"));
            }}
            style={{ color: theme.sub }}
            className="rounded px-1.5 py-0.5 text-[11px] hover:opacity-80"
            title="切换字号"
          >
            {fontScale.toUpperCase()}
          </button>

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
            style={{ color: soundOn ? theme.main : theme.sub }}
            className="rounded px-1 py-0.5"
            title="打字音效"
          >
            {soundOn ? <Volume2 className="h-3.5 w-3.5" /> : <VolumeX className="h-3.5 w-3.5" />}
          </button>

          <button
            type="button"
            onClick={() => {
              setShowHistory((v) => !v);
            }}
            style={{ color: showHistory ? theme.main : theme.sub }}
            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5"
          >
            <History className="h-3.5 w-3.5" />
            {history.length}
          </button>

          {currentPb > 0 && (
            <span
              style={{ color: theme.main }}
              className="inline-flex items-center gap-1 font-mono font-semibold"
            >
              <Award className="h-3 w-3" />
              PB {currentPb}
            </span>
          )}
        </div>
      </div>

      {showHistory && (
        <div
          style={{ backgroundColor: theme.subAlt }}
          className="flex flex-col gap-1.5 rounded-lg p-3 text-xs"
        >
          <div className="flex items-center justify-between" style={{ color: theme.sub }}>
            <span className="font-semibold">最近打字记录（本地保存）</span>
            <span>共 {history.length} 局</span>
          </div>
          {history.length === 0 ? (
            <p style={{ color: theme.sub }}>暂无记录，完成一局测试后自动记录。</p>
          ) : (
            <div className="flex max-h-36 flex-col gap-1 overflow-y-auto font-mono">
              {history.map((h) => (
                <div
                  key={h.id}
                  style={{ backgroundColor: theme.bg }}
                  className="flex flex-wrap items-center justify-between gap-2 rounded px-2.5 py-1"
                >
                  <span style={{ color: theme.sub }}>{h.modeLabel}</span>
                  <div className="flex items-center gap-3">
                    <span style={{ color: theme.main }} className="font-bold">
                      {h.wpm} wpm
                    </span>
                    <span>{h.accuracy}% acc</span>
                    <span style={{ color: theme.sub }}>{h.rawWpm} raw</span>
                    <span style={{ color: theme.sub }}>{h.consistency}% con</span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {finished && finalMetrics !== null ? (
        /* 100% Authentic Monkeytype Results Dashboard */
        <div className="flex flex-col gap-5 py-3">
          <div className="grid gap-5 md:grid-cols-[170px_1fr]">
            <div className="flex flex-col justify-center gap-4">
              <div>
                <div className="flex items-center gap-2 text-lg" style={{ color: theme.sub }}>
                  <span>wpm</span>
                  {isNewPb && (
                    <span
                      style={{ backgroundColor: theme.main, color: theme.bg }}
                      className="rounded px-1.5 py-0.5 text-[10px] font-bold"
                    >
                      NEW PB
                    </span>
                  )}
                </div>
                <div style={{ color: theme.main }} className="font-mono text-6xl font-bold leading-none">
                  {finalMetrics.wpm}
                </div>
              </div>
              <div>
                <div className="text-lg" style={{ color: theme.sub }}>
                  acc
                </div>
                <div style={{ color: theme.main }} className="font-mono text-5xl font-bold leading-none">
                  {finalMetrics.accuracy}%
                </div>
              </div>
            </div>

            <div style={{ backgroundColor: theme.subAlt }} className="rounded-xl p-4">
              <div className="mb-2 flex items-center justify-between text-xs" style={{ color: theme.sub }}>
                <span>wpm / raw / errors timeline</span>
                <div className="flex items-center gap-3">
                  <span style={{ color: theme.main }}>● wpm</span>
                  <span style={{ color: theme.sub }}>--- raw</span>
                  <span style={{ color: theme.error }}>× error</span>
                </div>
              </div>
              {wpmTimeline.length > 1 ? (
                <svg viewBox="0 0 600 140" className="h-36 w-full">
                  {(() => {
                    const maxVal = Math.max(...rawTimeline, ...wpmTimeline, 40);
                    return (
                      <>
                        <path
                          d={buildChartPath(rawTimeline, 600, 140, maxVal)}
                          fill="none"
                          stroke={theme.sub}
                          strokeDasharray="4 3"
                          strokeWidth="1.5"
                        />
                        <path
                          d={buildChartPath(wpmTimeline, 600, 140, maxVal)}
                          fill="none"
                          stroke={theme.main}
                          strokeWidth="2.5"
                        />
                        {errTimeline.map((errCnt, idx) => {
                          if (errCnt <= 0) return null;
                          const x =
                            errTimeline.length === 1
                              ? 300
                              : (idx / (errTimeline.length - 1)) * 600;
                          const v = wpmTimeline[idx] ?? 0;
                          const y = 140 - Math.max(0, Math.min(1, v / maxVal)) * 120 - 10;
                          return (
                            <text
                              key={idx}
                              x={x}
                              y={y + 4}
                              textAnchor="middle"
                              fill={theme.error}
                              fontSize="12"
                              fontWeight="bold"
                            >
                              ×
                            </text>
                          );
                        })}
                      </>
                    );
                  })()}
                </svg>
              ) : (
                <div className="flex h-36 items-center justify-center text-xs" style={{ color: theme.sub }}>
                  测试时长较短，完成 ≥2 秒测试将绘制每秒 WPM 曲线
                </div>
              )}
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
            <div style={{ backgroundColor: theme.subAlt }} className="rounded-lg p-3">
              <div className="text-xs" style={{ color: theme.sub }}>
                test type
              </div>
              <div style={{ color: theme.main }} className="mt-0.5 font-mono text-sm font-semibold">
                {modeKey}
              </div>
            </div>
            <div style={{ backgroundColor: theme.subAlt }} className="rounded-lg p-3">
              <div className="text-xs" style={{ color: theme.sub }}>
                raw
              </div>
              <div style={{ color: theme.main }} className="mt-0.5 font-mono text-2xl font-semibold">
                {finalMetrics.rawWpm}
              </div>
            </div>
            <div style={{ backgroundColor: theme.subAlt }} className="rounded-lg p-3">
              <div className="text-xs" style={{ color: theme.sub }}>
                characters
              </div>
              <div className="mt-0.5 font-mono text-lg font-semibold">
                {finalMetrics.correctChars}/{finalMetrics.incorrectChars}/{finalMetrics.extraChars}/
                {finalMetrics.missedChars}
              </div>
            </div>
            <div style={{ backgroundColor: theme.subAlt }} className="rounded-lg p-3">
              <div className="text-xs" style={{ color: theme.sub }}>
                consistency
              </div>
              <div style={{ color: theme.main }} className="mt-0.5 font-mono text-2xl font-semibold">
                {finalMetrics.consistency}%
              </div>
            </div>
            <div style={{ backgroundColor: theme.subAlt }} className="rounded-lg p-3">
              <div className="text-xs" style={{ color: theme.sub }}>
                time
              </div>
              <div style={{ color: theme.main }} className="mt-0.5 font-mono text-2xl font-semibold">
                {mode === "time" ? `${String(timeLimit)}s` : `${String(Math.max(1, elapsedSec))}s`}
              </div>
            </div>
          </div>

          {activeQuote !== null && (
            <p className="text-xs italic" style={{ color: theme.sub }}>
              — Quote #{activeQuote.id} · {activeQuote.source}
            </p>
          )}

          {weakestKeys.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 text-xs" style={{ color: theme.sub }}>
              <span>weakest keys:</span>
              {weakestKeys.map(([k, cnt]) => (
                <span
                  key={k}
                  style={{ backgroundColor: theme.subAlt, color: theme.error }}
                  className="rounded px-2 py-0.5 font-mono font-semibold"
                >
                  {k} ×{cnt}
                </span>
              ))}
            </div>
          )}

          <div className="flex items-center justify-center gap-3 pt-1">
            <button
              type="button"
              onClick={resetTest}
              style={{ backgroundColor: theme.main, color: theme.bg }}
              className="inline-flex items-center gap-2 rounded-lg px-5 py-2 text-sm font-semibold transition hover:opacity-90"
            >
              <RotateCcw className="h-4 w-4" />
              Next Test (Tab + Enter / Esc)
            </button>
          </div>
        </div>
      ) : (
        /* 100% Authentic Monkeytype 3-Line Viewport + Smooth Sliding Caret */
        <div
          className="flex flex-col gap-3 py-2"
          onClick={() => {
            inputRef.current?.focus();
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2 font-mono">
            <div className="flex items-center gap-4">
              <span style={{ color: theme.main }} className="text-2xl font-semibold">
                {mode === "time"
                  ? String(Math.max(0, timeLimit - elapsedSec))
                  : mode === "zen"
                    ? `${String(wordIdx)} words`
                    : `${String(wordIdx)}/${String(words.length)}`}
              </span>
              {startedAt !== null && (
                <>
                  <span style={{ color: theme.sub }} className="text-base">
                    {liveWpm} wpm
                  </span>
                  <span style={{ color: theme.sub }} className="text-base">
                    {liveAcc}%
                  </span>
                </>
              )}
            </div>
            <div className="flex items-center gap-2 text-xs">
              {capsLock && (
                <span
                  style={{ backgroundColor: theme.main, color: theme.bg }}
                  className="inline-flex items-center gap-1 rounded px-2 py-0.5 font-semibold"
                >
                  <Lock className="h-3 w-3" />
                  Caps Lock
                </span>
              )}
              {tabArmed && (
                <span
                  style={{ backgroundColor: theme.subAlt, color: theme.main }}
                  className="rounded px-2 py-0.5 font-mono"
                >
                  press Enter to restart
                </span>
              )}
              {activeQuote !== null && (
                <span style={{ color: theme.sub }} className="italic">
                  {activeQuote.source}
                </span>
              )}
            </div>
          </div>

          {mode === "zen" ? (
            <div
              style={{ backgroundColor: theme.subAlt, minHeight: `${String(viewportHeightPx)}px` }}
              className={`relative cursor-text rounded-xl p-5 font-mono tracking-wide ${fontClass}`}
            >
              <div className="flex flex-wrap gap-x-3 gap-y-1">
                {typedWords.map((tw, idx) => (
                  <span key={idx} style={{ color: theme.text }}>
                    {tw}
                    {idx === wordIdx && (
                      <span
                        style={{ backgroundColor: theme.main }}
                        className="ml-0.5 inline-block h-6 w-[2px] animate-pulse align-middle"
                      />
                    )}
                  </span>
                ))}
              </div>
              {typedWords.length === 1 && (typedWords[0] ?? "").length === 0 && (
                <span style={{ color: theme.sub }} className="text-base">
                  Zen 自由打字模式：随意输入任何内容，按 Shift+Enter 结束并查看 WPM 统计...
                </span>
              )}
            </div>
          ) : (
            <div
              style={{ height: `${String(viewportHeightPx)}px` }}
              className="relative cursor-text overflow-hidden select-none px-1 py-1"
            >
              <div
                ref={wordsBoxRef}
                style={{ transform: `translateY(-${String(scrollOffsetY)}px)` }}
                className={`relative flex flex-wrap gap-x-3.5 gap-y-0 font-mono tracking-wide transition-transform duration-150 ease-out ${fontClass}`}
              >
                {/* Smooth Sliding Monkeytype Caret */}
                <span
                  style={{
                    left: `${String(caretPos.left)}px`,
                    top:
                      caretStyle === "underline"
                        ? `${String(caretPos.top + caretPos.height - 3)}px`
                        : `${String(caretPos.top)}px`,
                    height: caretStyle === "underline" ? "3px" : `${String(caretPos.height)}px`,
                    width:
                      caretStyle === "line" ? "2.5px" : `${String(caretPos.width)}px`,
                    backgroundColor: theme.main,
                    opacity: caretStyle === "block" ? 0.35 : 0.95,
                  }}
                  className="pointer-events-none absolute z-10 rounded-xs transition-[left,top,width] duration-75 ease-out"
                />

                {words.map((targetWord, absIdx) => {
                  const typed = typedWords[absIdx] ?? "";
                  const isCurrent = absIdx === wordIdx;
                  const extra =
                    typed.length > targetWord.length ? typed.slice(targetWord.length) : "";
                  const isPastWrong = absIdx < wordIdx && typed !== targetWord;

                  return (
                    <span
                      key={`${targetWord}-${String(absIdx)}`}
                      style={{
                        borderBottomColor: isPastWrong ? theme.error : "transparent",
                      }}
                      className={`inline-flex border-b-2 ${isPastWrong ? "" : "border-transparent"}`}
                    >
                      {Array.from(targetWord).map((ch, cIdx) => {
                        const typedChar = typed[cIdx];
                        const isCaretTarget = isCurrent && cIdx === typed.length;
                        const color =
                          typedChar === undefined
                            ? theme.sub
                            : typedChar === ch
                              ? theme.text
                              : theme.error;
                        return (
                          <span
                            key={cIdx}
                            ref={isCaretTarget ? activeAnchorRef : undefined}
                            style={{ color }}
                          >
                            {ch}
                          </span>
                        );
                      })}
                      {extra.length > 0 &&
                        Array.from(extra).map((ech, eIdx) => (
                          <span key={`ex-${String(eIdx)}`} style={{ color: theme.errorExtra }}>
                            {ech}
                          </span>
                        ))}
                      {isCurrent && typed.length >= targetWord.length && (
                        <span ref={activeAnchorRef} className="inline-block w-[0.6ch]">
                          &nbsp;
                        </span>
                      )}
                    </span>
                  );
                })}
              </div>
            </div>
          )}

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

          <div
            className="flex flex-wrap items-center justify-between gap-2 pt-2 text-xs"
            style={{ color: theme.sub }}
          >
            <span>
              <kbd style={{ backgroundColor: theme.subAlt }} className="rounded px-1.5 py-0.5 font-mono">
                tab
              </kbd>{" "}
              +{" "}
              <kbd style={{ backgroundColor: theme.subAlt }} className="rounded px-1.5 py-0.5 font-mono">
                enter
              </kbd>{" "}
              or{" "}
              <kbd style={{ backgroundColor: theme.subAlt }} className="rounded px-1.5 py-0.5 font-mono">
                esc
              </kbd>{" "}
              - restart test · Monkeytype (MIT) 词库与算法
            </span>
            <button
              type="button"
              onClick={resetTest}
              style={{ color: theme.sub }}
              className="inline-flex items-center gap-1 rounded px-2 py-1 hover:opacity-80"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              restart
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
