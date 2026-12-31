import {
  ArrowRight,
  Eye,
  EyeOff,
  Flame,
  Keyboard,
  RotateCcw,
  Sparkles,
  Star,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commands, type SegmentViewDto } from "../../bindings.js";
import { askAiSentenceExplain, formatAiError } from "../ai/aiClient.js";

interface EarthwormPanelProps {
  activeSegment: SegmentViewDto;
  segments?: SegmentViewDto[];
  onReplay: () => void;
  onNextSegment: () => void;
  onSentencePassed?: (typedText: string) => void;
}

type JulebuSubMode = "zh2en" | "blind" | "follow";
type InputPhase = "input" | "fix" | "fix-input" | "answer";

export const BUILTIN_JULEBU_SENTENCES: readonly SegmentViewDto[] = [
  { id: "julebu-1", startMs: 0, endMs: 2500, text: "Nice to meet you.", translation: "很高兴认识你。", selected: true },
  { id: "julebu-2", startMs: 0, endMs: 3000, text: "Could you say that again?", translation: "你能再说一遍吗？", selected: true },
  { id: "julebu-3", startMs: 0, endMs: 3200, text: "I have been learning English for two years.", translation: "我学英语已经两年了。", selected: true },
  { id: "julebu-4", startMs: 0, endMs: 3000, text: "What do you do for a living?", translation: "你是做什么工作的？", selected: true },
  { id: "julebu-5", startMs: 0, endMs: 2800, text: "It takes time to build a good habit.", translation: "养成一个好习惯需要时间。", selected: true },
  { id: "julebu-6", startMs: 0, endMs: 3200, text: "Let me know if you need any help.", translation: "如果你需要帮忙，随时告诉我。", selected: true },
  { id: "julebu-7", startMs: 0, endMs: 3000, text: "I am looking forward to seeing you soon.", translation: "我期待很快见到你。", selected: true },
  { id: "julebu-8", startMs: 0, endMs: 3200, text: "Practice makes progress every single day.", translation: "每天的练习都会带来进步。", selected: true },
  { id: "julebu-9", startMs: 0, endMs: 3000, text: "Where can I find the nearest subway station?", translation: "请问最近的地铁站在哪里？", selected: true },
  { id: "julebu-10", startMs: 0, endMs: 3400, text: "Thank you so much for taking the time to help me.", translation: "非常感谢你抽出时间帮我。", selected: true },
];

interface TokenSlot {
  id: number;
  raw: string;
  isWord: boolean;
  /** Cleaned expected word (punctuation stripped). */
  expected: string;
  /** Trailing punctuation preserved visually after the word slot. */
  trailingPunct: string;
  /** Leading punctuation preserved visually before the word slot. */
  leadingPunct: string;
}

const LETTER_WIDTHS: Record<string, number> = {
  w: 1.45,
  m: 1.45,
  i: 0.55,
  l: 0.55,
  j: 0.65,
  f: 0.72,
  t: 0.72,
  r: 0.75,
  s: 0.85,
  "'": 0.5,
};

function calcWordWidthCh(word: string, showWidthHint: boolean): number {
  if (!showWidthHint) return 4.5;
  let w = 0;
  for (const ch of word.toLowerCase()) {
    w += LETTER_WIDTHS[ch] ?? 1.0;
  }
  return Math.max(2.5, Math.round((w + 1.1) * 10) / 10);
}

function normalizeAnswerWord(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/[‘’“”]/g, "'")
    .replace(/^[^a-z0-9']+|[^a-z0-9']+$/g, "");
}

