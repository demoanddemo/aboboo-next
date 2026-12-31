import { useReviewQueue } from "./useReviewQueue.js";
import { FocusPractice, type Practice } from "./FocusPractice.js";
import { StudyCard } from "./StudyCard.js";
import { Download, FolderSync, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type PlaylistItemViewDto,
  type VocabViewDto,
} from "../../bindings.js";

interface LibraryPanelProps {
  loading: boolean;
  onPractice: Practice;
  onOpenFromPlaylist: (path: string) => void;
}

export function LibraryPanel({ onOpenFromPlaylist, onPractice, loading }: LibraryPanelProps) {
  const { t } = useTranslation();
  const [playlist, setPlaylist] = useState<PlaylistItemViewDto[]>([]);
  const [vocab, setVocab] = useState<VocabViewDto[]>([]);
  const { attempts, hardSentences, focusError } = useReviewQueue();
  const [source, setSource] = useState("");
  const [file, setFile] = useState("");
  const [day, setDay] = useState("");
  const sourceName = (key: string) => t(`library.source_${key}`);
  const visible = hardSentences.filter(h => (!source || h.source === source)
    && (!file || h.path === file) && (!day || h.day === day));
  const [word, setWord] = useState("");
  const [context, setContext] = useState("");
  const [drillIdx, setDrillIdx] = useState(0);
  const [drillInput, setDrillInput] = useState("");
  const [drillResult, setDrillResult] = useState<boolean | null>(null);
  const [vocabSpeakResult, setVocabSpeakResult] = useState<Record<string, "pass" | "retry" | "listening">>({});
  const [exportNote, setExportNote] = useState<string | null>(null);

  const testVocabPronunciation = (targetWord: string): void => {
    if (typeof window === "undefined") return;
    const w = window as unknown as Record<string, unknown>;
    const Ctor = (w["SpeechRecognition"] ?? w["webkitSpeechRecognition"]) as
      | (new () => {
          lang: string;
          interimResults: boolean;
          start: () => void;
          onresult: ((ev: { results: { [i: number]: { [j: number]: { transcript: string } } } }) => void) | null;
          onerror: (() => void) | null;
        })
      | undefined;
    if (typeof Ctor !== "function") {
      setExportNote("当前浏览器内核不支持直接语音识别检测，请先点击「发音」跟读或在口语页评测。");
      return;
    }
    const rec = new Ctor();
    rec.lang = "en-US";
    rec.interimResults = false;
    setVocabSpeakResult((prev) => ({ ...prev, [targetWord]: "listening" }));
    rec.onresult = (ev) => {
      const spoken = (ev.results[0]?.[0]?.transcript ?? "").toLowerCase().trim();
      const expected = targetWord.toLowerCase().trim();
      const ok = spoken.includes(expected) || expected.includes(spoken);
      setVocabSpeakResult((prev) => ({ ...prev, [targetWord]: ok ? "pass" : "retry" }));
      setExportNote(
        ok
          ? `✓ 生词「${targetWord}」跟读识别通过（识别为：${spoken}）`
          : `× 生词「${targetWord}」识别为「${spoken || "空"}」，建议再听原音跟读一遍`,
      );
    };
    rec.onerror = () => {
      setVocabSpeakResult((prev) => ({ ...prev, [targetWord]: "retry" }));
    };
    rec.start();
  };
  const [syncDir, setSyncDir] = useState<string>(() => {
    try {
      return window.localStorage.getItem("echoloop.syncDir") ?? "";
    } catch {
      return "";
    }
  });
  const [syncingDir, setSyncingDir] = useState(false);

  const runSyncDir = (dir: string): void => {
    const trimmed = dir.trim();
    if (trimmed.length === 0) return;
    setSyncingDir(true);
    const prevCount = playlist.length;
    void commands
      .syncPlaylistDirectory(trimmed)
      .then((list) => {
        setPlaylist(list);
        setSyncDir(trimmed);
        try {
          window.localStorage.setItem("echoloop.syncDir", trimmed);
        } catch {
          // ignore storage errors
        }
        const added = Math.max(0, list.length - prevCount);
        setExportNote(`目录同步完成：新增 ${String(added)} 个媒体文件，共 ${String(list.length)} 项`);
      })
      .catch((err: unknown) => {
        setExportNote(`目录同步失败：${err instanceof Error ? err.message : String(err)}`);
      })
      .finally(() => {
        setSyncingDir(false);
      });
  };

  const downloadAnkiTsv = (filename: string, rows: [string, string, string][]): void => {
    if (rows.length === 0) {
      setExportNote("当前列表为空，无需导出");
      return;
    }
    const clean = (s: string): string => s.replaceAll(/[\t\r\n]+/g, " ").trim();
    const lines = [
      "#separator:tab",
      "#html:false",
      "#columns:Front\tBack\tTags",
      ...rows.map(([front, back, tag]) => `${clean(front)}\t${clean(back)}\t${clean(tag)}`),
    ];
    const blob = new Blob(["\uFEFF", lines.join("\n")], { type: "text/tab-separated-values;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    setExportNote(`已导出 ${String(rows.length)} 张 Anki 卡片 (${filename})`);
  };
  const [reviewStages, setReviewStages] = useState<Record<string, number>>(() => {
    try {
      const raw = window.localStorage.getItem("echoloop.hardReview");
      return raw !== null ? (JSON.parse(raw) as Record<string, number>) : {};
    } catch {
      return {};
    }
  });

  const REVIEW_INTERVALS = [1, 3, 7, 15] as const;

  const updateReviewStage = (id: string, passed: boolean): void => {
    setReviewStages((prev) => {
      const cur = prev[id] ?? 0;
      const nextIdx = passed ? Math.min(REVIEW_INTERVALS.length - 1, cur + 1) : 0;
      const next = { ...prev, [id]: nextIdx };
      try {
        window.localStorage.setItem("echoloop.hardReview", JSON.stringify(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  };


  const speakWord = (text: string, rate = 0.95): void => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
    window.speechSynthesis.cancel();
    const utt = new SpeechSynthesisUtterance(text);
    utt.lang = "en-US";
    utt.rate = rate;
    window.speechSynthesis.speak(utt);
  };

  useEffect(() => {
    void commands.getPlaylistEntries().then(setPlaylist);
    void commands.getVocabEntries().then(setVocab);
  }, []);

  const handleAddVocab = (): void => {
    const trimmed = word.trim();
    if (trimmed.length === 0) return;
    void commands.addVocabEntry(trimmed, trimmed.toLowerCase(), 1, context).then((list) => {
      setVocab(list);
      setWord("");
      setContext("");
    });
  };

  const drillPool = vocab.length > 0 ? vocab.map((v) => v.word) : ["echo", "intonation", "fluency", "dictation", "podcast"];
  const activeDrillWord = drillPool[drillIdx % drillPool.length] ?? "echo";

  return (
    <div className="flex flex-col gap-4">
      {focusError && <p role="alert" className="text-sm text-amber-300">{t("focus.error")}</p>}
      <FocusPractice attempts={attempts} saved={hardSentences} loading={loading} onPractice={onPractice} />
      {exportNote !== null && (
        <div className="rounded-lg border border-emerald-700/60 bg-emerald-950/30 px-3 py-2 text-xs text-emerald-300">
          {exportNote}
        </div>
      )}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
      <section className="rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">
            {t("library.playlist")} ({playlist.length})
          </h2>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={syncingDir}
              onClick={() => {
                void commands.pickFolder().then((picked) => {
                  if (picked !== null) runSyncDir(picked);
                });
              }}
              className="el-btn el-btn-sm el-btn-accent-soft"
            >
              <FolderSync className="h-3.5 w-3.5" strokeWidth={1.85} />
              同步目录
            </button>
            {syncDir.length > 0 && (
              <button
                type="button"
                disabled={syncingDir}
                title={`重新扫描：${syncDir}`}
                onClick={() => {
                  runSyncDir(syncDir);
                }}
                className="el-btn el-btn-sm"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${syncingDir ? "animate-spin" : ""}`} strokeWidth={1.85} />
                刷新
              </button>
            )}
          </div>
        </div>
        {syncDir.length > 0 && (
          <p className="mb-2 truncate text-[11px] text-zinc-500" title={syncDir}>
            已绑定目录：{syncDir}
          </p>
        )}
        <ul className="flex max-h-56 flex-col gap-1 overflow-y-auto text-xs">
          {playlist.map((item) => (
            <li key={item.id}>
              <button
                type="button"
                onClick={() => {
                  onOpenFromPlaylist(item.path);
                }}
                className="w-full truncate rounded px-2 py-1.5 text-left text-zinc-300 hover:bg-zinc-800"
              >
                {item.path}
              </button>
            </li>
          ))}
        </ul>
      </section>

      <StudyCard onOpen={onOpenFromPlaylist} />

      <section data-study="vocab" className="rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <h2 className="mb-3 text-sm font-semibold text-zinc-200">{t("library.vocab")}</h2>
        <div className="mb-3 flex gap-2">
          <input
            type="text"
            value={word}
            onChange={(e) => {
              setWord(e.target.value);
            }}
            placeholder={t("library.wordPlaceholder")}
            className="w-1/3 rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs text-zinc-100"
          />
          <input
            type="text"
            value={context}
            onChange={(e) => {
              setContext(e.target.value);
            }}
            placeholder={t("library.contextPlaceholder")}
            className="flex-1 rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs text-zinc-100"
          />
          <button
            type="button"
            onClick={handleAddVocab}
            className="rounded bg-sky-600 px-2.5 py-1 text-xs text-white hover:bg-sky-500"
          >
            {t("library.addVocab")}
          </button>
        </div>
        <ul className="flex max-h-48 flex-col gap-1 overflow-y-auto text-xs">
          {vocab.map((v) => (
            <li key={v.id} className="flex items-center justify-between gap-2 rounded bg-zinc-950/60 px-2 py-1">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => {
                    speakWord(v.word);
                  }}
                  className="rounded border border-zinc-700 px-1.5 py-0.5 text-[10px] text-sky-300 hover:bg-zinc-800"
                >
                  {t("library.speak")}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    testVocabPronunciation(v.word);
                  }}
                  className={`rounded border px-1.5 py-0.5 text-[10px] ${
                    vocabSpeakResult[v.word] === "pass"
                      ? "border-emerald-700 text-emerald-300"
                      : vocabSpeakResult[v.word] === "listening"
                        ? "border-rose-700 text-rose-300"
                        : "border-zinc-700 text-amber-300 hover:bg-zinc-800"
                  }`}
                >
                  {vocabSpeakResult[v.word] === "listening"
                    ? "聆听中..."
                    : vocabSpeakResult[v.word] === "pass"
                      ? "跟读✓"
                      : "跟读检测"}
                </button>
                <span className="font-medium text-zinc-200">{v.word}</span>
              </div>
              <span className="truncate text-zinc-400">{v.contextJson}</span>
            </li>
          ))}
        </ul>
      </section>

      <section className="rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">{t("library.hardSentences")}</h2>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                downloadAnkiTsv(
                  "echoloop-anki-vocab.tsv",
                  vocab.map((v) => [v.word, v.contextJson || v.lemma, "echoloop::vocab"]),
                );
              }}
              className="el-btn el-btn-sm"
            >
              <Download className="h-3.5 w-3.5" strokeWidth={1.85} />
              导出词本 Anki
            </button>
            <button
              type="button"
              onClick={() => {
                downloadAnkiTsv(
                  "echoloop-anki-hard-sentences.tsv",
                  hardSentences.map((h) => [
                    h.snapshotText,
                    `EchoLoop 难句复习 (间隔 ${String(REVIEW_INTERVALS[reviewStages[h.id] ?? 0] ?? 1)} 天)`,
                    "echoloop::hard-sentence",
                  ]),
                );
              }}
              className="el-btn el-btn-sm el-btn-accent-soft"
            >
              <Download className="h-3.5 w-3.5" strokeWidth={1.85} />
              导出难句 Anki
            </button>
          </div>
        </div>
        <div className="mb-3 flex flex-wrap gap-2 text-xs">
          <select aria-label={t("library.allSources")} value={source}
            onChange={(event) => { setSource(event.target.value); }}
            className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1.5">
            <option value="">{t("library.allSources")}</option>
            {["manual", "dictation", "speaking"].map(key =>
              <option key={key} value={key}>{sourceName(key)}</option>)}
          </select>
          <select aria-label={t("library.allFiles")} value={file}
            onChange={(event) => { setFile(event.target.value); }}
            className="min-w-0 max-w-52 rounded border border-zinc-700 bg-zinc-900 px-2 py-1.5">
            <option value="">{t("library.allFiles")}</option>
            {[...new Set(hardSentences.map(h => h.path))].map(path =>
              <option key={path} value={path} title={path}>{path}</option>)}
          </select>
          <select aria-label={t("library.allDays")} value={day}
            onChange={(event) => { setDay(event.target.value); }}
            className="rounded border border-zinc-700 bg-zinc-900 px-2 py-1.5">
            <option value="">{t("library.allDays")}</option>
            {[...new Set(hardSentences.map(h => h.day))].map(date =>
              <option key={date} value={date}>{date}</option>)}
          </select>
        </div>
        {visible.length === 0 && <p className="py-4 text-center text-xs text-zinc-400">
          {t(hardSentences.length === 0 ? "library.noSaved" : "library.noMatches")}
        </p>}
        <ul className="flex max-h-80 flex-col gap-2 overflow-y-auto">
          {visible.map((h) => (
            <li key={h.id} className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-3">
              <div className="flex items-center gap-2 text-[11px] text-zinc-400">
                <span className="shrink-0 text-sky-300">{sourceName(h.source)}</span>
                <span className="truncate" title={h.path}>{h.path.split(/[\\/]/).pop()}</span>
                <time className="ml-auto shrink-0">{h.day}</time>
              </div>
              <p className="my-2 break-words text-sm leading-relaxed text-zinc-100">{h.snapshotText || t("player.noText")}</p>
              {h.changed ? <p className="text-xs text-amber-300">{t("library.changed")}</p> :
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  {(["listen", "dictation", "speaking"] as const).map(tab => (
                    <button type="button" key={tab} disabled={loading}
                      className={tab === "listen" ? "el-btn el-btn-sm el-btn-accent-soft" : "el-btn el-btn-sm"}
                      onClick={() => { onPractice(h, tab); }}>{t(`library.practice_${tab}`)}</button>
                  ))}
                  <span className="ml-auto text-zinc-400">{t("library.interval", { days: REVIEW_INTERVALS[reviewStages[h.id] ?? 0] ?? 1 })}</span>
                  <button type="button" disabled={loading} className="el-btn el-btn-sm text-emerald-300"
                    onClick={() => { updateReviewStage(h.id, true); }}>{t("library.understood")}</button>
                  <button type="button" disabled={loading} className="el-btn el-btn-sm text-amber-300"
                    onClick={() => { updateReviewStage(h.id, false); onPractice(h, "dictation"); }}>{t("library.retryDictation")}</button>
                </div>}
            </li>
          ))}
        </ul>
      </section>
      </div>

      {/* Word Pronunciation & Spelling Drill (T-507) */}
      <section data-study="vocab" className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold text-zinc-200">{t("library.drillTitle")}</h2>
          <div className="flex items-center gap-2 text-xs">
            <button
              type="button"
              onClick={() => {
                speakWord(activeDrillWord, 0.95);
              }}
              className="rounded bg-sky-600 px-3 py-1 text-white hover:bg-sky-500"
            >
              {t("library.drillPlay")}
            </button>
            <button
              type="button"
              onClick={() => {
                speakWord(activeDrillWord, 0.65);
              }}
              className="rounded border border-zinc-700 px-2.5 py-1 text-zinc-200 hover:bg-zinc-800"
            >
              {t("library.drillSlow")}
            </button>
            <button
              type="button"
              onClick={() => {
                setDrillIdx((i) => i + 1);
                setDrillInput("");
                setDrillResult(null);
              }}
              className="rounded border border-zinc-700 px-2.5 py-1 text-zinc-200 hover:bg-zinc-800"
            >
              {t("library.drillNext")}
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2 text-xs">
          <input
            type="text"
            value={drillInput}
            onChange={(e) => {
              setDrillInput(e.target.value);
              setDrillResult(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                setDrillResult(drillInput.trim().toLowerCase() === activeDrillWord.toLowerCase());
              }
            }}
            placeholder={t("library.drillPlaceholder")}
            className="w-64 rounded border border-zinc-700 bg-zinc-950 px-3 py-1.5 text-zinc-100"
          />
          <button
            type="button"
            onClick={() => {
              setDrillResult(drillInput.trim().toLowerCase() === activeDrillWord.toLowerCase());
            }}
            className="rounded bg-emerald-600 px-3 py-1.5 font-medium text-white hover:bg-emerald-500"
          >
            {t("dictation.check")}
          </button>
          {drillResult !== null && (
            <span className={drillResult ? "font-semibold text-emerald-400" : "text-rose-400"}>
              {drillResult
                ? t("library.drillOk")
                : t("library.drillFail", { answer: activeDrillWord })}
            </span>
          )}
        </div>
      </section>
    </div>
  );
}
