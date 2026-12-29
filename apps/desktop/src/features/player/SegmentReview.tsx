import { timestamp } from "@echoloop/waveform";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type SegmentViewDto } from "../../bindings.js";

export type CutMenu = { ms: number; x: number; y: number };
type Issue = "short" | "long";

export function useSegmentReview(hash: string | undefined, rows: SegmentViewDto[] | undefined,
  minMs: number, noise: number, pause: number, onError: (err: unknown) => void) {
  const [issues, setIssues] = useState(new Map<string, Issue>());
  const [pauses, setPauses] = useState<number[]>([]);
  useEffect(() => {
    if (!rows) return;
    let cancelled = false;
    void commands.reviewSegments(minMs).then(items => {
      if (cancelled) return;
      const next = new Map<string, Issue>();
      for (const [id, kind] of items) {
        if (kind === "short" || kind === "long") next.set(id, kind);
      }
      setIssues(next);
    }).catch((err: unknown) => { if (!cancelled) onError(err); });
    return () => { cancelled = true; };
  }, [rows, minMs, onError]);
  useEffect(() => {
    setPauses([]);
    if (!hash) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void commands.pauseCenters(noise, pause).then(times => {
        if (!cancelled) setPauses(times);
      }).catch((err: unknown) => { if (!cancelled) onError(err); });
    }, 160);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [hash, noise, pause, onError]);
  return { issues, pauses };
}

interface Props {
  at: CutMenu;
  segments: SegmentViewDto[];
  onClose: () => void;
  onEdit: (index: number) => void;
  onSplit: (ms: number) => void;
  onMerge: (direction: "mergeNext" | "mergePrev", id: string) => void;
  onMark: (segment: SegmentViewDto) => void;
  onPlay: (ms: number, index: number | null) => void;
}

export function SegmentMenu({at, segments, onClose, onEdit, onSplit, onMerge, onMark, onPlay}: Props) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.showModal();
    el.style.left = String(Math.max(4, Math.min(at.x, window.innerWidth - el.offsetWidth - 6))) + "px";
    el.style.top = String(Math.max(4, Math.min(at.y, window.innerHeight - el.offsetHeight - 6))) + "px";
    return () => { el.close(); };
  }, [at]);
  const index = segments.findIndex(seg => (seg.startMs ?? 0) <= at.ms && (seg.endMs ?? 0) > at.ms);
  const seg = segments[index];
  const item = "block w-full rounded-md px-3 py-1.5 text-left hover:bg-[var(--el-accent-soft)] disabled:opacity-40";
  return (
    <dialog ref={ref} aria-label={t("review.menu")}
      className="fixed inset-auto m-0 min-w-48 rounded-xl border border-[var(--el-border-strong)] bg-[var(--el-surface-elevated)] p-1.5 text-sm text-[var(--el-text)] shadow-xl backdrop:bg-transparent"
      onContextMenu={e => { e.preventDefault(); }} onCancel={onClose}
      onKeyDown={e => { e.stopPropagation(); }}
      onClick={event => { if (event.target === event.currentTarget || event.target instanceof HTMLButtonElement) onClose(); }}>
      <p className="px-3 py-1 font-mono text-xs text-[var(--el-text-muted)]">{timestamp(at.ms)}</p>
      <button className={item} onClick={() => { onPlay(at.ms, seg ? index : null); }}>{t("review.play")}</button>
      {seg && <>
        <button className={item} onClick={() => { onEdit(index); }}>{t("subtitleEditor.title")}</button>
        <button className={item} onClick={() => { onMark(seg); }}>{t(seg.selected ? "review.unmark" : "review.mark")}</button>
        <hr className="my-1 border-[var(--el-border)]" />
        <button className={item} disabled={at.ms - (seg.startMs ?? 0) < 50 || (seg.endMs ?? 0) - at.ms < 50}
          onClick={() => { onSplit(at.ms); }}>{t("review.split")}</button>
        <button className={item} disabled={index === 0}
          onClick={() => { onMerge("mergePrev", seg.id); }}>{t("player.mergePrev")}</button>
        <button className={item} disabled={index === segments.length - 1}
          onClick={() => { onMerge("mergeNext", seg.id); }}>{t("player.mergeNext")}</button>
      </>}
    </dialog>
  );
}
