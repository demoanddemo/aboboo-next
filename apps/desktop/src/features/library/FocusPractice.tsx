import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight, Headphones, Mic, PenLine } from "lucide-react";
import type { FocusViewDto, HardSentenceViewDto } from "../../bindings.js";

export type Practice = (item: { path: string; id: string }, tab: "listen" | "dictation" | "speaking") => void;

interface Props {
  attempts: FocusViewDto[];
  saved: HardSentenceViewDto[];
  loading: boolean;
  onPractice: Practice;
}

const groups = ["dictation", "speaking", "saved"] as const;

// DCT-075, ORL-020, LIB-072. Never put a hidden answer in the DOM.
export function FocusPractice({ attempts, saved, loading, onPractice }: Props) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<typeof groups[number] | null>(null);
  const [index, setIndex] = useState(0);
  const [revealed, setRevealed] = useState<string | null>(null);
  const queues = {
    dictation: attempts.filter(row => row.source === "dictation"),
    speaking: attempts.filter(row => row.source === "speaking"),
    saved: saved.filter(row => !row.changed),
  };
  const group = filter ?? groups.find(key => queues[key].length > 0) ?? "dictation";
  const rows = queues[group];
  const current = Math.min(index, Math.max(0, rows.length - 1));
  const item = rows[current];
  const select = (next: number) => { setRevealed(null); setIndex(next); };
  return <section className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 className="font-semibold">{t("focus.title")}</h2>
        <p className="mt-1 text-xs text-zinc-400">{t("focus.rule")}</p>
      </div>
      <div className="el-group">
        {groups.map(key => <button type="button" className="el-group-btn" key={key}
          data-active={key === group} aria-pressed={key === group}
          onClick={() => { setFilter(key); select(0); }}>
          {t(`focus.${key}`)} <span className="tabular-nums">{queues[key].length}</span>
        </button>)}
      </div>
    </div>
    {item ? <div className="mt-4 rounded-lg border border-zinc-800 bg-zinc-950/60 p-4">
      <div className="flex items-center gap-2 text-xs text-zinc-400">
        <span className="truncate" title={item.path}>{item.path.split(/[\\/]/).pop()}</span>
        <span className="ml-auto shrink-0 tabular-nums">{current + 1} / {rows.length}</span>
        <button type="button" className="el-btn el-btn-sm" aria-label={t("focus.prev")}
          disabled={current === 0} onClick={() => { select(current - 1); }}><ChevronLeft size={15} /></button>
        <button type="button" className="el-btn el-btn-sm" aria-label={t("focus.next")}
          disabled={current + 1 >= rows.length} onClick={() => { select(current + 1); }}><ChevronRight size={15} /></button>
      </div>
      {revealed === item.id ? <div className="my-3">
        <p className="break-words text-lg leading-relaxed">{item.snapshotText || t("player.noText")}</p>
        {"words" in item && <div className="mt-2 flex flex-wrap gap-2 text-sm text-amber-300">
          {item.words.map((word, i) => <span className="rounded bg-amber-950/40 px-2 py-1" key={i}>{word}</span>)}
          {item.extra && <span>{t("focus.extra")}</span>}
        </div>}
      </div> : <p className="my-3 text-sm text-zinc-300">{t(`focus.prompt_${group}`)}</p>}
      <div className="flex flex-wrap gap-2">
        {group !== "speaking" && <button type="button" className="el-btn el-btn-accent-soft" disabled={loading}
          onClick={() => { onPractice(item, "dictation"); }}><PenLine size={15} />{t("focus.write")}</button>}
        {group !== "dictation" && <button type="button" className="el-btn el-btn-accent-soft" disabled={loading}
          onClick={() => { onPractice(item, "speaking"); }}><Mic size={15} />{t("focus.speak")}</button>}
        <button type="button" className="el-btn" disabled={loading}
          onClick={() => { onPractice(item, "listen"); }}><Headphones size={15} />{t("focus.listen")}</button>
        <button type="button" className="el-btn ml-auto" aria-expanded={revealed === item.id}
          onClick={() => { setRevealed(revealed === item.id ? null : item.id); }}>
          {t(revealed === item.id ? "focus.hide" : "focus.reveal")}</button>
      </div>
    </div> : <p className="mt-4 text-sm text-zinc-400">{t(`focus.empty_${group}`)}</p>}
  </section>;
}
