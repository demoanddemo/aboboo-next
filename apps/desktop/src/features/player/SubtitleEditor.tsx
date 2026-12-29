import { timestamp } from "@echoloop/waveform";
import { ChevronLeft, ChevronRight, Play, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type SegmentViewDto } from "../../bindings.js";

export type Column = "text" | "translation";
interface Props {
  segment: SegmentViewDto;
  index: number;
  count: number;
  column: Column;
  onUpdate: (segments: SegmentViewDto[]) => void;
  onNavigate: (index: number | null, column: Column) => void;
  onPlay: () => void;
}

export function SubtitleEditor({segment, index, count, column, onUpdate, onNavigate, onPlay}: Props) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState({text: segment.text, translation: segment.translation});
  const [saved, setSaved] = useState(draft);
  const [destination, setDestination] = useState<number | null>();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [composing, setComposing] = useState(false);
  const saving = useRef(false);
  const active = useRef(column);
  const dirty = saved.text !== draft.text || saved.translation !== draft.translation;

  useEffect(() => {
    const el = dialog.current;
    el?.showModal();
    el?.querySelector<HTMLTextAreaElement>(`textarea[name="${column}"]`)?.focus();
    return () => { el?.close(); };
  }, [column]);

  // TODO(Q-011) Serialize saves. A draft typed during IPC is saved on the next idle interval.
  const save = useCallback(async () => {
    if (saving.current || composing) return;
    if (dirty) {
      saving.current = true;
      setBusy(true);
      setFailed(false);
      try {
        const rows = await commands.editSubtitle(segment.id, saved.text, saved.translation, draft.text, draft.translation);
        setSaved(draft);
        onUpdate(rows);
      } catch {
        setDestination(undefined);
        setFailed(true);
        return;
      } finally {
        saving.current = false;
        setBusy(false);
      }
    }
    if (destination !== undefined) onNavigate(destination, active.current);
  }, [composing, dirty, segment.id, saved, draft, onUpdate, onNavigate, destination]);

  useEffect(() => {
    if (busy || composing) return;
    if (destination !== undefined) {
      void save();
      return;
    }
    if (!dirty || failed) return;
    const timer = window.setTimeout(() => { void save(); }, 800);
    return () => { window.clearTimeout(timer); };
  }, [dirty, busy, failed, composing, save, destination]);

  return (
    <dialog ref={dialog} aria-labelledby="subtitle-title"
      className="m-auto w-[min(92vw,620px)] rounded-2xl border border-[var(--el-border-strong)] bg-[var(--el-surface)] p-5 text-[var(--el-text)] shadow-2xl backdrop:bg-black/50"
      onCancel={e => { e.preventDefault(); if (!busy && !composing) onNavigate(null, active.current); }}
      onKeyDown={e => {
        e.stopPropagation();
        if (e.nativeEvent.isComposing || composing) return;
        if (e.key === "Enter" && !e.shiftKey && e.target instanceof HTMLTextAreaElement) {
          e.preventDefault();
          if (e.metaKey || e.ctrlKey) onPlay();
          else setDestination(index + 1 < count ? index + 1 : null);
        }
      }}>
      <header className="mb-4 flex items-center gap-3">
        <h2 id="subtitle-title" className="font-semibold">{t("subtitleEditor.title")} · {index + 1} / {count}</h2>
        <span className="font-mono text-xs text-[var(--el-text-muted)]">
          {timestamp(segment.startMs ?? 0)} – {timestamp(segment.endMs ?? 0)}
        </span>
        <button type="button" disabled={busy} className="el-btn el-btn-sm ml-auto" title={t("subtitleEditor.done")}
          onClick={() => { setDestination(null); }}><X size={15} /></button>
      </header>
      {(["text", "translation"] as const).map(field => (
        <label key={field} className="mb-3 block text-xs text-[var(--el-text-muted)]">
          {t("subtitleEditor." + field)}
          <textarea readOnly={destination !== undefined} name={field} rows={3} value={draft[field]}
            onCompositionStart={() => { setComposing(true); }}
            onCompositionEnd={() => { setComposing(false); }}
            onFocus={() => { active.current = field; }}
            onChange={e => { setFailed(false); setDraft({...draft, [field]: e.target.value}); }}
            className="mt-1 block w-full resize-y rounded-lg border border-[var(--el-border-strong)] bg-[var(--el-bg)] p-3 text-sm leading-relaxed text-[var(--el-text)] focus:border-sky-500 focus:outline-none" />
        </label>
      ))}
      <p className="text-xs text-[var(--el-text-muted)]">{t("subtitleEditor.hint")}</p>
      <footer className="mt-4 flex flex-wrap items-center gap-2">
        <button type="button" className="el-btn el-btn-sm" disabled={busy || index === 0} title={t("player.prevSegment")}
          onClick={() => { setDestination(index - 1); }}><ChevronLeft size={15} /></button>
        <button type="button" className="el-btn el-btn-sm" onClick={onPlay}>
          <Play size={13} />{t("subtitleEditor.play")}
        </button>
        <button type="button" className="el-btn el-btn-sm" disabled={busy || index + 1 >= count} title={t("player.nextSegment")}
          onClick={() => { setDestination(index + 1); }}><ChevronRight size={15} /></button>
        <span role="status" className={`ml-auto text-xs ${failed ? "text-red-500" : "text-[var(--el-text-muted)]"}`}>
          {t("subtitleEditor." + (failed ? "failed" : busy ? "saving" : dirty ? "pending" : "saved"))}
        </span>
        <button type="button" disabled={busy} className="el-btn el-btn-primary" onClick={() => { setDestination(null); }}>
          {t(failed ? "subtitleEditor.retry" : "subtitleEditor.done")}
        </button>
      </footer>
    </dialog>
  );
}