function tokenizeSentence(text: string): TokenSlot[] {
  const parts = text
    .trim()
    .split(/\s+/)
    .filter((p) => p.length > 0);
  return parts.map((raw, id) => {
    const match = /^([^a-zA-Z0-9']*)([a-zA-Z0-9']+(?:[-'][a-zA-Z0-9']+)*)([^a-zA-Z0-9']*)$/.exec(raw);
    if (match === null) {
      return {
        id,
        raw,
        isWord: false,
        expected: "",
        leadingPunct: "",
        trailingPunct: "",
      };
    }
    return {
      id,
      raw,
      isWord: true,
      leadingPunct: match[1] ?? "",
      expected: match[2] ?? raw,
      trailingPunct: match[3] ?? "",
    };
  });
}

let sharedAudioCtx: AudioContext | null = null;
function getAudioCtx(): AudioContext | null {
  if (typeof window === "undefined") return null;
  if (sharedAudioCtx === null) {
    const Ctor = window.AudioContext;
    if (typeof Ctor === "function") {
      sharedAudioCtx = new Ctor();
    }
  }
  if (sharedAudioCtx !== null && sharedAudioCtx.state === "suspended") {
    void sharedAudioCtx.resume().catch(() => {});
  }
  return sharedAudioCtx;
}

function playSynthSound(kind: "type" | "right" | "error"): void {
  const ctx = getAudioCtx();
  if (ctx === null) return;
  const now = ctx.currentTime;

  if (kind === "type") {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(520 + Math.random() * 80, now);
    osc.frequency.exponentialRampToValueAtTime(180, now + 0.032);
    gain.gain.setValueAtTime(0.06, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.035);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.038);
    return;
  }

  if (kind === "error") {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sawtooth";
    osc.frequency.setValueAtTime(190, now);
    osc.frequency.exponentialRampToValueAtTime(135, now + 0.14);
    gain.gain.setValueAtTime(0.075, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.15);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.16);
    return;
  }

  // Cheerful two-note chime on sentence pass
  [523.25, 659.25, 783.99].forEach((freq, i) => {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    const t0 = now + i * 0.055;
    osc.frequency.setValueAtTime(freq, t0);
    gain.gain.setValueAtTime(0.07, t0);
    gain.gain.exponentialRampToValueAtTime(0.001, t0 + 0.18);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(t0);
    osc.stop(t0 + 0.2);
  });
}

function speakSingleWord(word: string): void {
  if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
  window.speechSynthesis.cancel();
  const utt = new SpeechSynthesisUtterance(word);
  utt.lang = "en-US";
  utt.rate = 0.92;
  window.speechSynthesis.speak(utt);
}

