import {
  CheckCircle2,
  History,
  Lightbulb,
  Play,
  RotateCcw,
  Save,
  SkipBack,
  SkipForward,
  Star,
  Volume2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type DictationCheckDto,
  type DictationSessionViewDto,
  type SegmentViewDto,
  type WordTimingViewDto,
} from "../../bindings.js";
import { BUILTIN_JULEBU_SENTENCES, EarthwormPanel } from "./EarthwormPanel.js";

interface DictationPanelProps {
  retrySegment?: string | null;
  activeSegment: SegmentViewDto | null;
  segments: SegmentViewDto[];
  onReplay: () => void;
  onPrevSegment: () => void;
  onNextSegment: () => void;
  onContinuousMode: () => void;
  onGoSpeaking?: () => void;
  onReplaySlow?: () => void;
}

type DictationMode = "julebu" | "word" | "sentence" | "free";
type ClozeDifficulty = "all" | "content" | "long";

interface ClozeSlot {
  index: number;
  text: string;
  key: string;
  blanked: boolean;
  filled: string | null;
  attempts: number;
  hintLevel: 0 | 1 | 2 | 3;
  startMs: number;
  endMs: number;
}

const FUNCTION_WORDS = new Set([
  "a", "an", "the", "in", "on", "at", "to", "for", "of", "with", "by", "from", "as",
  "is", "am", "are", "was", "were", "be", "been", "being", "have", "has", "had",
  "do", "does", "did", "will", "would", "can", "could", "may", "might", "shall",
  "should", "must", "i", "you", "he", "she", "it", "we", "they", "me", "him", "her",
  "us", "them", "my", "your", "his", "its", "our", "their", "this", "that", "these",
  "those", "and", "or", "but", "if", "so", "than",
]);

function normalizeWord(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/[’‘]/g, "'")
    .replace(/^[^a-z0-9']+|[^a-z0-9']+$/g, "");
}

function buildHintText(text: string, level: 1 | 2 | 3): string {
  if (level === 3) return text;
  return text
    .split(/(\s+)/)
    .map((part) => {
      if (part.trim().length === 0) return part;
      const chars = Array.from(part);
      if (chars.length <= 2) return level === 1 ? "_".repeat(chars.length) : part;
      if (level === 1) {
        return `${chars[0] ?? ""}${"_".repeat(chars.length - 1)}`;
      }
      return `${chars[0] ?? ""}${"_".repeat(chars.length - 2)}${chars[chars.length - 1] ?? ""}`;
    })
    .join("");
}

function buildClozeSlots(
  seg: SegmentViewDto,
  timings: WordTimingViewDto[],
  difficulty: ClozeDifficulty,
): ClozeSlot[] {
  const rawWords = seg.text
    .trim()
    .split(/\s+/)
    .filter((w) => w.length > 0);
  if (rawWords.length === 0) return [];

  const segStart = seg.startMs ?? 0;
  const segEnd = seg.endMs ?? segStart + 1000;
  const segDur = Math.max(100, segEnd - segStart);
  const totalChars = Math.max(
    1,
    rawWords.reduce((acc, w) => acc + Math.max(1, normalizeWord(w).length), 0),
  );

  let cursor = segStart;
  return rawWords.map((word, index) => {
    const key = normalizeWord(word);
    const charWeight = Math.max(1, key.length) / totalChars;
    const estStart = cursor;
    const estEnd = index === rawWords.length - 1 ? segEnd : cursor + segDur * charWeight;
    cursor = estEnd;

    const matched = timings[index];
    const startMs = Math.max(segStart, (matched?.startMs ?? estStart) - 60);
    const endMs = Math.min(segEnd, (matched?.endMs ?? estEnd) + 60);

    let blanked = key.length > 0;
    if (blanked && difficulty === "content" && FUNCTION_WORDS.has(key)) {
      blanked = false;
    } else if (blanked && difficulty === "long" && key.length < 5) {
      blanked = false;
    }

    return {
      index,
      text: word,
      key,
      blanked,
      filled: blanked ? null : word,
      attempts: 0,
      hintLevel: 0,
      startMs,
      endMs,
    };
  });
}

function computeClozeScore(slots: ClozeSlot[]): number {
  const blanked = slots.filter((s) => s.blanked);
  if (blanked.length === 0) return 100;
  const total = blanked.reduce((sum, s) => {
    if (s.filled === null) return sum;
    const errScore = s.attempts === 0 ? 1.0 : 0.5;
    const hintScore = s.hintLevel === 0 ? 1.0 : s.hintLevel === 1 ? 0.9 : s.hintLevel === 2 ? 0.7 : 0.4;
    return sum + Math.min(errScore, hintScore);
  }, 0);
  return Math.round((total / blanked.length) * 100);
}

