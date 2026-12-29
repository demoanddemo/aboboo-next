import { timestamp } from "@echoloop/waveform";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type SegmentViewDto } from "../../bindings.js";

interface Props {
  segments: SegmentViewDto[];
  replace: boolean;
  onUpdate: (rows: SegmentViewDto[]) => void;
  onClose: () => void;
  locate: (index: number) => void;
}

const input = "h-9 min-w-0 flex-1 rounded-lg border border-[var(--el-border-strong)] bg-[var(--el-bg)] px-3";
const pageSize = 40;

export function SubtitleSearch({segments, replace, onUpdate, onClose, locate}: Props) {
  const {t} = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [replacement, setReplacement] = useState("");
  const [column, setColumn] = useState("text");
  const [pattern, setPattern] = useState(false);
  const [replacing, setReplacing] = useState(replace);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [offset, setOffset] = useState(0);
  const [preview, setPreview] = useState<{index: number; before: SegmentViewDto; after: SegmentViewDto}[] | null>(null);
  const changes = preview?.filter(({before,after}) =>
    before.text !== after.text || before.translation !== after.translation).length ?? 0;

  useEffect(() => {
    const el = dialog.current;
    el?.showModal();
    el?.querySelector("input")?.focus();
    return () => { el?.close(); };
  }, []);

  const reset = () => {
    setPreview(null);
    setOffset(0);
    setFailed(false);
  };

  const submit = async (apply: boolean) => {
    if (busy || !query || (apply && (!preview || !replacing || !changes))) return;
    setBusy(true);
    setFailed(false);
    try {
      const expected = apply && preview
        ? preview.map(({before}): [string,string,string] => [before.id, before.text, before.translation])
        : null;
      const result = await commands.searchSubtitles(query, replacing ? replacement : "", column, pattern, expected);
      if (apply) {
        onUpdate(result);
        onClose();
      } else {
        const matches = new Map(result.map(row => [row.id, row]));
        setOffset(0);
        setPreview(segments.flatMap((before, index) => {
          const after = matches.get(before.id);
          return after ? [{before, after, index}] : [];
        }));
      }
    } catch {
      setPreview(null);
      setFailed(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <dialog ref={dialog} aria-label={t("search.title")} onCancel={e => {e.preventDefault(); if (!busy) onClose();}}
      onKeyDown={e => { e.stopPropagation(); }}
      className="m-auto w-[min(92vw,680px)] rounded-2xl border border-[var(--el-border-strong)] bg-[var(--el-surface)] p-5 text-sm text-[var(--el-text)] shadow-2xl backdrop:bg-black/50">
      <form onSubmit={e => { e.preventDefault(); void submit(false); }}>
        <fieldset disabled={busy} className="flex flex-col gap-3" onChange={reset}>
          <div className="flex items-center gap-3">
            <h2 className="mr-auto text-base font-semibold">{t("search.title")}</h2>
            <label><input type="checkbox" checked={pattern} onChange={e => { setPattern(e.target.checked); }} /> {t("search.pattern")}</label>
            <label><input type="checkbox" checked={replacing} onChange={e => { setReplacing(e.target.checked); }} /> {t("search.replace")}</label>
          </div>
          <div className="flex gap-2">
            <input className={input} aria-label={t("search.query")} placeholder={t("search.query")}
              value={query} onChange={e => {setQuery(e.target.value);}} />
            <select aria-label={t("search.column")} value={column} onChange={e => {setColumn(e.target.value);}}>
              <option value="text">{t("subtitleEditor.text")}</option>
              <option value="translation">{t("subtitleEditor.translation")}</option>
              <option value="both">{t("search.both")}</option>
            </select>
            <button type="submit" disabled={!query} className="el-btn el-btn-primary">{t(replacing ? "search.preview" : "search.find")}</button>
          </div>
          {replacing && <div className="flex gap-2">
            <input className={input} value={replacement} aria-label={t("search.to")} placeholder={t("search.to")}
              onChange={e => {setReplacement(e.target.value);}} />
          </div>}
          {failed && <p role="alert" className="text-red-500">{t("search.failed")}</p>}
          {preview && <>
            <div className="flex items-center gap-2 text-xs">
              <span role="status" className="mr-auto">{t("search.matches",{count:preview.length})}</span>
              {preview.length > pageSize && <>
                <button type="button" className="el-btn el-btn-sm" disabled={!offset}
                  onClick={() => { setOffset(offset - pageSize); }}>←</button>
                {offset + 1}–{Math.min(offset + pageSize,preview.length)}
                <button type="button" className="el-btn el-btn-sm" disabled={offset + pageSize >= preview.length}
                  onClick={() => { setOffset(offset + pageSize); }}>→</button>
              </>}
            </div>
            <div key={offset} className="max-h-[40vh] overflow-auto">
              {preview.slice(offset,offset + pageSize).map(({before, after, index}) => (
                <button key={before.id} type="button" className="flex w-full gap-3 rounded-lg px-2 py-2 text-left hover:bg-[var(--el-accent-soft)]"
                  title={t("search.locate")} onClick={() => { onClose(); locate(index); }}>
                  <span className="font-mono text-xs text-[var(--el-text-muted)]">{timestamp(before.startMs ?? 0)}</span>
                  <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
                    {(["text","translation"] as const).map(key => (column === key || column === "both") && (
                      <span className="block" key={key}>
                        {before[key]}
                        {replacing && before[key] !== after[key] && <span className="block text-[var(--el-accent)]">
                          → {after[key] || t("search.empty")}
                        </span>}
                      </span>
                    ))}
                  </span>
                </button>
              ))}
            </div>
          </>}
          <footer className="flex flex-wrap justify-end gap-2">
            <button type="button" className="el-btn" onClick={onClose}>{t("search.close")}</button>
            {replacing && <button type="button" className="el-btn el-btn-primary" disabled={!changes}
              onClick={() => { void submit(true); }}>{t("search.apply",{count: changes})}</button>}
          </footer>
        </fieldset>
      </form>
    </dialog>
  );
}
