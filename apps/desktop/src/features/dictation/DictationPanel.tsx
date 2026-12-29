import { CheckCircle2, Lightbulb, Play, SkipBack, SkipForward, Star } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type DictationCheckDto, type SegmentViewDto } from "../../bindings.js";

interface DictationPanelProps {
  activeSegment: SegmentViewDto | null;
  segments: SegmentViewDto[];
  onReplay: () => void;
  onPrevSegment: () => void;
  onNextSegment: () => void;
  onContinuousMode: () => void;
  onGoSpeaking?: () => void;
  onReplaySlow?: () => void;
}

type DictationMode = "sentence" | "free";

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

export function DictationPanel({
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
  const [liveCheck, setLiveCheck] = useState(true);
  const [showRef, setShowRef] = useState(false);
  const [hintLevel, setHintLevel] = useState<0 | 1 | 2 | 3>(0);
  const [starredMsg, setStarredMsg] = useState(false);
  const [result, setResult] = useState<DictationCheckDto | null>(null);

  const segId = activeSegment?.id ?? "";
  const input = drafts[segId] ?? "";
  const fullRefText = segments
    .map((s) => s.text.trim())
    .filter((s) => s.length > 0)
    .join(" ");

  useEffect(() => {
    setResult(null);
    setHintLevel(0);
    setStarredMsg(false);
  }, [segId, mode]);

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
    if (!liveCheck || mode !== "sentence" || activeSegment === null) return;
    if (input.trim().length === 0) {
      setResult(null);
      return;
    }
    let cancelled = false;
    void commands.checkDictationSentence(activeSegment.text, input, "en").then((res) => {
      if (!cancelled) setResult(res);
    });
    return () => {
      cancelled = true;
    };
  }, [liveCheck, mode, activeSegment, input]);

  if (activeSegment === null) {
    return (
      <section className="rounded-lg border border-dashed border-zinc-800 bg-zinc-900/40 p-8 text-center text-sm text-zinc-400">
        {t("dictation.noSegment")}
      </section>
    );
  }

  const handleCheck = (): void => {
    const refText = mode === "sentence" ? activeSegment.text : fullRefText;
    const typed = mode === "sentence" ? input : freeInput;
    void commands.checkDictationSentence(refText, typed, "en").then(setResult);
  };

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">{t("dictation.title")}</h2>
          <div className="flex items-center gap-1 rounded border border-zinc-800 bg-zinc-950 p-0.5 text-xs">
            <button
              type="button"
              onClick={() => {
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
          {mode === "sentence" ? (
            <>
              <div className="el-group">
                <button
                  type="button"
                  onClick={onPrevSegment}
                  className="el-group-btn"
                >
                  <SkipBack className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {t("player.prevSegment")}
                </button>
                <button
                  type="button"
                  onClick={onNextSegment}
                  className="el-group-btn"
                >
                  {t("player.nextSegment")}
                  <SkipForward className="h-3.5 w-3.5" strokeWidth={1.85} />
                </button>
              </div>
            </>
          ) : (
            <button
              type="button"
              onClick={onContinuousMode}
              className="el-btn el-btn-sm"
            >
              {t("dictation.continuousPlay")}
            </button>
          )}
          <button
            type="button"
            onClick={onReplay}
            className="el-btn el-btn-sm"
          >
            <Play className="h-3.5 w-3.5 fill-current" strokeWidth={1.85} />
            {t("player.playPause")}
          </button>
        </div>
      </div>

      {mode === "sentence" && (
        <div className="flex flex-col gap-2 text-xs text-zinc-400">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-4">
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

      <textarea
        rows={mode === "sentence" ? 3 : 8}
        value={mode === "sentence" ? input : freeInput}
        onChange={(e) => {
          const val = e.target.value;
          if (mode === "sentence") {
            setDrafts((prev) => ({ ...prev, [segId]: val }));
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
              void commands.starHardSentence(activeSegment.id, activeSegment.text).then(() => {
                setStarredMsg(true);
              });
            }}
            className="el-btn el-btn-amber h-9 px-3 text-xs"
          >
            <Star className="h-3.5 w-3.5" strokeWidth={1.85} />
            {starredMsg ? "已加入难句库 ✓" : "加入难句库"}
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
    </section>
  );
}
