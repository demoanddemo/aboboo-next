import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type ExportSummaryDto,
  type SegmentViewDto,
  type WorkspaceViewDto,
} from "../../bindings.js";

interface ToolsPanelProps {
  activeSegment: SegmentViewDto | null;
  hasWorkspace: boolean;
  onCoursewareOpened: (ws: WorkspaceViewDto) => void;
}

export function ToolsPanel({ activeSegment, hasWorkspace, onCoursewareOpened }: ToolsPanelProps) {
  const { t } = useTranslation();

  // Sentence building (T-706)
  const [seed, setSeed] = useState(1);
  const [pool, setPool] = useState<string[]>([]);
  const [arranged, setArranged] = useState<string[]>([]);
  const [orderOk, setOrderOk] = useState<boolean | null>(null);

  // Repeat export (T-704)
  const [repeatCount, setRepeatCount] = useState(2);
  const [pauseMs, setPauseMs] = useState(600);
  const [withLrc, setWithLrc] = useState(true);
  const [exporting, setExporting] = useState(false);
  const [exportResult, setExportResult] = useState<ExportSummaryDto | null>(null);

  // Audio merger (T-705)
  const [mergeFiles, setMergeFiles] = useState<string[]>([]);
  const [gapMs, setGapMs] = useState(500);
  const [merging, setMerging] = useState(false);
  const [mergeResult, setMergeResult] = useState<ExportSummaryDto | null>(null);
  const [cwTitle, setCwTitle] = useState("");
  const [cwStatus, setCwStatus] = useState<string | null>(null);
  const [autoBuildingCw, setAutoBuildingCw] = useState(false);
  const [errMsg, setErrMsg] = useState<string | null>(null);

  useEffect(() => {
    setArranged([]);
    setOrderOk(null);
    if (activeSegment === null || activeSegment.text.trim().length === 0) {
      setPool([]);
      return;
    }
    let cancelled = false;
    void commands.scrambleSentence(activeSegment.text, "en", seed).then((tokens) => {
      if (!cancelled) setPool(tokens);
    });
    return () => {
      cancelled = true;
    };
  }, [activeSegment, seed]);

  const handlePickToken = (idx: number): void => {
    const tok = pool[idx];
    if (tok === undefined) return;
    const nextPool = pool.filter((_, i) => i !== idx);
    const nextArranged = [...arranged, tok];
    setPool(nextPool);
    setArranged(nextArranged);
    setOrderOk(null);
  };

  const handleUnpickToken = (idx: number): void => {
    const tok = arranged[idx];
    if (tok === undefined) return;
    setArranged(arranged.filter((_, i) => i !== idx));
    setPool([...pool, tok]);
    setOrderOk(null);
  };

  const handleCheckOrder = (): void => {
    if (activeSegment === null) return;
    void commands.checkSentenceOrder(activeSegment.text, arranged, "en").then(setOrderOk);
  };

  const handleExportRepeat = (): void => {
    setErrMsg(null);
    void commands.pickSaveWav().then((outWav) => {
      if (outWav === null) return;
      setExporting(true);
      void commands
        .exportRepeatAudio(outWav, withLrc, repeatCount, pauseMs)
        .then(setExportResult)
        .catch((err: unknown) => {
          setErrMsg(err instanceof Error ? err.message : String(err));
        })
        .finally(() => {
          setExporting(false);
        });
    });
  };

  const handlePickMergeFiles = (): void => {
    void commands.pickAudioFiles().then((files) => {
      if (files.length > 0) setMergeFiles(files);
    });
  };

  const handleMergeAudio = (): void => {
    if (mergeFiles.length < 2) return;
    setErrMsg(null);
    void commands.pickSaveWav().then((outWav) => {
      if (outWav === null) return;
      setMerging(true);
      void commands
        .mergeAudioFiles(mergeFiles, outWav, gapMs)
        .then(setMergeResult)
        .catch((err: unknown) => {
          setErrMsg(err instanceof Error ? err.message : String(err));
        })
        .finally(() => {
          setMerging(false);
        });
    });
  };

  const handleExportCourseware = (): void => {
    setErrMsg(null);
    void commands.pickSaveEcw().then((outEcw) => {
      if (outEcw === null) return;
      void commands
        .exportCourseware(outEcw, cwTitle)
        .then((count) => {
          setCwStatus(t("tools.cwExportDone", { count }));
        })
        .catch((err: unknown) => {
          setErrMsg(err instanceof Error ? err.message : String(err));
        });
    });
  };

  const handleAutoBuildCourseware = (): void => {
    setErrMsg(null);
    setAutoBuildingCw(true);
    setCwStatus("正在调用 AI 转写并生成词级时间轴...");
    void (async () => {
      try {
        const segs = await commands.transcribeMedia(null);
        setCwStatus(`AI 转写完成（${String(segs.length)} 句），请选择 .ecw 保存路径...`);
        const outEcw = await commands.pickSaveEcw();
        if (outEcw === null) {
          setCwStatus(`AI 转写已完成（${String(segs.length)} 句），已取消导出。`);
          return;
        }
        const count = await commands.exportCourseware(outEcw, cwTitle || "AI 自动生成课件");
        setCwStatus(`一键课件生成完成：已写入 ${String(count)} 句至 ${outEcw}`);
      } catch (err: unknown) {
        setErrMsg(err instanceof Error ? err.message : String(err));
        setCwStatus(null);
      } finally {
        setAutoBuildingCw(false);
      }
    })();
  };

  const handleOpenCourseware = (): void => {
    setErrMsg(null);
    void commands.pickOpenEcw().then((ecwPath) => {
      if (ecwPath === null) return;
      void commands
        .openCourseware(ecwPath)
        .then((ws) => {
          onCoursewareOpened(ws);
        })
        .catch((err: unknown) => {
          setErrMsg(err instanceof Error ? err.message : String(err));
        });
    });
  };

  return (
    <div className="flex flex-col gap-4">
      {errMsg !== null && (
        <div className="rounded-md border border-rose-800 bg-rose-950/40 px-4 py-2 text-sm text-rose-300">
          {errMsg}
        </div>
      )}

      {/* Sentence Building (T-706) */}
      <section data-study="sentence" className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-zinc-200">{t("tools.sentenceTitle")}</h2>
          <button
            type="button"
            disabled={activeSegment === null || activeSegment.text.trim().length === 0}
            onClick={() => {
              setSeed((s) => s + 1);
            }}
            className="rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800 disabled:opacity-40"
          >
            {t("tools.reshuffle")}
          </button>
        </div>

        {activeSegment === null || activeSegment.text.trim().length === 0 ? (
          <p className="text-xs text-zinc-500">{t("tools.sentenceEmpty")}</p>
        ) : (
          <>
            <div className="flex min-h-11 flex-wrap gap-1.5 rounded border border-zinc-800 bg-zinc-950/80 p-2.5">
              {arranged.length === 0 && (
                <span className="text-xs text-zinc-500">{t("tools.sentenceHint")}</span>
              )}
              {arranged.map((tok, idx) => (
                <button
                  key={`arr-${tok}-${String(idx)}`}
                  type="button"
                  onClick={() => {
                    handleUnpickToken(idx);
                  }}
                  className="rounded bg-sky-600/80 px-2.5 py-1 text-xs font-medium text-white hover:bg-sky-500"
                >
                  {tok}
                </button>
              ))}
            </div>

            <div className="flex flex-wrap gap-1.5">
              {pool.map((tok, idx) => (
                <button
                  key={`pool-${tok}-${String(idx)}`}
                  type="button"
                  onClick={() => {
                    handlePickToken(idx);
                  }}
                  className="rounded border border-zinc-700 bg-zinc-900 px-2.5 py-1 text-xs text-zinc-200 hover:border-sky-500 hover:text-sky-300"
                >
                  {tok}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={handleCheckOrder}
                className="rounded bg-sky-600 px-3 py-1 text-xs font-medium text-white hover:bg-sky-500"
              >
                {t("tools.checkOrder")}
              </button>
              {orderOk !== null && (
                <span
                  className={`text-xs font-semibold ${
                    orderOk ? "text-emerald-400" : "text-rose-400"
                  }`}
                >
                  {orderOk ? t("tools.orderCorrect") : t("tools.orderWrong")}
                </span>
              )}
            </div>
          </>
        )}
      </section>

      <div className="grid gap-4 md:grid-cols-2">
        {/* Repeat Audio Export (T-704) */}
        <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
          <h2 className="text-sm font-semibold text-zinc-200">{t("tools.exportTitle")}</h2>
          <div className="grid grid-cols-2 gap-3 text-xs text-zinc-300">
            <label className="flex flex-col gap-1">
              <span>{t("tools.repeatCount")}</span>
              <input
                type="number"
                min={1}
                max={10}
                value={repeatCount}
                onChange={(e) => {
                  setRepeatCount(Math.max(1, Math.min(10, Number(e.target.value) || 1)));
                }}
                className="rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-zinc-100"
              />
            </label>
            <label className="flex flex-col gap-1">
              <span>{t("tools.pauseMs")}</span>
              <input
                type="number"
                min={0}
                max={10000}
                step={100}
                value={pauseMs}
                onChange={(e) => {
                  setPauseMs(Math.max(0, Number(e.target.value) || 0));
                }}
                className="rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-zinc-100"
              />
            </label>
          </div>
          <label className="flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
            <input
              type="checkbox"
              checked={withLrc}
              onChange={(e) => {
                setWithLrc(e.target.checked);
              }}
            />
            {t("tools.withLrc")}
          </label>
          <button
            type="button"
            disabled={!hasWorkspace || exporting}
            onClick={handleExportRepeat}
            className="self-start rounded bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-40"
          >
            {exporting ? t("tools.exporting") : t("tools.exportBtn")}
          </button>
          {exportResult !== null && (
            <p className="text-xs text-emerald-400">
              {t("tools.exportDone", {
                count: exportResult.segmentCount,
                sec: Math.round((exportResult.totalDurationMs ?? 0) / 1000),
              })}
            </p>
          )}
        </section>

        {/* Audio Merger (T-705) */}
        <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
          <h2 className="text-sm font-semibold text-zinc-200">{t("tools.mergeTitle")}</h2>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handlePickMergeFiles}
              className="rounded border border-zinc-700 px-3 py-1 text-xs text-zinc-200 hover:bg-zinc-800"
            >
              {t("tools.pickMergeFiles")}
            </button>
            <span className="text-xs text-zinc-400">
              {t("tools.selectedFiles", { count: mergeFiles.length })}
            </span>
          </div>
          <label className="flex flex-col gap-1 text-xs text-zinc-300">
            <span>{t("tools.gapMs")}</span>
            <input
              type="number"
              min={0}
              max={10000}
              step={100}
              value={gapMs}
              onChange={(e) => {
                setGapMs(Math.max(0, Number(e.target.value) || 0));
              }}
              className="w-36 rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-zinc-100"
            />
          </label>
          <button
            type="button"
            disabled={mergeFiles.length < 2 || merging}
            onClick={handleMergeAudio}
            className="self-start rounded bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 disabled:opacity-40"
          >
            {merging ? t("tools.merging") : t("tools.mergeBtn")}
          </button>
          {mergeResult !== null && (
            <p className="text-xs text-emerald-400">
              {t("tools.mergeDone", {
                count: mergeResult.segmentCount,
                sec: Math.round((mergeResult.totalDurationMs ?? 0) / 1000),
              })}
            </p>
          )}
        </section>
      </div>

      {/* Courseware .ecw Package (T-702) */}
      <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <h2 className="text-sm font-semibold text-zinc-200">{t("tools.cwTitle")}</h2>
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={cwTitle}
            onChange={(e) => {
              setCwTitle(e.target.value);
            }}
            placeholder={t("tools.cwTitlePlaceholder")}
            className="flex-1 rounded border border-zinc-700 bg-zinc-950 px-3 py-1.5 text-xs text-zinc-100 placeholder:text-zinc-500"
          />
          <button
            type="button"
            disabled={!hasWorkspace || autoBuildingCw}
            onClick={handleAutoBuildCourseware}
            className="rounded bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 disabled:opacity-40"
          >
            {autoBuildingCw ? "AI 生成中..." : "AI 转写并一键生成 .ecw"}
          </button>
          <button
            type="button"
            disabled={!hasWorkspace}
            onClick={handleExportCourseware}
            className="rounded bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-40"
          >
            {t("tools.cwExportBtn")}
          </button>
          <button
            type="button"
            onClick={handleOpenCourseware}
            className="rounded border border-sky-700 px-3 py-1.5 text-xs text-sky-300 hover:bg-sky-950/40"
          >
            {t("tools.cwOpenBtn")}
          </button>
        </div>
        {cwStatus !== null && <p className="text-xs text-emerald-400">{cwStatus}</p>}
      </section>
    </div>
  );
}