export function EarthwormPanel({
  activeSegment,
  segments = [],
  onReplay,
  onNextSegment,
  onSentencePassed,
}: EarthwormPanelProps) {
  const [subMode, setSubMode] = useState<JulebuSubMode>(() =>
    activeSegment.translation.trim().length > 0 ? "zh2en" : "blind",
  );
  const [soundOn, setSoundOn] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.julebu.sound") !== "0";
    } catch {
      return true;
    }
  });
  const [showWidthHint, setShowWidthHint] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.julebu.width") !== "0";
    } catch {
      return true;
    }
  });
  const [autoNext, setAutoNext] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.julebu.autoNext") === "1";
    } catch {
      return false;
    }
  });
  const [autoPlay, setAutoPlay] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem("echoloop.julebu.autoPlay") === "1";
    } catch {
      return false;
    }
  });
  const [passedIds, setPassedIds] = useState<string[]>([]);
  const [retryIds, setRetryIds] = useState<string[]>([]);
  const [totalTypedWords, setTotalTypedWords] = useState(0);
  const [totalElapsedMs, setTotalElapsedMs] = useState(0);
  const [aiExplainCache, setAiExplainCache] = useState<Record<string, string>>({});
  const [aiExplainLoading, setAiExplainLoading] = useState(false);
  const [aiExplainErr, setAiExplainErr] = useState<string | null>(null);

  const tokens = useMemo(() => tokenizeSentence(activeSegment.text), [activeSegment.text]);
  const wordSlots = useMemo(() => tokens.filter((t) => t.isWord), [tokens]);

  const [inputs, setInputs] = useState<string[]>([]);
  const [activeIdx, setActiveIdx] = useState<number>(0);
  const [wrongFlags, setWrongFlags] = useState<boolean[]>([]);
  const [phase, setPhase] = useState<InputPhase>("input");
  const [wrongAttempts, setWrongAttempts] = useState(0);
  const [showAnswerTip, setShowAnswerTip] = useState(false);
  const [shakeTick, setShakeTick] = useState(0);
  const [combo, setCombo] = useState(0);
  const [starred, setStarred] = useState(false);
  const [elapsedSec, setElapsedSec] = useState(0);

  const startAtRef = useRef<number>(Date.now());
  const isComposingRef = useRef(false);
  const hiddenInputRef = useRef<HTMLInputElement | null>(null);
  const onReplayRef = useRef(onReplay);
  onReplayRef.current = onReplay;
  const onNextSegmentRef = useRef(onNextSegment);
  onNextSegmentRef.current = onNextSegment;
  const autoPlayRef = useRef(autoPlay);
  autoPlayRef.current = autoPlay;

  const resetForSegment = useCallback(() => {
    const count = wordSlots.length;
    setInputs(Array.from({ length: count }, () => ""));
    setWrongFlags(Array.from({ length: count }, () => false));
    setActiveIdx(0);
    setPhase("input");
    setWrongAttempts(0);
    setShowAnswerTip(false);
    setStarred(false);
    startAtRef.current = Date.now();
    window.setTimeout(() => {
      hiddenInputRef.current?.focus();
    }, 30);
  }, [wordSlots.length]);

  useEffect(() => {
    resetForSegment();
    setAiExplainErr(null);
    if (autoPlayRef.current) {
      onReplayRef.current();
    }
  }, [activeSegment.id, resetForSegment]);

  // In Answer celebration screen, Enter / Space advances to next sentence
  useEffect(() => {
    if (phase !== "answer") return;
    const onGlobalKey = (e: KeyboardEvent): void => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        onNextSegmentRef.current();
      }
    };
    window.addEventListener("keydown", onGlobalKey);
    return () => {
      window.removeEventListener("keydown", onGlobalKey);
    };
  }, [phase]);

  const submitAll = useCallback(
    (currentInputs: string[]) => {
      if (wordSlots.length === 0) return;
      const nextWrong = wordSlots.map((slot, i) => {
        const typed = normalizeAnswerWord(currentInputs[i] ?? "");
        const expected = normalizeAnswerWord(slot.expected);
        return typed !== expected;
      });
      const allRight = nextWrong.every((w) => !w);
      setWrongFlags(nextWrong);

      if (allRight) {
        if (soundOn) playSynthSound("right");
        const durMs = Math.max(200, Date.now() - startAtRef.current);
        setCombo((c) => c + 1);
        setElapsedSec(Math.max(0.1, Math.round(durMs / 100) / 10));
        setTotalTypedWords((w) => w + wordSlots.length);
        setTotalElapsedMs((ms) => ms + durMs);
        setPassedIds((prev) => (prev.includes(activeSegment.id) ? prev : [...prev, activeSegment.id]));
        if (wrongAttempts === 0) {
          setRetryIds((prev) => prev.filter((id) => id !== activeSegment.id));
        }
        onSentencePassed?.(currentInputs.join(" "));
        if (autoNext) {
          onNextSegment();
        } else {
          setPhase("answer");
        }
        return;
      }

      if (soundOn) playSynthSound("error");
      setCombo(0);
      setPhase("fix");
      setShakeTick((k) => k + 1);
      setRetryIds((prev) => (prev.includes(activeSegment.id) ? prev : [...prev, activeSegment.id]));
      setWrongAttempts((n) => {
        const next = n + 1;
        if (next >= 3) setShowAnswerTip(true);
        return next;
      });
    },
    [wordSlots, soundOn, autoNext, onNextSegment, onSentencePassed, activeSegment.id, wrongAttempts],
  );

  const jumpToNextWrongWord = useCallback(
    (afterIdx: number, currentFlags: boolean[], currentInputs: string[]) => {
      const nextWrongIdx = currentFlags.findIndex((isErr, i) => i > afterIdx && isErr);
      if (nextWrongIdx >= 0) {
        const cleared = [...currentInputs];
        cleared[nextWrongIdx] = "";
        setInputs(cleared);
        setActiveIdx(nextWrongIdx);
        setPhase("fix-input");
        return true;
      }
      return false;
    },
    [],
  );

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>): void => {
    if (isComposingRef.current) return;

    if ((e.ctrlKey && e.key.toLowerCase() === "p") || (e.altKey && e.key.toLowerCase() === "r")) {
      e.preventDefault();
      onReplay();
      return;
    }
    if (e.altKey && e.key.toLowerCase() === "h") {
      e.preventDefault();
      setShowAnswerTip((v) => !v);
      return;
    }

    if (phase === "fix") {
      if (e.key === " " || e.key === "Backspace" || e.key === "Enter") {
        e.preventDefault();
        const firstWrong = wrongFlags.findIndex(Boolean);
        if (firstWrong >= 0) {
          const cleared = [...inputs];
          cleared[firstWrong] = "";
          setInputs(cleared);
          setActiveIdx(firstWrong);
          setPhase("fix-input");
        }
      }
      return;
    }

    if (e.key === "Enter") {
      e.preventDefault();
      submitAll(inputs);
      return;
    }

    if (e.key === " ") {
      e.preventDefault();
      if (soundOn) playSynthSound("type");
      if (phase === "fix-input") {
        const moved = jumpToNextWrongWord(activeIdx, wrongFlags, inputs);
        if (!moved) {
          submitAll(inputs);
        }
        return;
      }
      if (activeIdx < wordSlots.length - 1) {
        setActiveIdx(activeIdx + 1);
      } else {
        submitAll(inputs);
      }
      return;
    }

    if (e.key === "Backspace") {
      const cur = inputs[activeIdx] ?? "";
      if (cur.length === 0 && activeIdx > 0 && phase === "input") {
        e.preventDefault();
        setActiveIdx(activeIdx - 1);
        return;
      }
      if (e.ctrlKey) {
        e.preventDefault();
        const next = [...inputs];
        next[activeIdx] = "";
        setInputs(next);
        return;
      }
    }

    if (e.key === "ArrowLeft" && activeIdx > 0 && phase === "input") {
      e.preventDefault();
      setActiveIdx(activeIdx - 1);
      return;
    }
    if (e.key === "ArrowRight" && activeIdx < wordSlots.length - 1 && phase === "input") {
      e.preventDefault();
      setActiveIdx(activeIdx + 1);
      return;
    }

    if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey && soundOn) {
      playSynthSound("type");
    }
  };

  const handleCurrentWordChange = (val: string): void => {
    const cleaned = val.replace(/\s+/g, "");
    setInputs((prev) => {
      const next = [...prev];
      next[activeIdx] = cleaned;
      return next;
    });
  };

  if (wordSlots.length === 0) {
    return (
      <div className="flex flex-col items-center gap-3 rounded-lg border border-dashed border-zinc-800 bg-zinc-950/60 p-8 text-center text-xs text-zinc-400">
        <p>当前句段暂无英文文本（可能是静音片段或尚未加载字幕 / AI 识别）。</p>
        <div className="flex flex-wrap items-center justify-center gap-2">
          <button
            type="button"
            onClick={onNextSegment}
            className="el-btn el-btn-primary h-8 px-3 text-xs"
          >
            跳到下一句
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    );
  }

  const currentSegIndex = segments.findIndex((s) => s.id === activeSegment.id);
  const progressPct =
    segments.length > 0 && currentSegIndex >= 0
      ? Math.round(((currentSegIndex + 1) / segments.length) * 100)
      : 0;
  const sessionWpm =
    totalElapsedMs >= 1000 ? Math.round((totalTypedWords * 60_000) / totalElapsedMs) : 0;
  const aiExplainText = aiExplainCache[activeSegment.id] ?? null;

  const handleAskAiExplain = (): void => {
    setAiExplainErr(null);
    setAiExplainLoading(true);
    void askAiSentenceExplain(activeSegment.text, activeSegment.translation)
      .then((res) => {
        setAiExplainCache((prev) => ({ ...prev, [activeSegment.id]: res }));
      })
      .catch((err: unknown) => {
        setAiExplainErr(formatAiError(err));
      })
      .finally(() => {
        setAiExplainLoading(false);
      });
  };

  let wordCursor = -1;

  return (
    <div className="flex flex-col gap-4 rounded-xl border border-fuchsia-900/40 bg-zinc-950/80 p-5">
      {segments.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-400">
            <span>
              课程进度：第 {currentSegIndex >= 0 ? currentSegIndex + 1 : 1} / {segments.length} 句 ·
              已通关 {passedIds.length} 句
              {sessionWpm > 0 ? ` · ${String(sessionWpm)} WPM` : ""}
            </span>
            {retryIds.length > 0 && (
              <span className="rounded bg-rose-950/50 px-2 py-0.5 text-rose-300">
                错句待回炉：{retryIds.length} 句
              </span>
            )}
          </div>
          <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
            <div
              className="h-full bg-gradient-to-r from-fuchsia-500 to-sky-400 transition-all"
              style={{ width: `${String(progressPct)}%` }}
            />
          </div>
        </div>
      )}
      {/* Top Bar: sub-mode + toggles + combo */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-1 font-semibold text-fuchsia-300">
            <Keyboard className="h-3.5 w-3.5" />
            句乐部极速打字
          </span>
          <div className="flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 p-0.5">
            <button
              type="button"
              onClick={() => {
                setSubMode("zh2en");
                hiddenInputRef.current?.focus();
              }}
              className={`rounded px-2 py-0.5 ${
                subMode === "zh2en"
                  ? "bg-fuchsia-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              汉译英输出
            </button>
            <button
              type="button"
              onClick={() => {
                setSubMode("blind");
                hiddenInputRef.current?.focus();
              }}
              className={`rounded px-2 py-0.5 ${
                subMode === "blind"
                  ? "bg-fuchsia-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              盲听打字
            </button>
            <button
              type="button"
              onClick={() => {
                setSubMode("follow");
                hiddenInputRef.current?.focus();
              }}
              className={`rounded px-2 py-0.5 ${
                subMode === "follow"
                  ? "bg-fuchsia-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              看句跟打
            </button>
          </div>
          {combo > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full bg-amber-950/60 px-2 py-0.5 font-semibold text-amber-300">
              <Flame className="h-3 w-3" />
              {combo} 连击
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2 text-zinc-400">
          <label className="flex cursor-pointer items-center gap-1">
            <input
              type="checkbox"
              checked={showWidthHint}
              onChange={(e) => {
                const v = e.target.checked;
                setShowWidthHint(v);
                try {
                  window.localStorage.setItem("echoloop.julebu.width", v ? "1" : "0");
                } catch {
                  // ignore
                }
              }}
            />
            词宽提示
          </label>
          <label className="flex cursor-pointer items-center gap-1">
            <input
              type="checkbox"
              checked={autoPlay}
              onChange={(e) => {
                const v = e.target.checked;
                setAutoPlay(v);
                try {
                  window.localStorage.setItem("echoloop.julebu.autoPlay", v ? "1" : "0");
                } catch {
                  // ignore
                }
              }}
            />
            切句自动播音
          </label>
          <label className="flex cursor-pointer items-center gap-1">
            <input
              type="checkbox"
              checked={autoNext}
              onChange={(e) => {
                const v = e.target.checked;
                setAutoNext(v);
                try {
                  window.localStorage.setItem("echoloop.julebu.autoNext", v ? "1" : "0");
                } catch {
                  // ignore
                }
              }}
            />
            答对自动下一句
          </label>
          <button
            type="button"
            onClick={() => {
              setSoundOn((v) => {
                const next = !v;
                try {
                  window.localStorage.setItem("echoloop.julebu.sound", next ? "1" : "0");
                } catch {
                  // ignore
                }
                return next;
              });
            }}
            className="el-btn el-btn-sm"
            title="开关打字音效"
          >
            {soundOn ? <Volume2 className="h-3.5 w-3.5" /> : <VolumeX className="h-3.5 w-3.5" />}
            音效
          </button>
          <button
            type="button"
            onClick={() => {
              setShowAnswerTip((v) => !v);
              hiddenInputRef.current?.focus();
            }}
            className={`el-btn el-btn-sm ${showAnswerTip ? "el-btn-amber" : ""}`}
            title="显隐答案提示 (Alt+H)"
          >
            {showAnswerTip ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
            {showAnswerTip ? "隐藏答案" : "答案提示 (Alt+H)"}
          </button>
          <button
            type="button"
            disabled={aiExplainLoading}
            onClick={handleAskAiExplain}
            className="el-btn el-btn-sm el-btn-accent-soft disabled:opacity-40"
            title="调用 AI 拆解本句语法、地道搭配与连读要点"
          >
            <Sparkles className="h-3.5 w-3.5" />
            {aiExplainLoading ? "AI 解析中..." : "AI 精讲"}
          </button>
        </div>
      </div>

      {aiExplainErr !== null && (
        <div className="rounded-md border border-rose-800/70 bg-rose-950/30 px-3 py-2 text-xs text-rose-300">
          {aiExplainErr}
        </div>
      )}

      {aiExplainText !== null && (
        <div className="rounded-lg border border-sky-800/60 bg-sky-950/25 px-3.5 py-2.5 text-xs leading-relaxed whitespace-pre-wrap text-sky-100">
          <div className="mb-1 font-semibold text-sky-300">✨ AI 句子精讲</div>
          {aiExplainText}
        </div>
      )}

      {phase === "answer" ? (
        /* Earthworm Answer Celebration View */
        <div className="flex flex-col items-center gap-4 py-6 text-center">
          <div className="flex flex-wrap items-center justify-center gap-2 text-2xl font-semibold tracking-tight text-emerald-300 sm:text-3xl">
            {wordSlots.map((slot, idx) => (
              <button
                key={`${slot.expected}-${String(idx)}`}
                type="button"
                onClick={() => {
                  speakSingleWord(slot.expected);
                }}
                title="点击单词发音"
                className="rounded px-1.5 py-0.5 transition hover:bg-fuchsia-950/60 hover:text-fuchsia-300"
              >
                {slot.raw}
              </button>
            ))}
          </div>
          {activeSegment.translation.trim().length > 0 && (
            <p className="text-base text-zinc-300">{activeSegment.translation}</p>
          )}
          <p className="text-xs text-zinc-400">
            ✓ 本句通关 · 用时 {elapsedSec}s{combo > 1 ? ` · 🔥 ${String(combo)} 连击` : ""} · 按{" "}
            <kbd className="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-0.5 font-mono">
              Enter
            </kbd>{" "}
            或{" "}
            <kbd className="rounded border border-zinc-700 bg-zinc-900 px-1.5 py-0.5 font-mono">
              Space
            </kbd>{" "}
            进入下一句
          </p>
          <div className="flex flex-wrap items-center justify-center gap-2">
            <button type="button" onClick={resetForSegment} className="el-btn el-btn-sm">
              <RotateCcw className="h-3.5 w-3.5" />
              再来一遍
            </button>
            <button
              type="button"
              onClick={() => {
                void commands.starHardSentence(activeSegment.id, activeSegment.text, "dictation").then(() => {
                  setStarred(true);
                });
              }}
              className="el-btn el-btn-sm el-btn-amber"
            >
              <Star className="h-3.5 w-3.5" />
              {starred ? "已收藏 ✓" : "收藏难句"}
            </button>
            <button
              type="button"
              onClick={onNextSegment}
              className="el-btn el-btn-primary h-8 px-4 text-xs"
            >
              下一句
              <ArrowRight className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      ) : (
        /* Earthworm Question Underline Word Slots */
        <div
          className="flex flex-col items-center gap-5 py-4"
          onClick={() => {
            hiddenInputRef.current?.focus();
          }}
        >
          {/* Prompt Header: Chinese translation, Follow-along text, or Blind listening prompt */}
          <div className="text-center">
            {subMode === "follow" ? (
              <div className="flex flex-col gap-1">
                <p className="font-mono text-base text-sky-200/90">{activeSegment.text}</p>
                {activeSegment.translation.trim().length > 0 && (
                  <p className="text-sm text-zinc-400">{activeSegment.translation}</p>
                )}
              </div>
            ) : subMode === "zh2en" ? (
              activeSegment.translation.trim().length > 0 ? (
                <p className="text-lg font-medium text-zinc-100">{activeSegment.translation}</p>
              ) : (
                <div className="flex flex-col items-center gap-1.5">
                  <p className="text-xs text-amber-300/90">
                    当前句无中文译文，可按 Ctrl+P 盲听打字，或切换上方「看句跟打」对照原文练习
                  </p>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onReplay();
                      hiddenInputRef.current?.focus();
                    }}
                    className="inline-flex items-center gap-1.5 rounded-full border border-fuchsia-700/60 bg-fuchsia-950/30 px-3.5 py-1 text-xs text-fuchsia-200 hover:bg-fuchsia-900/40"
                  >
                    <Volume2 className="h-3.5 w-3.5" />
                    播放当前句原音 (Ctrl+P)
                  </button>
                </div>
              )
            ) : (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onReplay();
                  hiddenInputRef.current?.focus();
                }}
                className="inline-flex items-center gap-2 rounded-full border border-fuchsia-700/60 bg-fuchsia-950/30 px-4 py-1.5 text-xs text-fuchsia-200 hover:bg-fuchsia-900/40"
              >
                <Volume2 className="h-4 w-4" />
                盲听模式 · 点击或按 Ctrl+P 重听当前句
              </button>
            )}
          </div>

          {showAnswerTip && (
            <div className="rounded-md border border-amber-700/60 bg-amber-950/30 px-3.5 py-1.5 font-mono text-sm text-amber-200">
              {activeSegment.text}
            </div>
          )}

          {/* Underline Word Slots */}
          <div className="relative flex flex-wrap items-end justify-center gap-x-3 gap-y-4 px-2">
            {tokens.map((tok) => {
              if (!tok.isWord) {
                return (
                  <span
                    key={tok.id}
                    className="pb-1 text-2xl font-medium text-zinc-400 select-none sm:text-3xl"
                  >
                    {tok.raw}
                  </span>
                );
              }
              wordCursor += 1;
              const wIdx = wordCursor;
              const typed = inputs[wIdx] ?? "";
              const isActive = wIdx === activeIdx && phase !== "fix";
              const isWrong = wrongFlags[wIdx] === true;
              const widthCh = calcWordWidthCh(tok.expected, showWidthHint);

              const slotCls = isWrong
                ? "border-b-rose-500 text-rose-400 el-shake"
                : isActive
                  ? "border-b-fuchsia-500 text-fuchsia-300"
                  : typed.length > 0
                    ? "border-b-sky-500/70 text-zinc-100"
                    : "border-b-zinc-600 text-zinc-300";

              return (
                <span key={`${String(tok.id)}-${String(isWrong ? shakeTick : 0)}`} className="inline-flex items-end">
                  {tok.leadingPunct.length > 0 && (
                    <span className="pb-1 text-2xl text-zinc-400 sm:text-3xl">
                      {tok.leadingPunct}
                    </span>
                  )}
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      setActiveIdx(wIdx);
                      if (phase === "fix") setPhase("fix-input");
                      hiddenInputRef.current?.focus();
                    }}
                    style={{ minWidth: `${String(widthCh)}ch` }}
                    className={`min-h-[2.8rem] border-b-2 px-1 pb-1 text-center font-mono text-2xl leading-none transition-colors sm:text-3xl ${slotCls}`}
                  >
                    {typed}
                  </button>
                  {tok.trailingPunct.length > 0 && (
                    <span className="pb-1 text-2xl text-zinc-400 sm:text-3xl">
                      {tok.trailingPunct}
                    </span>
                  )}
                </span>
              );
            })}

            <input
              ref={hiddenInputRef}
              type="text"
              lang="en"
              autoComplete="off"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              aria-label="句乐部极速打字输入框"
              value={inputs[activeIdx] ?? ""}
              onChange={(e) => {
                handleCurrentWordChange(e.target.value);
              }}
              onKeyDown={handleKeyDown}
              onCompositionStart={() => {
                isComposingRef.current = true;
              }}
              onCompositionEnd={() => {
                isComposingRef.current = false;
              }}
              className="pointer-events-none absolute h-0 w-0 opacity-0"
            />
          </div>

          {/* Live status / keyboard shortcut hint */}
          <div className="flex flex-wrap items-center justify-center gap-3 text-xs text-zinc-400">
            {phase === "fix" ? (
              <span className="font-medium text-rose-400">
                有拼写错误（已错 {wrongAttempts} 次）：按 Space 或 Backspace 立即清空并修正第一个错词
              </span>
            ) : phase === "fix-input" ? (
              <span className="text-amber-300">
                纠错模式：改完当前词按 Space 跳下一个错词，按 Enter 重新提交
              </span>
            ) : (
              <span>
                直接敲键盘输入 · Space 切词 · Enter 提交判题 · Ctrl+P 重听 · Alt+H 答案提示
              </span>
            )}
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => {
                submitAll(inputs);
                hiddenInputRef.current?.focus();
              }}
              className="el-btn el-btn-primary h-8 px-4 text-xs"
            >
              提交检查 (Enter)
            </button>
            <button
              type="button"
              onClick={resetForSegment}
              className="el-btn el-btn-sm"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              清空重打
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
