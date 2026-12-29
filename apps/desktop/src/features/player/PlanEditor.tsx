import { useEffect, useRef, useState } from "react";
import { ArrowDown, ArrowUp, Copy, Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { RepeatPlanDto, SubtitleView } from "../../bindings.js";
import { createDraft, passDraft, reorder, toPlan, type PassDraft } from "./planDraft.js";

interface Props {
  plan: RepeatPlanDto;
  onSave: (plan: RepeatPlanDto) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
  onClose: () => void;
}

const field = "h-9 w-full min-w-0 rounded-md border border-[var(--el-border-strong)] bg-[var(--el-surface)] px-2 text-sm text-[var(--el-text)]";
const small = "el-btn el-btn-sm";
const views: SubtitleView[] = ["default", "showAll", "hideText", "translationOnly"];

export function PlanEditor({ plan, onSave, onDelete, onClose }: Props) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState(() => createDraft(plan, plan.builtin
    ? t("planEditor.copyName", { name: t("player." + plan.id) }) : undefined));
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [confirm, setConfirm] = useState(false);
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => { element?.close(); };
  }, []);

  const replace = (i: number, patch: Partial<PassDraft>) => {
    setDraft({ ...draft, passes: draft.passes.map((p, j) => i === j ? { ...p, ...patch } : p) });
  };
  const commit = async (deleting: boolean) => {
    if (busy) return;
    setBusy(true);
    setFailed(false);
    try {
      if (deleting) await onDelete(draft.id);
      else await onSave(toPlan(draft));
      onClose();
    } catch {
      setFailed(true);
      setBusy(false);
    }
  };

  return (
    <dialog ref={dialog} aria-labelledby="plan-heading" onKeyDown={(e) => { e.stopPropagation(); }}
      onCancel={(e) => { e.preventDefault(); if (!busy) onClose(); }}
      className="m-auto w-[min(92vw,920px)] rounded-2xl border border-[var(--el-border)] bg-[var(--el-surface-elevated)] p-0 text-[var(--el-text)] shadow-2xl backdrop:bg-black/60">
      <form className="flex max-h-[85vh] flex-col" onSubmit={(e) => {
        e.preventDefault();
        if (!confirm) void commit(false);
      }}>
        <header className="border-b border-[var(--el-border)] px-5 py-4">
          <div className="flex items-center justify-between gap-4">
            <h2 id="plan-heading" className="text-lg font-semibold">{t("planEditor.heading")}</h2>
            {draft.id && !confirm && <button type="button" className={small} disabled={busy} onClick={() => {
              setDraft({ ...draft, id: "", name: t("planEditor.copyName", { name: draft.name }) });
            }}><Copy size={14} />{t("planEditor.copy")}</button>}
          </div>
          {plan.builtin && <p className="mt-1 text-xs text-[var(--el-accent)]">{t("planEditor.builtin")}</p>}
        </header>
        {confirm ? <p role="alert" className="p-5 text-sm">{t("planEditor.confirm", { name: plan.name })}</p> : (
          <fieldset disabled={busy} className="min-h-0 overflow-y-auto px-5 py-4">
            <label className="flex items-center gap-3 text-sm">
              <span className="shrink-0">{t("planEditor.name")}</span>
              <input required type="text" className={field} value={draft.name}
                onChange={(e) => { setDraft({ ...draft, name: e.target.value }); }} />
            </label>
            <p className="my-3 text-xs text-[var(--el-text-muted)]">{t("planEditor.placeholder")}</p>
            <ol className="space-y-2">
              {draft.passes.map((pass, i) => (
                <li key={i} className="rounded-xl border border-[var(--el-border)] bg-[var(--el-surface-muted)] p-3">
                  <div className="mb-2 flex items-center gap-2">
                    <span className="mr-auto font-semibold text-[var(--el-accent)]">{t("planEditor.pass", { n: i + 1 })}</span>
                    <button type="button" className={small} disabled={i === 0} aria-label={t("planEditor.up")}
                      onClick={() => { setDraft({ ...draft, passes: reorder(draft.passes, i, i - 1) }); }}><ArrowUp size={14} /></button>
                    <button type="button" className={small} disabled={i + 1 === draft.passes.length} aria-label={t("planEditor.down")}
                      onClick={() => { setDraft({ ...draft, passes: reorder(draft.passes, i, i + 1) }); }}><ArrowDown size={14} /></button>
                    <button type="button" className={small} disabled={draft.passes.length === 1} aria-label={t("planEditor.remove")}
                      onClick={() => { setDraft({ ...draft, passes: draft.passes.filter((_, j) => j !== i) }); }}><Trash2 size={14} /></button>
                  </div>
                  <div className="grid grid-cols-2 gap-3 text-xs md:grid-cols-[1fr_1fr_2fr_1.3fr]">
                    {(["rate", "volume"] as const).map((key) => (
                      <label className="grid gap-1" key={key}>{t("planEditor." + key)}
                        <input type="number" className={field} placeholder={t("planEditor.inherit")}
                          min={key === "rate" ? 30 : 0} max={key === "rate" ? 300 : 200} step={key === "rate" ? 5 : 1}
                          value={pass[key]} onChange={(e) => { replace(i, { [key]: e.target.value }); }} />
                      </label>
                    ))}
                    <div className="flex items-end gap-2">
                      <label className="grid flex-1 gap-1">{t("planEditor.pause")}
                        <select className={field} value={pass.kind} onChange={(e) => {
                          const kind = e.target.value as PassDraft["kind"];
                          replace(i, { kind, delay: kind === "ratio" ? "1" : "" });
                        }}>
                          <option value="default">{t("planEditor.none")}</option>
                          <option value="fixed">{t("planEditor.fixed")}</option>
                          <option value="ratio">{t("planEditor.ratio")}</option>
                          <option value="custom">{t("planEditor.custom")}</option>
                        </select>
                      </label>
                      {(pass.kind === "fixed" || pass.kind === "ratio") && (
                        <label className="grid w-24 gap-1">{t(pass.kind === "fixed" ? "planEditor.ms" : "planEditor.factor")}
                          <input required type="number" className={field} min={pass.kind === "ratio" ? 0.1 : 0}
                            max={pass.kind === "ratio" ? 5 : 4294967295} step={pass.kind === "ratio" ? "any" : 1}
                            value={pass.delay} onChange={(e) => { replace(i, { delay: e.target.value }); }} />
                        </label>
                      )}
                    </div>
                    <label className="grid gap-1">{t("planEditor.text")}
                      <select className={field} value={pass.textView}
                        onChange={(e) => { replace(i, { textView: e.target.value as SubtitleView }); }}>
                        {views.map((key) => <option value={key} key={key}>{t("planEditor." + key)}</option>)}
                      </select>
                    </label>
                  </div>
                </li>
              ))}
            </ol>
            <button type="button" className="el-btn mt-3" onClick={() => {
              setDraft({ ...draft, passes: [...draft.passes, passDraft()] });
            }}><Plus size={15} />{t("planEditor.add")}</button>
          </fieldset>
        )}
        {failed && <p role="alert" className="px-5 py-2 text-rose-400">{t("planEditor.failed")}</p>}
        <footer className="flex items-center justify-end gap-2 border-t border-[var(--el-border)] px-5 py-3">
          {draft.id && !confirm && <button type="button" disabled={busy} className="el-btn mr-auto text-rose-400"
            onClick={() => { setConfirm(true); }}>{t("planEditor.delete")}</button>}
          <button type="button" className="el-btn" disabled={busy} onClick={() => {
            if (confirm) setConfirm(false); else onClose();
          }}>{t("planEditor.cancel")}</button>
          {confirm ? <button type="button" className="el-btn text-rose-400" disabled={busy}
            onClick={() => { void commit(true); }}>{t("planEditor.delete")}</button>
          : <button type="submit" className="el-btn el-btn-primary" disabled={busy || !draft.name.trim()}>{t("planEditor.save")}</button>}
        </footer>
      </form>
    </dialog>
  );
}
