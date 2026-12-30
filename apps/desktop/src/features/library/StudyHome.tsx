import { ArrowRight, FolderOpen, Headphones } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { RecentLessonDto } from "../../bindings.js";
import { FocusPractice, type Practice } from "./FocusPractice.js";
import { elapsed, StudyPanel, useStudyData } from "./StudyCard.js";
import { useReviewQueue } from "./useReviewQueue.js";

interface Props {
  current: { title: string; quickHash: string } | null;
  loading: boolean;
  onOpen: (path: string) => void;
  onPick: () => void;
  onReturn: () => void;
  onPractice: Practice;
}

const name = (file: RecentLessonDto) => file.path.split(/[\\/]/).pop();
const position = (file: RecentLessonDto) => elapsed(file.positionMs) + " / " + elapsed(file.durationMs);

// LIB-031 / PLY-009. TODO(Q-018): prefer the live workspace and never auto-open files.
export function StudyHome({ current, loading, onOpen, onReturn, onPick, onPractice }: Props) {
  const { t } = useTranslation();
  const state = useStudyData();
  const { attempts, hardSentences, focusError } = useReviewQueue();
  const recent = state.data?.recent ?? [];
  const first = current ? undefined : recent[0];
  const others = recent.filter(file => file.quickHash !== (current ?? first)?.quickHash);
  return <>
    <div className="grid gap-4 md:grid-cols-2">
      <section className="flex min-w-0 flex-col gap-4 rounded-xl border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex flex-1 flex-col items-start justify-center gap-3 rounded-xl bg-[var(--el-accent-soft)] p-5">
          <h2 className="flex items-center gap-2 text-sm font-semibold text-[var(--el-accent)]">
            <Headphones size={17} /> {t(current || first ? "home.resume" : "home.start")}
          </h2>
          <strong className="max-w-full truncate text-xl" title={current?.title ?? first?.path}>
            {current?.title ?? (first ? name(first) : t("home.empty"))}
          </strong>
          <p className="text-xs text-zinc-400">
            {current ? t("home.live") : first ? t("home.saved", { time: position(first) }) : t("home.hint")}
          </p>
          <div className="flex flex-wrap gap-2">
            {(current || first) && <button type="button" className="el-btn el-btn-primary" disabled={loading}
              onClick={() => { if (first) onOpen(first.path); else onReturn(); }}>
              {t(current ? "home.back" : "home.resume")} <ArrowRight size={15} />
            </button>}
            <button type="button" disabled={loading} className={current || first ? "el-btn" : "el-btn el-btn-primary"}
              onClick={onPick}><FolderOpen size={15} /> {t("player.browseMedia")}</button>
          </div>
        </div>
        {others.length > 0 && <div>
          <h3 className="mb-1 text-xs text-zinc-400">{t("home.recent")}</h3>
          {others.map(file => <button key={file.quickHash} title={file.path} type="button" disabled={loading}
            className="flex w-full items-center gap-2 rounded-lg p-2 text-sm hover:bg-[var(--el-accent-soft)]"
            onClick={() => { onOpen(file.path); }}>
            <span className="truncate">{name(file)}</span>
            <span className="ml-auto whitespace-nowrap text-xs tabular-nums text-zinc-400">{position(file)}</span>
            <ArrowRight size={14} />
          </button>)}
        </div>}
      </section>
      <StudyPanel {...state} />
    </div>
    {focusError && <p role="alert" className="text-sm text-amber-300">{t("focus.error")}</p>}
    <FocusPractice attempts={attempts} saved={hardSentences} loading={loading} onPractice={onPractice} />
  </>;
}