function formatEpoch(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || sec <= 0) return "—";
  return new Date(sec * 1000).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function DictationPanel({
  retrySegment = null,
  activeSegment,
  segments,
  onReplay,
  onPrevSegment,
  onNextSegment,
  onContinuousMode,
  onGoSpeaking,
  onReplaySlow,
}: DictationPanelProps) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<DictationMode>("sentence");
  const [builtinIdx, setBuiltinIdx] = useState(0);
  const [useBuiltinCourse, setUseBuiltinCourse] = useState(false);
  const [clozeDifficulty, setClozeDifficulty] = useState<ClozeDifficulty>("content");
  const [clozeSlots, setClozeSlots] = useState<ClozeSlot[]>([]);
  const [clozeFocus, setClozeFocus] = useState<number | null>(null);
  const [clozeInput, setClozeInput] = useState("");
  const [clozeFeedback, setClozeFeedback] = useState<string | null>(null);

  const [drafts, setDrafts] = useState<Record<string, string>>(() => {
    try {
      const raw = window.localStorage.getItem("echoloop.dictation.drafts");
      return raw !== null ? (JSON.parse(raw) as Record<string, string>) : {};
    } catch {
      return {};
    }
  });
  const [freeInput, setFreeInput] = useState(() => {
    try {
      return window.localStorage.getItem("echoloop.dictation.free") ?? "";
    } catch {
      return "";
    }
  });
  const [vocabSize, setVocabSize] = useState<number>(() => {
    try {
      const raw = window.localStorage.getItem("echoloop.vocabSize");
      const parsed = raw !== null ? Number.parseInt(raw, 10) : 5000;
      return Number.isFinite(parsed) && parsed >= 1000 ? parsed : 5000;
    } catch {
      return 5000;
    }
  });

  const [liveCheck, setLiveCheck] = useState(retrySegment === null);
  const [showRef, setShowRef] = useState(false);
  const [hintLevel, setHintLevel] = useState<0 | 1 | 2 | 3>(0);
  const [starredMsg, setStarredMsg] = useState(false);
  const [result, setResult] = useState<DictationCheckDto | null>(null);

  const [sessionId, setSessionId] = useState<string | null>(null);
  const [history, setHistory] = useState<DictationSessionViewDto[]>([]);
  const [showHistory, setShowHistory] = useState(false);
  const [sessionNotice, setSessionNotice] = useState<string | null>(null);
  const segStartAtRef = useRef<number>(Date.now());
  const clozeInputRef = useRef<HTMLInputElement | null>(null);

  const segId = activeSegment?.id ?? "";
  // DCT-075: do not reveal or overwrite the ordinary draft during a retry.
  const [retryInput, setRetryInput] = useState("");
  const retry = retrySegment === segId;
  const input = retry ? retryInput : drafts[segId] ?? "";
  const fullRefText = useMemo(
    () =>
      segments
        .map((s) => s.text.trim())
        .filter((s) => s.length > 0)
        .join(" "),
    [segments],
  );

  const refreshHistory = useCallback(() => {
    void commands
      .listDictationHistory()
      .then(setHistory)
      .catch(() => {
        // ignore if no workspace active
      });
  }, []);

  useEffect(() => {
    refreshHistory();
  }, [refreshHistory, segId]);

  useEffect(() => {
    setResult(null);
    setHintLevel(0);
    setStarredMsg(false);
    setClozeInput("");
    setClozeFeedback(null);
    segStartAtRef.current = Date.now();
  }, [segId, mode]);

  useEffect(() => {
    if (mode !== "word" || activeSegment === null) return;
    let cancelled = false;
    void commands
      .getSegmentWords(activeSegment.id)
      .catch(() => [] as WordTimingViewDto[])
      .then((timings) => {
        if (cancelled) return;
        const built = buildClozeSlots(activeSegment, timings, clozeDifficulty);
        const firstBlank = built.find((s) => s.blanked && s.filled === null)?.index ?? null;
        setClozeSlots(built);
        setClozeFocus(firstBlank);
      });
    return () => {
      cancelled = true;
    };
  }, [mode, activeSegment, clozeDifficulty]);

  useEffect(() => {
    try {
      window.localStorage.setItem("echoloop.dictation.drafts", JSON.stringify(drafts));
    } catch {
      // ignore storage errors
    }
  }, [drafts]);

  useEffect(() => {
    try {
      window.localStorage.setItem("echoloop.dictation.free", freeInput);
    } catch {
      // ignore storage errors
    }
  }, [freeInput]);

  useEffect(() => {
    try {
      window.localStorage.setItem("echoloop.vocabSize", String(vocabSize));
    } catch {
      // ignore storage errors
    }
  }, [vocabSize]);

  useEffect(() => {
    if (!liveCheck || mode !== "sentence" || activeSegment === null) return;
    if (input.trim().length === 0) {
      setResult(null);
      return;
    }
    let cancelled = false;
    void commands.checkDictationSentence(activeSegment.text, input, "en", vocabSize).then((res) => {
      if (!cancelled) setResult(res);
    });
    return () => {
      cancelled = true;
    };
  }, [liveCheck, mode, activeSegment, input, vocabSize]);

  const ensureSessionAndSave = useCallback(
    async (targetSegId: string, typedText: string, attempts = 1): Promise<string | null> => {
      try {
        let activeSid = sessionId;
        if (activeSid === null) {
          activeSid = await commands.startDictationSession(mode);
          setSessionId(activeSid);
        }
        const elapsed = Math.max(0, Date.now() - segStartAtRef.current);
        await commands.saveDictationItem(activeSid, targetSegId, typedText, attempts, elapsed);
        return activeSid;
      } catch {
        setSessionNotice(t("focus.saveError"));
        return null;
      }
    },
    [sessionId, mode, t],
  );

  const handleFinishSession = (): void => {
    if (activeSegment === null) return;
    const typedText =
      mode === "word"
        ? clozeSlots.map((s) => s.filled ?? "").join(" ")
        : mode === "sentence"
          ? input
          : freeInput;
    void (async () => {
      const sid = await ensureSessionAndSave(activeSegment.id, typedText, 1);
      if (sid === null) return;
      try {
        const rep = await commands.finishDictationSession(sid, "en");
        setSessionId(null);
        setSessionNotice(
          `成绩单已保存：${rep.score !== null ? `${String(rep.score)} 分` : "无参考文本"}（正确 ${String(rep.c)}/${String(rep.n)}）`,
        );
        refreshHistory();
      } catch {
        setSessionNotice("保存成绩单失败，请确认已打开媒体文件。");
      }
    })();
  };

  if (activeSegment === null) {
    const demoSeg =
      BUILTIN_JULEBU_SENTENCES[builtinIdx % BUILTIN_JULEBU_SENTENCES.length] ??
      BUILTIN_JULEBU_SENTENCES[0];
    if (demoSeg === undefined) return null;
    const speakDemo = (): void => {
      if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
      window.speechSynthesis.cancel();
      const utt = new SpeechSynthesisUtterance(demoSeg.text);
      utt.lang = "en-US";
      utt.rate = 0.92;
      window.speechSynthesis.speak(utt);
    };
    return (
      <section className="flex flex-col gap-4 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
          <span>未打开本地媒体文件，已自动加载「句乐部内置示范课程（10 句双语）」可直接练习：</span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => {
                setBuiltinIdx((i) => (i - 1 + BUILTIN_JULEBU_SENTENCES.length) % BUILTIN_JULEBU_SENTENCES.length);
              }}
              className="el-btn el-btn-sm"
            >
              上一句
            </button>
            <button
              type="button"
              onClick={() => {
                setBuiltinIdx((i) => (i + 1) % BUILTIN_JULEBU_SENTENCES.length);
              }}
              className="el-btn el-btn-sm"
            >
              下一句
            </button>
          </div>
        </div>
        <EarthwormPanel
          activeSegment={demoSeg}
          segments={[...BUILTIN_JULEBU_SENTENCES]}
          onReplay={speakDemo}
          onNextSegment={() => {
            setBuiltinIdx((i) => (i + 1) % BUILTIN_JULEBU_SENTENCES.length);
          }}
        />
      </section>
    );
  }

  const handleCheck = (): void => {
    const refText = mode === "sentence" ? activeSegment.text : fullRefText;
    const typed = mode === "sentence" ? input : freeInput;
    void commands.checkDictationSentence(refText, typed, "en", vocabSize).then((res) => {
      setResult(res);
      void ensureSessionAndSave(activeSegment.id, typed, 1);
    });
  };

  const playClozeSlot = (slot: ClozeSlot): void => {
    void commands.playRegion(slot.startMs, slot.endMs);
  };

  const handleClozeSubmit = (): void => {
    const trimmed = clozeInput.trim();
    if (trimmed.length === 0) {
      if (clozeFocus !== null) {
        const slot = clozeSlots[clozeFocus];
        if (slot !== undefined) playClozeSlot(slot);
      } else {
        onReplay();
      }
      return;
    }

    const norm = normalizeWord(trimmed);
    if (norm.length === 0) {
      setClozeInput("");
      return;
    }

    const nextSlots = clozeSlots.map((s) => ({ ...s }));
    const focusIdx = clozeFocus;

    if (
      focusIdx !== null &&
      nextSlots[focusIdx] !== undefined &&
      nextSlots[focusIdx].blanked &&
      nextSlots[focusIdx].filled === null &&
      nextSlots[focusIdx].key === norm
    ) {
      nextSlots[focusIdx].filled = nextSlots[focusIdx].text;
      const nextUnfilled =
        nextSlots.find((s, i) => i > focusIdx && s.blanked && s.filled === null)?.index ??
        nextSlots.find((s) => s.blanked && s.filled === null)?.index ??
        null;
      setClozeSlots(nextSlots);
      setClozeFocus(nextUnfilled);
      setClozeInput("");
      setClozeFeedback(
        nextUnfilled === null ? "本句抠词全部完成！" : `✓ 命中「${nextSlots[focusIdx].text}」`,
      );
      if (nextUnfilled === null) {
        void ensureSessionAndSave(
          activeSegment.id,
          nextSlots.map((s) => s.filled ?? "").join(" "),
          1,
        );
      }
      return;
    }

    // Out-of-order match (AT-DCT-003): fill leftmost matching blank without moving focus
    const outOfOrder = nextSlots.find((s) => s.blanked && s.filled === null && s.key === norm);
    if (outOfOrder !== undefined) {
      outOfOrder.filled = outOfOrder.text;
      const anyLeft = nextSlots.some((s) => s.blanked && s.filled === null);
      setClozeSlots(nextSlots);
      if (!anyLeft) {
        setClozeFocus(null);
        setClozeFeedback("本句抠词全部完成！");
        void ensureSessionAndSave(
          activeSegment.id,
          nextSlots.map((s) => s.filled ?? "").join(" "),
          1,
        );
      } else {
        setClozeFeedback(`✓ 乱序归位「${outOfOrder.text}」（焦点保持不变）`);
      }
      setClozeInput("");
      return;
    }

    if (focusIdx !== null && nextSlots[focusIdx] !== undefined) {
      nextSlots[focusIdx].attempts += 1;
      setClozeSlots(nextSlots);
      setClozeFeedback(`× 未匹配当前空位（已尝试 ${String(nextSlots[focusIdx].attempts)} 次，可按 Alt+H 获取提示）`);
      playClozeSlot(nextSlots[focusIdx]);
    }
    setClozeInput("");
  };

  const revealClozeHint = (): void => {
    if (clozeFocus === null) return;
    setClozeSlots((prev) =>
      prev.map((s) => {
        if (s.index !== clozeFocus) return s;
        const nextLvl = (s.hintLevel >= 3 ? 3 : s.hintLevel + 1) as 0 | 1 | 2 | 3;
        return { ...s, hintLevel: nextLvl };
      }),
    );
  };

  const clozeBlankCount = clozeSlots.filter((s) => s.blanked).length;
  const clozeFilledCount = clozeSlots.filter((s) => s.blanked && s.filled !== null).length;
  const clozeScore = computeClozeScore(clozeSlots);

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">{t("dictation.title")}</h2>
          <div className="flex items-center gap-1 rounded border border-zinc-800 bg-zinc-950 p-0.5 text-xs">
            <button
              type="button"
              onClick={() => {
                if (mode !== "julebu") setSessionId(null);
                setMode("julebu");
              }}
              className={`rounded px-2.5 py-1 ${
                mode === "julebu"
                  ? "bg-fuchsia-600 text-white"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              句乐部打字
            </button>
            <button
              type="button"
              onClick={() => {
                if (mode !== "word") setSessionId(null);
                setMode("word");
              }}
              className={`rounded px-2.5 py-1 ${
                mode === "word" ? "bg-sky-600 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              抠词听写
            </button>
            <button
              type="button"
              onClick={() => {
                if (mode !== "sentence") setSessionId(null);
                setMode("sentence");
              }}
              className={`rounded px-2.5 py-1 ${
                mode === "sentence" ? "bg-sky-600 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {t("dictation.sentenceMode")}
            </button>
            <button
              type="button"
              onClick={() => {
                if (mode !== "free") setSessionId(null);
                setMode("free");
              }}
              className={`rounded px-2.5 py-1 ${
                mode === "free" ? "bg-sky-600 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {t("dictation.freeMode")}
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          {mode !== "free" ? (
            <div className="el-group">
              <button type="button" onClick={onPrevSegment} className="el-group-btn">
                <SkipBack className="h-3.5 w-3.5" strokeWidth={1.85} />
                {t("player.prevSegment")}
              </button>
              <button type="button" onClick={onNextSegment} className="el-group-btn">
                {t("player.nextSegment")}
                <SkipForward className="h-3.5 w-3.5" strokeWidth={1.85} />
              </button>
            </div>
          ) : (
            <button type="button" onClick={onContinuousMode} className="el-btn el-btn-sm">
              {t("dictation.continuousPlay")}
            </button>
          )}
          <button type="button" onClick={onReplay} className="el-btn el-btn-sm">
            <Play className="h-3.5 w-3.5 fill-current" strokeWidth={1.85} />
            {t("player.playPause")}
          </button>
          <button
            type="button"
            onClick={handleFinishSession}
            title="将本轮听写成绩保存到数据库"
            className="el-btn el-btn-sm"
          >
            <Save className="h-3.5 w-3.5" strokeWidth={1.85} />
            保存成绩单
          </button>
          <button
            type="button"
            onClick={() => {
              setShowHistory((v) => !v);
              refreshHistory();
            }}
            className={`el-btn el-btn-sm ${showHistory ? "el-btn-primary" : ""}`}
          >
            <History className="h-3.5 w-3.5" strokeWidth={1.85} />
            历史 ({history.length})
          </button>
        </div>
      </div>

      {sessionNotice !== null && (
        <div className="flex items-center justify-between rounded border border-emerald-800/60 bg-emerald-950/30 px-3 py-1.5 text-xs text-emerald-300">
          <span>{sessionNotice}</span>
          <button
            type="button"
            onClick={() => {
              setSessionNotice(null);
            }}
            className="text-emerald-400 hover:underline"
          >
            关闭
          </button>
        </div>
      )}

      {showHistory && (
        <div className="flex flex-col gap-2 rounded-md border border-zinc-800 bg-zinc-950/70 p-3 text-xs">
          <div className="flex items-center justify-between">
            <span className="font-semibold text-zinc-200">本素材听写历史成绩单</span>
            <span className="text-zinc-500">共 {history.length} 条记录</span>
          </div>
          {history.length === 0 ? (
            <p className="text-zinc-500">暂无已保存的听写成绩单，点击上方「保存成绩单」即可归档。</p>
          ) : (
            <div className="flex max-h-40 flex-col gap-1 overflow-y-auto">
              {history.map((item) => (
                <div
                  key={item.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-zinc-800/80 bg-zinc-900/60 px-2.5 py-1.5"
                >
                  <div className="flex items-center gap-2">
                    <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[11px] text-sky-300">
                      {item.mode === "word"
                        ? "抠词"
                        : item.mode === "free"
                          ? "自由"
                          : "单句"}
                    </span>
                    <span className="text-zinc-400">{formatEpoch(item.finishedAt ?? item.startedAt)}</span>
                  </div>
                  {item.report !== null && item.report !== undefined && (
                    <div className="flex items-center gap-3">
                      <span className="font-semibold text-emerald-400">
                        {item.report.score !== null && item.report.score !== undefined
                          ? `${String(item.report.score)} 分`
                          : "无参考"}
                      </span>
                      <span className="text-zinc-400">
                        对 {item.report.c}/{item.report.n} · 错 {item.report.s} · 漏 {item.report.d}
                      </span>
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {mode === "julebu" && (() => {
        const hasAudioText = activeSegment.text.trim().length > 0;
        const fallbackDemo =
          BUILTIN_JULEBU_SENTENCES[builtinIdx % BUILTIN_JULEBU_SENTENCES.length] ??
          BUILTIN_JULEBU_SENTENCES[0];
        const activeJulebuSeg =
          (useBuiltinCourse || !hasAudioText) && fallbackDemo !== undefined
            ? fallbackDemo
            : activeSegment;
        const isUsingDemo = useBuiltinCourse || !hasAudioText;
        const speakDemo = (): void => {
          if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
          window.speechSynthesis.cancel();
          const utt = new SpeechSynthesisUtterance(activeJulebuSeg.text);
          utt.lang = "en-US";
          utt.rate = 0.92;
          window.speechSynthesis.speak(utt);
        };
        return (
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
              <span>
                {isUsingDemo
                  ? !hasAudioText && !useBuiltinCourse
                    ? "当前音频句段暂无文本，已自动切换「句乐部内置示范句」（也可点击下一句切到有文本句段）"
                    : "正在练习：句乐部内置示范课程（10 句双语）"
                  : "正在练习：当前音频/字幕句段"}
              </span>
              <button
                type="button"
                onClick={() => {
                  setUseBuiltinCourse((v) => !v);
                }}
                className="rounded border border-zinc-700 px-2.5 py-0.5 text-zinc-300 hover:bg-zinc-800"
              >
                {useBuiltinCourse ? "切回当前音频句段" : "切换内置双语示范句"}
              </button>
            </div>
            <EarthwormPanel
              activeSegment={activeJulebuSeg}
              segments={isUsingDemo ? [...BUILTIN_JULEBU_SENTENCES] : segments}
              onReplay={isUsingDemo ? speakDemo : onReplay}
              onNextSegment={
                isUsingDemo
                  ? () => {
                      setBuiltinIdx((i) => (i + 1) % BUILTIN_JULEBU_SENTENCES.length);
                    }
                  : onNextSegment
              }
              onSentencePassed={(typed) => {
                if (!isUsingDemo) {
                  void ensureSessionAndSave(activeSegment.id, typed, 1);
                }
              }}
            />
          </div>
        );
      })()}

      {mode === "word" && (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
            <div className="flex flex-wrap items-center gap-2">
              <span>挖空难度：</span>
              {(
                [
                  ["all", "全部挖空"],
                  ["content", "核心实词"],
                  ["long", "长词挑战 (≥5字母)"],
                ] as const
              ).map(([val, label]) => (
                <button
                  key={val}
                  type="button"
                  onClick={() => {
                    setClozeDifficulty(val);
                  }}
                  className={`rounded px-2 py-0.5 ${
                    clozeDifficulty === val
                      ? "bg-sky-600 text-white"
                      : "border border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
            <div className="flex items-center gap-2">
              <span className="text-emerald-400">
                进度 {clozeFilledCount}/{clozeBlankCount} · 得分 {clozeScore}
              </span>
              <button
                type="button"
                onClick={revealClozeHint}
                disabled={clozeFocus === null}
                className="el-btn el-btn-sm el-btn-amber disabled:opacity-40"
              >
                <Lightbulb className="h-3.5 w-3.5" strokeWidth={1.85} />
                词提示 (Alt+H)
              </button>
              <button
                type="button"
                onClick={() => {
                  const reset = clozeSlots.map((s) => ({
                    ...s,
                    filled: s.blanked ? null : s.text,
                    attempts: 0,
                    hintLevel: 0 as const,
                  }));
                  setClozeSlots(reset);
                  setClozeFocus(reset.find((s) => s.blanked)?.index ?? null);
                  setClozeFeedback(null);
                }}
                className="el-btn el-btn-sm"
              >
                <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.85} />
                重做本句
              </button>
            </div>
          </div>

          {clozeSlots.length === 0 ? (
            <p className="rounded border border-dashed border-zinc-800 p-4 text-center text-xs text-zinc-500">
              当前句段无文本，请先通过字幕或 AI 识别生成文本后再使用抠词听写。
            </p>
          ) : (
            <>
              <div className="flex flex-wrap gap-2 rounded-md border border-zinc-800 bg-zinc-950/70 p-3 text-sm leading-relaxed">
                {clozeSlots.map((slot) => {
                  if (!slot.blanked) {
                    return (
                      <span key={slot.index} className="px-1 py-0.5 text-zinc-400">
                        {slot.text}
                      </span>
                    );
                  }
                  const isFocused = clozeFocus === slot.index;
                  if (slot.filled !== null) {
                    return (
                      <button
                        key={slot.index}
                        type="button"
                        onClick={() => {
                          playClozeSlot(slot);
                        }}
                        title="点击重听该词"
                        className="inline-flex items-center gap-1 rounded border border-emerald-700/60 bg-emerald-950/40 px-2 py-0.5 text-emerald-300 hover:bg-emerald-900/40"
                      >
                        {slot.filled}
                      </button>
                    );
                  }
                  const placeholder =
                    slot.hintLevel !== 0
                      ? buildHintText(slot.text, slot.hintLevel)
                      : "_".repeat(Math.max(3, Math.min(10, slot.key.length)));
                  return (
                    <button
                      key={slot.index}
                      type="button"
                      onClick={() => {
                        setClozeFocus(slot.index);
                        playClozeSlot(slot);
                        clozeInputRef.current?.focus();
                      }}
                      title="点击聚焦并复读该词区间"
                      className={`inline-flex items-center gap-1 rounded border px-2 py-0.5 font-mono text-xs transition ${
                        isFocused
                          ? "border-sky-500 bg-sky-950/50 text-sky-200 ring-1 ring-sky-500/60"
                          : "border-zinc-700 bg-zinc-900 text-zinc-400 hover:border-zinc-500"
                      }`}
                    >
                      <Volume2 className="h-3 w-3 opacity-70" />
                      {placeholder}
                    </button>
                  );
                })}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <input
                  ref={clozeInputRef}
                  type="text"
                  value={clozeInput}
                  onChange={(e) => {
                    setClozeInput(e.target.value);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      handleClozeSubmit();
                    } else if (e.altKey && e.key.toLowerCase() === "h") {
                      e.preventDefault();
                      revealClozeHint();
                    }
                  }}
                  placeholder="输入听到的单词按 Enter/空格提交（支持乱序归位；空回车重听当前词）"
                  className="min-w-64 flex-1 rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
                />
                <button
                  type="button"
                  onClick={handleClozeSubmit}
                  className="el-btn el-btn-primary h-9 px-4 text-sm"
                >
                  提交单词
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void commands.starHardSentence(activeSegment.id, activeSegment.text, "dictation").then(() => {
                      setStarredMsg(true);
                    });
                  }}
                  className="el-btn el-btn-amber h-9 px-3 text-xs"
                >
                  <Star className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {starredMsg ? t("library.saved") : t("library.save")}
                </button>
              </div>
              {clozeFeedback !== null && (
                <p className="text-xs text-sky-300">{clozeFeedback}</p>
              )}
            </>
          )}
        </div>
      )}

      {mode === "sentence" && (
        <div className="flex flex-col gap-2 text-xs text-zinc-400">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-4">
              <label className="flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={liveCheck}
                  onChange={(e) => {
                    setLiveCheck(e.target.checked);
                  }}
                />
                {t("dictation.liveCheck")}
              </label>
              <label className="flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={showRef}
                  onChange={(e) => {
                    setShowRef(e.target.checked);
                  }}
                />
                {t("dictation.showRef")}
              </label>
              <label className="flex items-center gap-1.5">
                <span>词汇量基准</span>
                <select
                  value={vocabSize}
                  onChange={(e) => {
                    setVocabSize(Number.parseInt(e.target.value, 10));
                  }}
                  className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 text-xs text-zinc-200"
                >
                  <option value={3000}>3000（初中/四级）</option>
                  <option value={5000}>5000（默认/六级）</option>
                  <option value={8000}>8000（雅思/托福）</option>
                  <option value={12000}>12000（进阶）</option>
                </select>
              </label>
            </div>
            <button
              type="button"
              title="逐级揭示提示 (Alt+H)"
              onClick={() => {
                setHintLevel((lvl) => (lvl >= 3 ? 0 : ((lvl + 1) as 0 | 1 | 2 | 3)));
              }}
              className={`el-btn el-btn-sm ${hintLevel > 0 ? "el-btn-amber" : ""}`}
            >
              <Lightbulb className="h-3.5 w-3.5" strokeWidth={1.85} />
              {hintLevel === 0
                ? "分级提示 (Alt+H)"
                : hintLevel === 1
                  ? "提示 1/3：首字母骨架"
                  : hintLevel === 2
                    ? "提示 2/3：首尾字母"
                    : "提示 3/3：完整原文"}
            </button>
          </div>
          {(showRef || hintLevel > 0) && activeSegment.text.length > 0 && (
            <div className="rounded-lg border border-amber-800/50 bg-amber-950/25 px-3 py-1.5 font-mono text-xs text-amber-300">
              {showRef ? activeSegment.text : buildHintText(activeSegment.text, hintLevel as 1 | 2 | 3)}
            </div>
          )}
        </div>
      )}

      {mode !== "word" && mode !== "julebu" && (
        <>
          {retry && mode === "sentence" && <p className="text-xs text-sky-300">{t("focus.retry")}</p>}
          <textarea
            rows={mode === "sentence" ? 3 : 8}
            value={mode === "sentence" ? input : freeInput}
            onChange={(e) => {
              const val = e.target.value;
              if (mode === "sentence") {
                if (retry) setRetryInput(val);
                else setDrafts((prev) => ({ ...prev, [segId]: val }));
              } else {
                setFreeInput(val);
              }
            }}
            onKeyDown={(e) => {
              if (e.ctrlKey && e.key === "Enter") {
                e.preventDefault();
                handleCheck();
              } else if (e.altKey && e.key.toLowerCase() === "h" && mode === "sentence") {
                e.preventDefault();
                setHintLevel((lvl) => (lvl >= 3 ? 0 : ((lvl + 1) as 0 | 1 | 2 | 3)));
              }
            }}
            placeholder={
              mode === "sentence" ? t("dictation.inputPlaceholder") : t("dictation.freePlaceholder")
            }
            className="w-full rounded-md border border-zinc-700 bg-zinc-950 p-3 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
          />

          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={handleCheck}
              className="el-btn el-btn-primary h-9 px-4 text-sm"
            >
              <CheckCircle2 className="h-4 w-4" strokeWidth={1.85} />
              {mode === "sentence" ? t("dictation.check") : t("dictation.checkFull")}
            </button>
            {mode === "sentence" && (
              <button
                type="button"
                onClick={() => {
                  void commands.starHardSentence(activeSegment.id, activeSegment.text, "dictation").then(() => {
                    setStarredMsg(true);
                  });
                }}
                className="el-btn el-btn-amber h-9 px-3 text-xs"
              >
                <Star className="h-3.5 w-3.5" strokeWidth={1.85} />
                {starredMsg ? t("library.saved") : t("library.save")}
              </button>
            )}
            {result !== null && (
              <span className="text-sm font-semibold text-emerald-400">
                {t("dictation.score", { score: result.score })}
                {hintLevel > 0 ? "（已用提示）" : ""}
              </span>
            )}
          </div>

          {result !== null && (
            <div className="flex flex-col gap-2 rounded-md border border-zinc-800 bg-zinc-950/70 p-3">
              <p className="text-xs text-zinc-400">
                {t("dictation.stats", {
                  n: result.n,
                  c: result.c,
                  s: result.s,
                  d: result.d,
                  i: result.i,
                })}
              </p>
              <div className="flex flex-wrap gap-1.5 text-sm leading-relaxed">
                {result.items.map((item, idx) => {
                  if (item.status === "correct") {
                    return (
                      <span key={`${item.reference}-${String(idx)}`} className="text-zinc-100">
                        {item.reference}
                      </span>
                    );
                  }
                  if (item.status === "missing") {
                    return (
                      <span
                        key={`${item.reference}-${String(idx)}`}
                        className="rounded bg-zinc-800 px-1 text-zinc-400"
                      >
                        [{item.reference}]
                      </span>
                    );
                  }
                  if (item.status === "spelling") {
                    return (
                      <span
                        key={`${item.reference}-${String(idx)}`}
                        title={item.reference}
                        className="text-amber-400 underline decoration-wavy"
                      >
                        {item.typed ?? item.reference}
                      </span>
                    );
                  }
                  return (
                    <span key={`${item.reference}-${String(idx)}`} className="inline-flex gap-1">
                      <span className="text-rose-400 line-through">{item.typed ?? ""}</span>
                      <span className="text-emerald-300">{item.reference}</span>
                    </span>
                  );
                })}
              </div>
              {result.extras.length > 0 && (
                <p className="text-xs text-zinc-500">
                  {t("dictation.extras")}:{" "}
                  <span className="line-through">{result.extras.join(" ")}</span>
                </p>
              )}
              {result.diagnosis !== null &&
                result.diagnosis !== undefined &&
                result.diagnosis.items.length > 0 && (
                  <div className="mt-2 flex flex-col gap-2 border-t border-zinc-800 pt-2.5 text-xs">
                    <div className="flex flex-wrap items-center gap-3 text-zinc-300">
                      <span className="font-semibold text-zinc-200">错误归因：</span>
                      <span>拼写 {result.diagnosis.spellingCount}</span>
                      <span>词形/功能词 {result.diagnosis.morphologyCount}</span>
                      <span>词汇 {result.diagnosis.vocabCount}</span>
                      <span className="text-sky-300">语音感知 {result.diagnosis.phoneticCount}</span>
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {result.diagnosis.items.map((d, dIdx) => (
                        <span
                          key={`${d.reference}-${String(dIdx)}`}
                          className="inline-flex items-center gap-1 rounded border border-zinc-800 bg-zinc-900 px-2 py-0.5 text-zinc-300"
                        >
                          <span className="font-medium text-amber-300">{d.reference}</span>
                          {d.phoneticTags.length > 0 && (
                            <span className="text-[10px] text-sky-400">
                              [{d.phoneticTags.join(" · ")}]
                            </span>
                          )}
                        </span>
                      ))}
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded bg-sky-950/30 px-2.5 py-1.5 text-sky-200">
                      <span>💡 {result.diagnosis.recommendation}</span>
                      <button
                        type="button"
                        onClick={() => {
                          if (result.diagnosis?.recommendedAction === "practice_speaking") {
                            onGoSpeaking?.();
                          } else {
                            onReplaySlow?.();
                          }
                        }}
                        className="rounded bg-sky-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-sky-500"
                      >
                        {result.diagnosis.recommendedAction === "practice_speaking"
                          ? "去口语跟读"
                          : "0.75x 慢速重听"}
                      </button>
                    </div>
                  </div>
                )}
            </div>
          )}
        </>
      )}
    </section>
  );
}
