import { StudyHome } from "../features/library/StudyHome.js";
import { useStudyClock } from "../features/library/useStudyClock.js";
import { SubtitleSearch } from "../features/player/SubtitleSearch.js";
import { SegmentMenu, useSegmentReview, type CutMenu } from "../features/player/SegmentReview.js";
import { SubtitleEditor, type Column } from "../features/player/SubtitleEditor.js";
import { RepeatControls } from "../features/player/RepeatControls.js";
import { isVideoMedia, VideoStage } from "../features/player/VideoStage.js";
import { formatKeyStroke, getDefaultBindings, type KeyBinding, resolveKeyEvent } from "@echoloop/keymap";
import type { SegmentClickEvent, WaveformSegment, WaveformStyle } from "@echoloop/waveform";
import { adjustView, nudge, page, timestamp, WaveformCanvas, type ViewRange } from "@echoloop/waveform";
import { listen } from "@tauri-apps/api/event";
import {
  House,
  AlignLeft,
  BookMarked,
  BookOpen,
  ChevronsLeft,
  FolderOpen,
  Gauge,
  GitMerge,
  Globe,
  Headphones,
  Keyboard,
  ListPlus,
  Maximize2,
  Mic,
  Moon,
  Pause,
  PenLine,
  Play,
  Presentation,
  Redo2,
  RotateCcw,
  Scissors,
  Settings,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Sparkles,
  Star,
  Sun,
  Undo2,
  Volume2,
  Wrench,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type BookmarkViewDto,
  type PlaybackViewDto,
  type SegmentViewDto,
  type WorkspaceViewDto,
} from "../bindings.js";
import { DictationPanel } from "../features/dictation/DictationPanel.js";
import { MonkeyTypePanel } from "../features/typing/MonkeyTypePanel.js";
import { WordLookupDrawer } from "../features/dict/WordLookupDrawer.js";
import { SettingsPanel } from "../features/settings/SettingsPanel.js";
import { SpeakingPanel } from "../features/speaking/SpeakingPanel.js";
import { ToolsPanel } from "../features/tools/ToolsPanel.js";

const LibraryPanel = lazy(async () => ({
  default: (await import("../features/library/LibraryPanel.js")).LibraryPanel,
}));

type ActiveTab = "home" | "listen" | "dictation" | "typing" | "speaking" | "tools" | "library" | "settings";

function formatIpcError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "object" && err !== null) {
    const rec = err as Record<string, unknown>;
    if (typeof rec["detail"] === "string" && rec["detail"].length > 0) return rec["detail"];
    if (typeof rec["messageKey"] === "string" && rec["messageKey"].length > 0) {
      return rec["messageKey"];
    }
    if (typeof rec["code"] === "string" && rec["code"].length > 0) return rec["code"];
  }
  return String(err);
}

function formatMs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  const remMs = Math.max(0, Math.floor(ms % 1000));
  return `${String(min).padStart(2, "0")}:${String(sec).padStart(2, "0")}.${String(remMs).padStart(3, "0")}`;
}

export function App() {
  const { t, i18n } = useTranslation();
  const [retrySegment, setRetrySegment] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<ActiveTab>("home");
  useEffect(() => {
    if (activeTab !== "dictation") setRetrySegment(null);
  }, [activeTab]);
  const [mediaPath, setMediaPath] = useState("");
  const [workspace, setWorkspace] = useState<WorkspaceViewDto | null>(null);
  const [playback, setPlayback] = useState<PlaybackViewDto | null>(null);
  const [bookmarks, setBookmarks] = useState<BookmarkViewDto[]>([]);
  const [loading, setLoading] = useState(false);
  useStudyClock(activeTab, workspace !== null, loading);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [viewRange, setViewRange] = useState<{ startMs: number; endMs: number }>({
    startMs: 0,
    endMs: 10_000,
  });

  // Smart segmentation panel state
  const [showSegPanel, setShowSegPanel] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [asrProgress, setAsrProgress] = useState<{ done: number; total: number } | null>(null);
  const [lookupQuery, setLookupQuery] = useState<string | null>(null);
  const [showAlignPanel, setShowAlignPanel] = useState(false);
  const [alignText, setAlignText] = useState("");

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void listen<{ done: number; total: number }>("asr-progress", (ev) => {
      setAsrProgress(ev.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten !== null) unlisten();
    };
  }, []);
  const [segLengthLevel, setSegLengthLevel] = useState(3);
  const [noisyMode, setNoisyMode] = useState(false);
  const [showSegAdvanced, setShowSegAdvanced] = useState(false);
  const [flowStep, setFlowStep] = useState<number>(1);
  const [theme, setTheme] = useState<"dark" | "light">(() => {
    try {
      const saved = window.localStorage.getItem("echoloop.theme");
      if (saved === "light" || saved === "dark") return saved;
    } catch {
      // ignore storage errors
    }
    return "dark";
  });
  const [showShortcuts, setShowShortcuts] = useState(false);
  const [showSlideMode, setShowSlideMode] = useState(false);
  const [remoteMode, setRemoteMode] = useState(false);
  const [waveformLayout, setWaveformLayout] = useState<"dual" | "zoomOnly" | "textFocus" | "article">("dual");
  const [showWaveSettings, setShowWaveSettings] = useState(false);
  const [follow, setFollow] = useState(true);
  const [detailHeight, setDetailHeight] = useState(140);
  const [detailOverride, setDetailOverride] = useState<ViewRange | null>(null);
  const [waveHeightPx, setWaveHeightPx] = useState(120);
  const [waveStyle, setWaveStyle] = useState<WaveformStyle>("envelope");
  const [showSegmentBounds, setShowSegmentBounds] = useState(true);
  const [batchStepMs, setBatchStepMs] = useState(100);
  const [videoOriginal, setVideoOriginal] = useState(true);
  const [videoTranslation, setVideoTranslation] = useState(true);
  const hasVideo = workspace !== null && isVideoMedia(workspace.title);
  const [textRevealMode, setTextRevealMode] = useState<"all" | "activeOnly" | "blind">("all");
  const [revealedSegId, setRevealedSegId] = useState<string | null>(null);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem("echoloop.theme", theme);
    } catch {
      // ignore storage errors
    }
  }, [theme]);

  useEffect(() => {
    const onKey = (ev: KeyboardEvent): void => {
      const tag = (ev.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      if (ev.key === "?") {
        ev.preventDefault();
        setShowShortcuts((v) => !v);
      } else if (ev.altKey && ev.key.toLowerCase() === "w") {
        ev.preventDefault();
        setWaveformLayout((prev) =>
          prev === "dual" ? "zoomOnly" : prev === "zoomOnly" ? "textFocus" : "dual",
        );
      } else if (ev.altKey && ev.key.toLowerCase() === "s") {
        ev.preventDefault();
        setShowSlideMode((v) => !v);
      } else if (ev.key === "Escape") {
        setShowShortcuts(false);
        setShowWaveSettings(false);
        setShowSlideMode(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);
  const [noiseThreshold, setNoiseThreshold] = useState(2000);
  const [minPauseMs, setMinPauseMs] = useState(400);
  const [minSegmentMs, setMinSegmentMs] = useState(1200);
  const [allowedBursts, setAllowedBursts] = useState(2);
  const [trimSilence, setTrimSilence] = useState(true);
  const [previewCount, setPreviewCount] = useState<number | null>(null);

  const playheadMsRef = useRef<number>(0);
  const [bindings, setBindings] = useState<KeyBinding[]>(() => {
    try {
      const saved = window.localStorage.getItem("echoloop.keymap");
      if (saved !== null) {
        const parsed = JSON.parse(saved) as KeyBinding[];
        if (Array.isArray(parsed) && parsed.length > 0) {
          const added = getDefaultBindings().filter(binding => binding.scope === "segmentEdit" &&
            !parsed.some(savedBinding => savedBinding.id === binding.id));
          return [...parsed, ...added];
        }
      }
    } catch {
      // ignore invalid storage
    }
    return getDefaultBindings();
  });

  const handleChangeBindings = useCallback((next: KeyBinding[]): void => {
    setBindings(next);
    try {
      window.localStorage.setItem("echoloop.keymap", JSON.stringify(next));
    } catch {
      // ignore storage quota errors
    }
  }, []);
  const isMac = useMemo(
    () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.userAgent),
    [],
  );

  const toggleLanguage = (): void => {
    const next = i18n.language === "zh-CN" ? "en" : "zh-CN";
    void i18n.changeLanguage(next);
  };

  const applyPlayback = useCallback((snap: PlaybackViewDto): void => {
    playheadMsRef.current = snap.posMs ?? 0;
    setPlayback(snap);
  }, []);

  const updateSegments = useCallback((segments: SegmentViewDto[]): void => {
    setWorkspace((prev) => (prev ? { ...prev, segments } : prev));
    setPreviewCount(null);
  }, []);

  const openPath = useCallback(async (targetPath: string, reviewId: string | null = null, tab: ActiveTab = "listen"): Promise<void> => {
    const trimmed = targetPath.trim();
    if (trimmed.length === 0) return;
    if (reviewId === null) setMediaPath(trimmed);
    setLoading(true);
    setErrorMsg(null);
    setPreviewCount(null);
    try {
      const ws = await commands.openMedia(trimmed, reviewId);
      setMediaPath(trimmed);
      setWorkspace(ws);
      setFollow(true);
      setViewRange({ startMs: 0, endMs: ws.durationMs ?? 1000 });
      const restored = await commands.pollPlayback();
      playheadMsRef.current = restored?.posMs ?? 0;
      setPlayback(restored);
      const bms = await commands.getBookmarks();
      setBookmarks(bms);
      setRetrySegment(reviewId && tab === "dictation" ? ws.currentSegmentId : null);
      setActiveTab(tab);
    } catch (err) {
      setErrorMsg(reviewId === null ? formatIpcError(err) :
        t((err as { code?: string } | null)?.code === "REVIEW_CHANGED" ? "library.changed" : "library.openFailed"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  const runRepeatAction = useCallback(
    async (actionId: string): Promise<void> => {
      try {
        const snap = await commands.dispatchRepeatAction(actionId);
        applyPlayback(snap);
      } catch (err) {
        setErrorMsg(formatIpcError(err));
      }
    },
    [applyPlayback],
  );

  const activeSegmentId = playback?.currentSegmentId ?? workspace?.currentSegmentId ?? null;
  const activeSegment = useMemo(() => {
    if (workspace === null || activeSegmentId === null) return null;
    return workspace.segments.find((s) => s.id === activeSegmentId) ?? null;
  }, [activeSegmentId, workspace]);

  const [searchMode, setSearchMode] = useState<"find" | "replace" | null>(null);
  const [editor, setEditor] = useState<{index: number; column: Column} | null>(null);
  const editing = editor ? workspace?.segments[editor.index] : undefined;
  const navigateEditor = useCallback((index: number | null, column: Column) => {
    setEditor(index === null ? null : { index, column });
  }, []);
  const subtitleClick = useRef<number | undefined>(undefined);
  const subtitleList = useRef<HTMLUListElement>(null);
  const activeRow = useRef<HTMLLIElement>(null);
  useEffect(() => {
    setEditor(null);
    setSearchMode(null);
    return () => { window.clearTimeout(subtitleClick.current); };
  }, [workspace?.quickHash, activeTab]);
  // CWE-013: scroll only this list, leaving the player controls stationary.
  useEffect(() => {
    const list = subtitleList.current;
    const row = activeRow.current;
    if (!follow || !list || !row || editor || searchMode) return;
    const offset = row.getBoundingClientRect().top - list.getBoundingClientRect().top;
    list.scrollTop += offset - (list.clientHeight - row.offsetHeight) / 2;
  }, [activeSegmentId, follow, activeTab, editor, searchMode, workspace?.quickHash]);

  const deferSubtitleClick = (detail: number, action: () => void) => {
    window.clearTimeout(subtitleClick.current);
    if (detail === 0) action();
    else if (detail === 1) subtitleClick.current = window.setTimeout(action, 300);
  };
  const [audition, setAudition] = useState(false);
  const reportEditError = useCallback((err: unknown) => { setErrorMsg(formatIpcError(err)); }, []);
  useEffect(() => {
    void commands.boundaryAudition(null).then(setAudition).catch(reportEditError);
  }, [reportEditError]);
  const previewBoundary = useCallback((ms: number) => {
    void commands.previewBoundary(ms).catch(reportEditError);
  }, [reportEditError]);
  const edit = useCallback((result: Promise<SegmentViewDto[]>) => {
    void result.then(updateSegments).catch(reportEditError);
  }, [reportEditError, updateSegments]);
  const editMarker = useCallback((action: "mergePrev" | "mergeNext" | "delete", id: string) => {
    if (action === "delete") edit(commands.deleteSegment(id));
    else if (action === "mergePrev") edit(commands.mergePrevSegment(id));
    else edit(commands.mergeNextSegment(id));
  }, [edit]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent): void => {
      if (e.defaultPrevented || (e.code === "Escape" && (showSlideMode || showShortcuts || showWaveSettings))) return;
      if (activeTab === "home") return;
      const target = e.target as HTMLElement | null;
      const targetIsInput =
        target !== null &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      const hit = resolveKeyEvent(
        {
          code: e.code,
          ctrlKey: e.ctrlKey,
          metaKey: e.metaKey,
          altKey: e.altKey,
          shiftKey: e.shiftKey,
          isComposing: e.isComposing,
          targetIsInput,
        },
        activeTab === "listen" && workspace && !showShortcuts && !showSlideMode
          ? ["listen", "segmentEdit"] : ["listen"],
        bindings,
        isMac,
      );

      if (hit === null) return;
      e.preventDefault();

      if (hasVideo && activeTab === "listen" && !showSlideMode && !showShortcuts) {
        if (hit.id === "text.toggleOriginal") { if (!e.repeat) setVideoOriginal(v => !v); return; }
        if (hit.id === "text.toggleTranslation") { if (!e.repeat) setVideoTranslation(v => !v); return; }
        if (hit.id === "seek.back" || hit.id === "seek.fwd") {
          void runRepeatAction(hit.id);
          return;
        }
      }
      if (hit.scope === "segmentEdit") {
        if (e.repeat && !hit.id.startsWith("segment.nudge")) return;
        if (hit.id === "subtitle.find") setSearchMode("find");
        else if (hit.id === "subtitle.replace") setSearchMode("replace");
        else if (hit.id === "segment.splitAtPlayhead") edit(commands.splitSegmentAt(playheadMsRef.current));
        else if (hit.id === "edit.undo") edit(commands.undoSegmentEdit());
        else if (hit.id === "edit.redo") edit(commands.redoSegmentEdit());
        else if (activeSegment) {
          if (hit.id === "segment.mergePrev") editMarker("mergePrev", activeSegment.id);
          else if (hit.id === "segment.mergeNext") editMarker("mergeNext", activeSegment.id);
          else if (hit.id.startsWith("segment.nudge")) {
            const start = hit.id.startsWith("segment.nudgeStart");
            const at = (start ? activeSegment.startMs : activeSegment.endMs) ?? 0;
            const delta = hit.id.endsWith("Back") ? -10 : 10;
            edit(commands.moveSegmentBoundary(activeSegment.id, start ? "start" : "end", at + delta));
          }
        }
        return;
      }
      if (
        hit.id === "transport.toggle" ||
        hit.id === "repeat.cycleMode" ||
        hit.id === "repeat.key1" ||
        hit.id === "repeat.key2" ||
        hit.id === "segment.prev" ||
        hit.id === "segment.next" ||
        hit.id === "seek.regionStart"
      ) {
        void runRepeatAction(hit.id);
      } else if (hit.id === "rate.up" && playback !== null) {
        const curRate = playback.rate ?? 1;
        const nextRate = Math.min(3.0, Number((curRate + 0.1).toFixed(2)));
        void commands.setPlaybackRate(nextRate).then((r) => {
          if (r !== null) setPlayback((p) => (p ? { ...p, rate: r } : p));
        });
      } else if (hit.id === "rate.down" && playback !== null) {
        const curRate = playback.rate ?? 1;
        const nextRate = Math.max(0.3, Number((curRate - 0.1).toFixed(2)));
        void commands.setPlaybackRate(nextRate).then((r) => {
          if (r !== null) setPlayback((p) => (p ? { ...p, rate: r } : p));
        });
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [hasVideo, activeTab, workspace, activeSegment, edit, editMarker, bindings, isMac, playback, runRepeatAction, showSlideMode, showShortcuts, showWaveSettings]);

  useEffect(() => {
    if (workspace === null || loading) return;
    let inFlight = false;
    let cancelled = false;
    const timer = window.setInterval(() => {
      if (inFlight || cancelled) return;
      inFlight = true;
      void commands
        .pollPlayback()
        .then((snap) => {
          if (cancelled || snap === null) return;
          const posMs = snap.posMs ?? 0;
          playheadMsRef.current = posMs;
          if (follow && snap.isPlaying) {
            setViewRange(prev => page(prev, workspace.durationMs ?? 1000, posMs));
          }
          setPlayback((prev) => {
            if (
              prev !== null &&
              prev.rate === snap.rate &&
              prev.effectiveRate === snap.effectiveRate &&
              prev.isPlaying === snap.isPlaying &&
              prev.phase === snap.phase &&
              prev.currentSegmentId === snap.currentSegmentId &&
              prev.repeatMode === snap.repeatMode &&
              prev.passIndex === snap.passIndex &&
              prev.loopIndex === snap.loopIndex &&
              prev.planId === snap.planId &&
              prev.loopCount === snap.loopCount &&
              prev.textView === snap.textView &&
              Math.ceil(prev.waitMs / 100) === Math.ceil(snap.waitMs / 100) &&
              (prev.region?.fromMs ?? null) === (snap.region?.fromMs ?? null) &&
              (prev.region?.toMs ?? null) === (snap.region?.toMs ?? null)
            ) {
              return prev;
            }
            return snap;
          });
        })
        .finally(() => {
          inFlight = false;
        });
    }, 50);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [workspace, follow, loading]);

  const subtitleView = playback?.textView ?? "default";
  const blindPass = subtitleView === "hideText" || (subtitleView === "default" && textRevealMode === "blind");
  const displayText = (segment: SegmentViewDto) => {
    if (subtitleView === "translationOnly") return segment.translation || t("planEditor.noTranslation");
    if (subtitleView === "showAll" && segment.translation) return [segment.text, segment.translation].join(" · ");
    return segment.text;
  };
  useEffect(() => {
    setRevealedSegId(null);
  }, [subtitleView, playback?.planId, playback?.passIndex, playback?.loopIndex, playback?.currentSegmentId, workspace?.quickHash]);

  const duration = workspace?.durationMs ?? 1000;
  const detailStart = Math.max(0, (activeSegment?.startMs ?? 0) - 1000);
  const detailEnd = Math.min(duration, (activeSegment?.endMs ?? 0) + 1000);
  const detail = detailOverride ?? { startMs: detailStart, endMs: detailEnd };
  useEffect(() => {
    setDetailOverride(null);
  }, [workspace?.quickHash, activeSegmentId, detailStart, detailEnd]);

  useEffect(() => {
    if (!follow || !activeSegment) return;
    const position = playheadMsRef.current;
    setViewRange(prev => page(prev, duration, position));
  }, [activeSegment, duration, follow]);

  const difficultyBadge = useMemo(() => {
    if (workspace === null || workspace.segments.length === 0) return null;
    let totalWords = 0;
    let speechMs = 0;
    for (const s of workspace.segments) {
      const w = s.text.trim().split(/\s+/).filter(Boolean).length;
      totalWords += w;
      if (w > 0) {
        speechMs += Math.max(0, (s.endMs ?? 0) - (s.startMs ?? 0));
      }
    }
    if (totalWords === 0 || speechMs <= 0) return null;
    const wpm = Math.round(totalWords / (speechMs / 60_000));
    const label = wpm <= 140 ? "适合精听" : wpm <= 180 ? "进阶精听" : "语速偏快";
    return { wpm, label };
  }, [workspace]);

  useEffect(() => {
    if (workspace === null) return;
    try {
      const saved = window.localStorage.getItem(`echoloop.flow.${workspace.quickHash}`);
      if (saved !== null) {
        const stepNum = Number(saved);
        if (stepNum >= 1 && stepNum <= 5) {
          setFlowStep(stepNum);
          return;
        }
      }
    } catch {
      // ignore storage errors
    }
    setFlowStep(1);
  }, [workspace]);

  const handleSelectFlowStep = (stepNum: number): void => {
    setFlowStep(stepNum);
    if (workspace !== null) {
      try {
        window.localStorage.setItem(`echoloop.flow.${workspace.quickHash}`, String(stepNum));
      } catch {
        // ignore storage errors
      }
    }
    if (stepNum === 1) setActiveTab("listen");
    else if (stepNum === 2 || stepNum === 3) setActiveTab("dictation");
    else if (stepNum === 4) setActiveTab("speaking");
    else if (stepNum === 5) setActiveTab("library");
  };

  const { issues, pauses } = useSegmentReview(workspace?.quickHash, workspace?.segments,
    minSegmentMs, noiseThreshold, minPauseMs, reportEditError);
  const [menu, setMenu] = useState<CutMenu | null>(null);
  const [reviewId, setReviewId] = useState<string | null>(null);
  const openMenu = (ms: number, x: number, y: number) => { setMenu({ms, x, y}); };

  const locateSegment = (index: number) => {
    const seg = workspace?.segments[index];
    if (!seg) return;
    const start = seg.startMs ?? 0;
    const end = seg.endMs ?? 0;
    const list = subtitleList.current;
    const row = list?.children.item(index);
    if (list && row) {
      list.scrollTop += row.getBoundingClientRect().top - list.getBoundingClientRect().top
        - (list.clientHeight - row.getBoundingClientRect().height) / 2;
    }
    setReviewId(seg.id);
    setFollow(false);
    if (waveformLayout === "zoomOnly") setWaveformLayout("dual");
    setViewRange({startMs: Math.max(0, start - 1000), endMs: Math.min(duration, end + 1000)});
  };

  const nextIssue = () => {
    if (!workspace) return;
    const rows = workspace.segments;
    const current = rows.findIndex(seg => seg.id === (follow ? activeSegmentId : reviewId));
    const next = rows.findIndex((seg, index) => index > current && issues.has(seg.id));
    locateSegment(next < 0 ? rows.findIndex(seg => issues.has(seg.id)) : next);
  };

  const waveformSegments: WaveformSegment[] = useMemo(() => {
    if (workspace === null) return [];
    return workspace.segments.map((s) => ({
      id: s.id,
      startMs: s.startMs ?? 0,
      endMs: s.endMs ?? 0,
      selected: s.selected,
      highlighted: s.id === activeSegmentId,
      review: issues.get(s.id),
    }));
  }, [activeSegmentId, workspace, issues]);

  const handleSegmentClick = (ev: SegmentClickEvent): void => {
    if (workspace === null) return;
    if (ev.button === "right" && playback?.repeatMode !== "range" && ev.segmentId !== null) {
      const target = workspace.segments.find((s) => s.id === ev.segmentId);
      if (target !== undefined) {
        void commands
          .setSegmentSelected(ev.segmentId, !target.selected)
          .then(updateSegments)
          .catch((err: unknown) => {
            setErrorMsg(formatIpcError(err));
          });
      }
      return;
    }
    const idx =
      ev.segmentId === null
        ? null
        : workspace.segments.findIndex((s) => s.id === ev.segmentId);
    void commands
      .clickWaveform(
        ev.atMs,
        ev.button,
        ev.highlighted,
        idx !== null && idx >= 0 ? idx : null,
      )
      .then(applyPlayback);
  };

  const handleRegionDrag = (ev: { fromMs: number; toMs: number }): void => {
    if (workspace === null) return;
    void commands
      .playRegion(ev.fromMs, ev.toMs)
      .then(applyPlayback)
      .catch((err: unknown) => {
        setErrorMsg(formatIpcError(err));
      });
  };

  const handleSplitRequest = (atMs: number): void => {
    if (workspace === null) return;
    void commands
      .splitSegmentAt(atMs)
      .then(updateSegments)
      .catch((err: unknown) => {
        setErrorMsg(formatIpcError(err));
      });
  };

  const handleBoundaryDrag = (ev: {
    segmentId: string;
    edge: "start" | "end";
    toMs: number;
    phase: "move" | "commit";
  }): void => {
    if (workspace === null || ev.phase !== "commit") return;
    void commands
      .moveSegmentBoundary(ev.segmentId, ev.edge, ev.toMs)
      .then(updateSegments)
      .catch((err: unknown) => {
        setErrorMsg(formatIpcError(err));
      });
  };

  // TODO(Q-009) Manual navigation holds the view until follow is enabled again.
  const navigate = useCallback((factor: number, anchor: number, pan: number) => {
    setFollow(false);
    setViewRange(prev => adjustView(prev, duration, factor, anchor, pan));
  }, [duration]);

  const navigateDetail = useCallback((factor: number, anchor: number, pan: number) => {
    setDetailOverride(prev => adjustView(prev ?? { startMs: detailStart, endMs: detailEnd },
      duration, factor, anchor, pan));
  }, [detailEnd, detailStart, duration]);

  const zoom = (factor: number): void => {
    if (waveformLayout === "zoomOnly") navigateDetail(factor, 0.5, 0);
    else navigate(factor, 0.5, 0);
  };

  const fromMs = playback?.region?.fromMs;
  const toMs = playback?.region?.toMs;
  const region = useMemo(() => fromMs == null || toMs == null ? null : { fromMs, toMs }, [fromMs, toMs]);

  return (
    <main className="mx-auto flex min-h-screen max-w-6xl flex-col gap-4 p-6 text-zinc-100">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800 pb-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">{t("app.title")}</h1>
          <p className="text-xs text-zinc-400">{t("app.subtitle")}</p>
        </div>

        <nav className="el-group flex-wrap">
          {(
            [
              ["home", House],
              ["listen", Headphones],
              ["dictation", PenLine],
              ["typing", Keyboard],
              ["speaking", Mic],
              ["tools", Wrench],
              ["library", BookMarked],
              ["settings", Settings],
            ] as const
          ).map(([tab, Icon]) => (
            <button
              key={tab}
              type="button"
              data-active={activeTab === tab}
              onClick={() => {
                setActiveTab(tab);
              }}
              className="el-group-btn"
            >
              <Icon className="h-3.5 w-3.5" strokeWidth={1.85} />
              {t(`tabs.${tab}`)}
            </button>
          ))}
        </nav>

        <div className="flex flex-1 items-center justify-end gap-2">
          <button
            type="button"
            onClick={() => {
              setTheme((prev) => (prev === "dark" ? "light" : "dark"));
            }}
            title="切换亮/暗主题"
            className="el-btn el-btn-icon"
          >
            {theme === "dark" ? (
              <Sun className="h-3.5 w-3.5 text-amber-300" strokeWidth={1.85} />
            ) : (
              <Moon className="h-3.5 w-3.5 text-sky-600" strokeWidth={1.85} />
            )}
          </button>
          <button
            type="button"
            onClick={() => {
              setShowShortcuts(true);
            }}
            title="快捷键速查表 (?)"
            className="el-btn el-btn-icon"
          >
            <Keyboard className="h-3.5 w-3.5" strokeWidth={1.85} />
          </button>
          <input
            type="text"
            value={mediaPath}
            onChange={(e) => {
              setMediaPath(e.target.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && mediaPath.trim().length > 0 && !loading) {
                void openPath(mediaPath);
              }
            }}
            placeholder={t("player.mediaPathPlaceholder")}
            aria-label={t("player.mediaPathPlaceholder")}
            className="h-8 w-full max-w-xs rounded-lg border border-zinc-700/80 bg-zinc-900/90 px-3 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-sky-500 focus:outline-none"
          />
          <button
            type="button"
            disabled={loading}
            onClick={() => {
              void commands.pickMediaFile().then((picked) => {
                if (picked !== null) {
                  setMediaPath(picked);
                  void openPath(picked);
                }
              });
            }}
            className="el-btn"
          >
            <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.85} />
            {t("player.browseMedia")}
          </button>
          <button
            type="button"
            disabled={loading}
            onClick={() => {
              if (mediaPath.trim().length > 0) {
                void openPath(mediaPath);
              } else {
                void commands.pickMediaFile().then((picked) => {
                  if (picked !== null) {
                    setMediaPath(picked);
                    void openPath(picked);
                  }
                });
              }
            }}
            className="el-btn el-btn-primary"
          >
            {t("player.openMedia")}
          </button>
          <button
            type="button"
            onClick={toggleLanguage}
            aria-label={t("app.languageToggle")}
            className="el-btn"
          >
            <Globe className="h-3.5 w-3.5" strokeWidth={1.85} />
            {i18n.language}
          </button>
        </div>
      </header>

      {activeTab !== "home" && workspace !== null && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-zinc-800/80 bg-zinc-900/50 px-3 py-2 text-xs">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="mr-1 font-medium text-zinc-400">五步闭环：</span>
            {(
              [
                [1, "① 盲听断句"],
                [2, "② 逐句听写"],
                [3, "③ 错误归因"],
                [4, "④ 口语跟读"],
                [5, "⑤ 间隔复听"],
              ] as const
            ).map(([stepNum, label]) => (
              <button
                key={String(stepNum)}
                type="button"
                onClick={() => {
                  handleSelectFlowStep(stepNum);
                }}
                className={`rounded px-2 py-0.5 transition ${
                  flowStep === stepNum
                    ? "bg-sky-600 font-medium text-white"
                    : "text-zinc-300 hover:bg-zinc-800"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
          {difficultyBadge !== null && (
            <span className="rounded border border-emerald-800/60 bg-emerald-950/40 px-2 py-0.5 text-[11px] text-emerald-300">
              {difficultyBadge.wpm} WPM · {difficultyBadge.label}
            </span>
          )}
        </div>
      )}

      {loading && (
        <div className="rounded-md border border-sky-800 bg-sky-950/40 px-4 py-2 text-sm text-sky-300">
          {t("player.loading")}
        </div>
      )}

      {workspace?.outputError && (
        <div role="alert" className="rounded-md border border-rose-800 bg-rose-950/40 px-4 py-2 text-sm text-rose-300">
          {t("player.outputUnavailable")}
          <details className="mt-1 text-xs">
            <summary className="cursor-pointer">{t("player.outputDetails")}</summary>
            <p className="break-words">{workspace.outputError}</p>
          </details>
        </div>
      )}

      {errorMsg !== null && (
        <div className="rounded-md border border-rose-800 bg-rose-950/40 px-4 py-2 text-sm text-rose-300">
          {errorMsg}
        </div>
      )}

      {transcribing && (
        <div className="flex items-center gap-3 rounded-md border border-emerald-800/70 bg-emerald-950/30 px-4 py-2 text-xs text-emerald-300">
          <span className="shrink-0">{t("player.transcribing")}</span>
          <div className="h-2 flex-1 overflow-hidden rounded bg-zinc-800">
            <div
              className="h-full bg-emerald-500 transition-all"
              style={{
                width: `${String(
                  asrProgress !== null && asrProgress.total > 0
                    ? Math.round((asrProgress.done / asrProgress.total) * 100)
                    : 5,
                )}%`,
              }}
            />
          </div>
          <span className="shrink-0 font-mono">
            {asrProgress !== null
              ? `${String(asrProgress.done)}/${String(asrProgress.total)} (${String(
                  asrProgress.total > 0
                    ? Math.round((asrProgress.done / asrProgress.total) * 100)
                    : 0,
                )}%)`
              : "0%"}
          </span>
        </div>
      )}

      {lookupQuery !== null && (
        <WordLookupDrawer
          query={lookupQuery}
          contextSentence={activeSegment?.text ?? ""}
          onClose={() => {
            setLookupQuery(null);
          }}
          onQueryChange={setLookupQuery}
        />
      )}

      {activeTab === "typing" && (
        <MonkeyTypePanel segments={workspace?.segments ?? []} />
      )}

      {activeTab === "dictation" && (
        <DictationPanel
          retrySegment={retrySegment}
          activeSegment={activeSegment}
          segments={workspace?.segments ?? []}
          onReplay={() => {
            void runRepeatAction("transport.toggle");
          }}
          onPrevSegment={() => {
            void runRepeatAction("segment.prev");
          }}
          onNextSegment={() => {
            void runRepeatAction("segment.next");
          }}
          onContinuousMode={() => {
            void commands.setRepeatMode("continuous").then(applyPlayback);
          }}
          onGoSpeaking={() => {
            setActiveTab("speaking");
          }}
          onReplaySlow={() => {
            void commands.setPlaybackRate(0.75).then((r) => {
              if (r !== null) setPlayback((p) => (p ? { ...p, rate: r } : p));
              void runRepeatAction("seek.regionStart");
            });
          }}
        />
      )}

      {activeTab === "speaking" && (
        <SpeakingPanel
          activeSegment={activeSegment}
          playbackRate={playback?.rate ?? 1}
          isPlaying={playback?.isPlaying ?? false}
          playbackPhase={playback?.phase ?? "idle"}
          playheadMsRef={playheadMsRef}
          onRateChange={(val) => {
            void commands.setPlaybackRate(val).then((r) => {
              if (r !== null) setPlayback((p) => (p ? { ...p, rate: r } : p));
            });
          }}
          onTogglePlay={() => {
            void runRepeatAction("transport.toggle");
          }}
          onPlayFromStart={() => {
            void runRepeatAction("seek.regionStart");
          }}
          onPrevSegment={() => {
            void commands.clearRegion().finally(() => {
              void runRepeatAction("segment.prev");
            });
          }}
          onNextSegment={() => {
            void commands.clearRegion().finally(() => {
              void runRepeatAction("segment.next");
            });
          }}
        />
      )}

      {activeTab === "tools" && (
        <ToolsPanel
          activeSegment={activeSegment}
          hasWorkspace={workspace !== null}
          onCoursewareOpened={(ws) => {
            setPlayback(null);
            setWorkspace(ws);
            setFollow(true);
            setViewRange({ startMs: 0, endMs: ws.durationMs ?? 1000 });
            playheadMsRef.current = 0;
            setActiveTab("listen");
          }}
        />
      )}

      {activeTab === "home" && (
        <StudyHome current={workspace} loading={loading}
          onReturn={() => { setActiveTab("listen"); }}
          onPick={() => {
            void commands.pickMediaFile().then(picked => {
              if (picked !== null) void openPath(picked);
            }).catch(reportEditError);
          }}
          onOpen={path => { void openPath(path); }}
          onPractice={(item, tab) => { void openPath(item.path, item.id, tab); }} />
      )}

      {activeTab === "library" && (
        <Suspense fallback={<p role="status">{t("tabs.library")}…</p>}>
          <LibraryPanel
            loading={loading}
            onPractice={(item, tab) => { void openPath(item.path, item.id, tab); }}
            onOpenFromPlaylist={(path) => {
              void openPath(path);
            }}
          />
        </Suspense>
      )}

      {activeTab === "settings" && (
        <SettingsPanel bindings={bindings} onChangeBindings={handleChangeBindings} />
      )}

      {activeTab === "listen" &&
        (workspace === null ? (
          <section className="flex flex-1 flex-col items-center justify-center gap-4 rounded-lg border border-dashed border-zinc-800 bg-zinc-900/40 p-10 text-center">
            <p className="text-sm text-zinc-300">{t("player.emptyHint")}</p>
            <div className="grid max-w-2xl gap-3 text-left text-xs text-zinc-400 sm:grid-cols-3">
              <div className="rounded border border-zinc-800 bg-zinc-950/60 p-3">
                <div className="mb-1 font-semibold text-sky-400">{t("onboarding.step1Title")}</div>
                <p>{t("onboarding.step1Desc")}</p>
              </div>
              <div className="rounded border border-zinc-800 bg-zinc-950/60 p-3">
                <div className="mb-1 font-semibold text-emerald-400">{t("onboarding.step2Title")}</div>
                <p>{t("onboarding.step2Desc")}</p>
              </div>
              <div className="rounded border border-zinc-800 bg-zinc-950/60 p-3">
                <div className="mb-1 font-semibold text-amber-400">{t("onboarding.step3Title")}</div>
                <p>{t("onboarding.step3Desc")}</p>
              </div>
            </div>
            <button
              type="button"
              onClick={() => {
                void commands.pickMediaFile().then((picked) => {
                  if (picked !== null) {
                    setMediaPath(picked);
                    void openPath(picked);
                  }
                });
              }}
              className="rounded-md bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-500"
            >
              {t("player.browseMedia")}
            </button>
          </section>
        ) : (
          <>
            {hasVideo && (
              <VideoStage
                key={workspace.quickHash}
                playhead={playheadMsRef}
                blind={blindPass}
                revealed={revealedSegId === activeSegmentId}
                original={videoOriginal}
                translation={videoTranslation}
                onCaption={which => {
                  if (which === "original") setVideoOriginal(v => !v);
                  if (which === "translation") setVideoTranslation(v => !v);
                  if (which === "reveal") {
                    if (!videoOriginal && !videoTranslation) setVideoOriginal(true);
                    setRevealedSegId(activeSegmentId);
                  }
                  if (which === "blind") {
                    if (subtitleView === "hideText") setRevealedSegId(revealedSegId === null ? activeSegmentId : null);
                    else {
                      setTextRevealMode(blindPass ? "all" : "blind");
                      setRevealedSegId(null);
                    }
                  }
                }}
                onAction={action => { void runRepeatAction(action); }}
                onRate={rate => {
                  void commands.setPlaybackRate(rate).then(() => commands.pollPlayback())
                    .then(snap => { if (snap) applyPlayback(snap); }).catch(reportEditError);
                }}
                onPractice={tab => {
                  void commands.dispatchRepeatAction("video.practice").then(snap => {
                    applyPlayback(snap);
                    setActiveTab(tab);
                  }).catch(reportEditError);
                }}
                quickHash={workspace.quickHash}
                title={workspace.title}
                playback={playback}
                activeSegment={activeSegment}
                onLookupWord={(w) => {
                  setLookupQuery(w);
                }}
                onTogglePlay={() => {
                  void runRepeatAction("transport.toggle");
                }}
              />
            )}
            <section className="rounded-lg border border-zinc-800 bg-zinc-900/70 p-3">
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400">
                <span className="font-medium text-zinc-200">{workspace.title}</span>
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      void commands.addPlaylistEntry(mediaPath);
                    }}
                    className="el-btn el-btn-sm"
                  >
                    <ListPlus className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.addToPlaylist")}
                  </button>
                  <div className="el-group">
                    <button
                      type="button"
                      title={t("player.zoomIn")}
                      onClick={() => {
                        zoom(0.5);
                      }}
                      className="el-group-btn"
                    >
                      <ZoomIn className="h-3.5 w-3.5" strokeWidth={1.85} />
                    </button>
                    <button
                      type="button"
                      title={t("player.zoomOut")}
                      onClick={() => {
                        zoom(2.0);
                      }}
                      className="el-group-btn"
                    >
                      <ZoomOut className="h-3.5 w-3.5" strokeWidth={1.85} />
                    </button>
                    <button
                      type="button"
                      title={t("player.zoomReset")}
                      onClick={() => {
                        setDetailOverride(null);
                        setFollow(true);
                        setViewRange({ startMs: 0, endMs: duration });
                      }}
                      className="el-group-btn"
                    >
                      <Maximize2 className="h-3.5 w-3.5" strokeWidth={1.85} />
                    </button>
                  </div>
                  {waveformLayout !== "zoomOnly" && (
                    <button type="button" aria-pressed={follow} data-active={follow}
                      className="el-group-btn" onClick={() => { setFollow(!follow); }}>
                      {t("player.follow")}
                    </button>
                  )}
                  <div className="el-group" title="切换波形区视图 (Alt+W)">
                    {(
                      [
                        ["dual", "双波形"],
                        ["zoomOnly", "专注单句"],
                        ["textFocus", "大字精读"],
                        ["article", "全文联动"],
                      ] as const
                    ).map(([modeKey, label]) => (
                      <button
                        key={modeKey}
                        type="button"
                        data-active={waveformLayout === modeKey}
                        onClick={() => {
                          setWaveformLayout(modeKey);
                        }}
                        className="el-group-btn px-2 text-[11px]"
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                  <button
                    type="button"
                    title="遥控精简浮窗模式"
                    onClick={() => {
                      setRemoteMode((v) => !v);
                    }}
                    className={`el-btn el-btn-sm ${remoteMode ? "el-btn-primary" : ""}`}
                  >
                    遥控
                  </button>
                  <button
                    type="button"
                    title="沉浸式幻灯片模式 (Alt+S)"
                    onClick={() => {
                      setShowSlideMode(true);
                    }}
                    className="el-btn el-btn-sm el-btn-accent-soft"
                  >
                    <Presentation className="h-3.5 w-3.5" strokeWidth={1.85} />
                    幻灯片
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setShowWaveSettings((v) => !v);
                    }}
                    className={`el-btn el-btn-sm ${showWaveSettings ? "el-btn-primary" : ""}`}
                  >
                    <SlidersHorizontal className="h-3.5 w-3.5" strokeWidth={1.85} />
                    波形设置
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setLookupQuery((q) => (q === null ? "" : null));
                    }}
                    className="el-btn el-btn-sm"
                  >
                    <BookOpen className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("dict.toggle")}
                  </button>
                </div>
              </div>

              {showWaveSettings && (
                <div className="mb-3 grid gap-3 rounded-xl border border-zinc-700/80 bg-zinc-950/85 p-3 text-xs sm:grid-cols-2">
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="w-16 text-zinc-400">宽度密度</span>
                      <div className="el-group">
                        {(
                          [
                            ["紧缩", 60_000],
                            ["适中", 25_000],
                            ["宽松", 10_000],
                            ["全文", 0],
                          ] as const
                        ).map(([lbl, spanMs]) => (
                          <button
                            key={lbl}
                            type="button"
                            onClick={() => {
                              const setRange = waveformLayout === "zoomOnly" ? setDetailOverride : setViewRange;
                              const totalDur = duration;
                              if (spanMs === 0 || spanMs >= totalDur) {
                                setRange({ startMs: 0, endMs: totalDur });
                              } else {
                                const anchor = playheadMsRef.current;
                                const nextStart = Math.max(
                                  0,
                                  Math.min(totalDur - spanMs, anchor - spanMs * 0.15),
                                );
                                setRange({ startMs: nextStart, endMs: nextStart + spanMs });
                              }
                            }}
                            className="el-group-btn px-2 text-[11px]"
                          >
                            {lbl}
                          </button>
                        ))}
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="w-16 text-zinc-400">波形样式</span>
                      <div className="el-group">
                        {(
                          [
                            ["envelope", "包络"],
                            ["line", "线形"],
                            ["bars", "竖线"],
                          ] as const
                        ).map(([st, lbl]) => (
                          <button
                            key={st}
                            type="button"
                            data-active={waveStyle === st}
                            onClick={() => {
                              setWaveStyle(st);
                            }}
                            className="el-group-btn px-2 text-[11px]"
                          >
                            {lbl}
                          </button>
                        ))}
                      </div>
                    </div>
                    {([
                      [t("player.mainHeight"), waveHeightPx, setWaveHeightPx, 120],
                      [t("player.detailHeight"), detailHeight, setDetailHeight, 140],
                    ] as const).map(([label, height, resize, initial]) => (
                      <label key={label} className="flex items-center gap-2">
                        <span className="text-zinc-400">{label} {height}px</span>
                        <input type="range" min={80} max={280} step={10} value={height}
                          onChange={e => { resize(Number(e.target.value)); }} className="w-28" />
                        <button type="button" onClick={() => { resize(initial); }} className="el-btn el-btn-sm">
                          {t("player.defaultHeight")}
                        </button>
                      </label>
                    ))}
                  </div>
                  <div className="flex flex-col gap-2 border-t border-zinc-800 pt-2 sm:border-l sm:border-t-0 sm:pl-3 sm:pt-0">
                    <div className="flex items-center gap-2">
                      <span className="w-16 text-zinc-400">断句标记</span>
                      <div className="el-group">
                        <button
                          type="button"
                          data-active={showSegmentBounds}
                          onClick={() => {
                            setShowSegmentBounds(true);
                          }}
                          className="el-group-btn px-2 text-[11px]"
                        >
                          显示
                        </button>
                        <button
                          type="button"
                          data-active={!showSegmentBounds}
                          onClick={() => {
                            setShowSegmentBounds(false);
                          }}
                          className="el-group-btn px-2 text-[11px]"
                        >
                          隐藏（盲听）
                        </button>
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="w-16 text-zinc-400">断点批量</span>
                      <select
                        value={batchStepMs}
                        onChange={(e) => {
                          setBatchStepMs(Number(e.target.value));
                        }}
                        className="h-7 px-2 text-[11px]"
                      >
                        <option value={50}>0.05s</option>
                        <option value={100}>0.10s</option>
                        <option value={200}>0.20s</option>
                        <option value={500}>0.50s</option>
                      </select>
                      <button
                        type="button"
                        onClick={() => {
                          void commands
                            .shiftAllSegments(-batchStepMs)
                            .then(updateSegments)
                            .catch((err: unknown) => {
                              setErrorMsg(formatIpcError(err));
                            });
                        }}
                        className="el-btn el-btn-sm"
                      >
                        批量左移
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          void commands
                            .shiftAllSegments(batchStepMs)
                            .then(updateSegments)
                            .catch((err: unknown) => {
                              setErrorMsg(formatIpcError(err));
                            });
                        }}
                        className="el-btn el-btn-sm"
                      >
                        批量右移
                      </button>
                    </div>
                  </div>
                </div>
              )}

              {menu && (
                <SegmentMenu at={menu} segments={workspace.segments} onClose={() => { setMenu(null); }}
                  onEdit={index => { navigateEditor(index, "text"); }} onSplit={handleSplitRequest}
                  onMerge={editMarker} onMark={seg => { edit(commands.setSegmentSelected(seg.id, !seg.selected)); }}
                  onPlay={(ms, index) => { void commands.clickWaveform(ms, "left", false, index)
                    .then(applyPlayback).catch(reportEditError); }} />
              )}
              {waveformLayout !== "zoomOnly" && (
                <WaveformCanvas
                  mediaHash={workspace.quickHash}
                  sampleRate={workspace.sampleRate}
                  durationMs={workspace.durationMs ?? 0}
                  viewStartMs={viewRange.startMs}
                  viewEndMs={viewRange.endMs}
                  segments={waveformSegments} pauses={pauses} onEditMenu={openMenu}
                  activeRegion={region}
                  isMac={isMac}
                  onMarkerEdit={editMarker}
                  {...(audition ? { onAudition: previewBoundary } : {})}
                  onNavigate={navigate}
                  playheadMsRef={playheadMsRef}
                  isPlaying={playback?.isPlaying ?? false}
                  playbackRate={playback?.rate ?? 1}
                  heightPx={waveHeightPx}
                  waveStyle={waveStyle}
                  showSegmentBounds={showSegmentBounds}
                  onSegmentClick={handleSegmentClick}
                  onRegionDrag={handleRegionDrag}
                  onSplitRequest={handleSplitRequest}
                  onBoundaryDrag={handleBoundaryDrag}
                />
              )}
              <div className="mt-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-400">
                <span>
                  {t("player.waveHint")} · {t("review.gestures")}
                </span>
                {region && (["fromMs", "toMs"] as const).map(edge => (
                  <button key={edge} type="button" className="el-group-btn font-mono focus:ring-1 focus:ring-sky-400"
                    title={t("player.nudge")} aria-label={(edge === "fromMs" ? "A " : "B ") + timestamp(region[edge]) + " " + t("player.nudge")}
                    onClick={event => { event.currentTarget.focus(); }}
                    onKeyDown={event => {
                      if (event.key === "Tab") event.stopPropagation();
                      if (event.altKey || event.ctrlKey || event.metaKey ||
                        (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
                      event.preventDefault();
                      event.stopPropagation();
                      const delta = (event.key === "ArrowLeft" ? -1 : 1) * (event.shiftKey ? 100 : 10);
                      const next = nudge(region, edge, delta, duration);
                      if (next[edge] !== region[edge]) handleRegionDrag(next);
                    }}>
                    {edge === "fromMs" ? "A" : "B"} {timestamp(region[edge])}
                  </button>
                ))}
                {playback?.region !== null && playback?.region !== undefined && (
                  <button
                    type="button"
                    onClick={() => {
                      void commands
                        .clearRegion()
                        .then(applyPlayback)
                        .catch((err: unknown) => {
                          setErrorMsg(formatIpcError(err));
                        });
                    }}
                    className="rounded border border-emerald-700 bg-emerald-950/50 px-2 py-0.5 text-emerald-300 hover:bg-emerald-900/60"
                  >
                    {t("player.clearAB")}
                  </button>
                )}
              </div>

              {waveformLayout === "article" && (
                <div className="mt-3 max-h-72 overflow-y-auto rounded-xl border border-zinc-800 bg-zinc-950/80 p-4 text-sm leading-relaxed text-zinc-200">
                  <div className="mb-2 flex items-center justify-between text-xs text-zinc-400">
                    <span>全文精读联动（单击句子跳转复读 · 双击单词查词）</span>
                    <span>{workspace.segments.length} 句</span>
                  </div>
                  <p className="space-y-1">
                    {workspace.segments.map((seg, idx) => {
                      const isActive = seg.id === activeSegment?.id;
                      const txt = seg.text.trim();
                      if (txt.length === 0) return null;
                      return (
                        <span
                          key={seg.id}
                          onClick={() => {
                            void commands
                              .clickWaveform(seg.startMs ?? 0, "left", false, idx)
                              .then(applyPlayback)
                              .catch(reportEditError);
                          }}
                          onDoubleClick={() => {
                            const sel = window.getSelection()?.toString().trim() ?? "";
                            const clean = sel.replace(/^[^a-zA-Z0-9']+|[^a-zA-Z0-9']+$/g, "");
                            if (clean.length > 0) setLookupQuery(clean);
                          }}
                          className={`mr-1.5 inline cursor-pointer rounded px-1 py-0.5 transition ${
                            isActive
                              ? "bg-sky-600/35 font-medium text-white ring-1 ring-sky-500/60"
                              : "hover:bg-zinc-800/80"
                          }`}
                        >
                          {txt}
                        </span>
                      );
                    })}
                  </p>
                </div>
              )}

              {waveformLayout === "textFocus" && activeSegment !== null && (
                <div className="mt-3 rounded-xl border border-sky-800/50 bg-sky-950/25 px-4 py-3 text-base leading-relaxed text-zinc-100">
                  {blindPass && revealedSegId !== activeSegment.id ? (
                    <button
                      type="button"
                      onClick={() => {
                        setRevealedSegId(activeSegment.id);
                      }}
                      className="text-xs text-sky-400 hover:underline"
                    >
                      [盲听模式已隐藏原文 · 点击临时揭示当前句]
                    </button>
                  ) : displayText(activeSegment).length > 0 ? (
                    displayText(activeSegment)
                  ) : (
                    t("player.noText")
                  )}
                </div>
              )}

              {(waveformLayout === "dual" || waveformLayout === "zoomOnly") &&
                activeSegment !== null && (
                  <div className="mt-3 border-t border-zinc-800 pt-2.5">
                    <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-xs">
                      <span className="font-medium text-sky-300">
                        当前句放大 · {formatMs(activeSegment.startMs ?? 0)} –{" "}
                        {formatMs(activeSegment.endMs ?? 0)}
                      </span>
                      {detailOverride && (
                        <button type="button" className="el-group-btn" onClick={() => { setDetailOverride(null); }}>
                          {t("player.zoomReset")}
                        </button>
                      )}
                      <span className="truncate text-zinc-300">
                        {blindPass && revealedSegId !== activeSegment.id
                          ? "[盲听中 · 原文已隐藏]"
                          : displayText(activeSegment).length > 0
                            ? displayText(activeSegment)
                            : t("player.noText")}
                      </span>
                    </div>
                    <WaveformCanvas
                      mediaHash={workspace.quickHash}
                      sampleRate={workspace.sampleRate}
                      durationMs={workspace.durationMs ?? 0}
                      viewStartMs={detail.startMs}
                      viewEndMs={detail.endMs}
                      segments={waveformSegments} pauses={pauses} onEditMenu={openMenu}
                      activeRegion={region}
                      detail
                      isMac={isMac}
                      {...(audition ? { onAudition: previewBoundary } : {})}
                      onNavigate={navigateDetail}
                      playheadMsRef={playheadMsRef}
                      isPlaying={playback?.isPlaying ?? false}
                      playbackRate={playback?.rate ?? 1}
                      heightPx={detailHeight}
                      waveStyle={waveStyle}
                      showSegmentBounds={showSegmentBounds}
                      onSegmentClick={handleSegmentClick}
                      onRegionDrag={handleRegionDrag}
                      onSplitRequest={handleSplitRequest}
                      onBoundaryDrag={handleBoundaryDrag}
                    />
                  </div>
                )}
            </section>

            <section className="flex flex-wrap items-center gap-3 rounded-xl border border-zinc-800 bg-zinc-900/70 px-4 py-3 text-sm shadow-sm">
              <button
                type="button"
                title={t("player.playPause")}
                onClick={() => {
                  void runRepeatAction("transport.toggle");
                }}
                className="el-btn el-btn-play"
              >
                {(playback?.isPlaying || playback?.phase === "waitingPause") ? (
                  <Pause className="h-4 w-4 fill-current" strokeWidth={2} />
                ) : (
                  <Play className="h-4 w-4 fill-current" strokeWidth={2} />
                )}
                {(playback?.isPlaying || playback?.phase === "waitingPause") ? t("player.pause") : t("player.play")}
              </button>

              <div className="el-group">
                <button
                  type="button"
                  title={t("player.fileStart")}
                  onClick={() => {
                    const firstStart = workspace.segments[0]?.startMs ?? 0;
                    void commands
                      .clickWaveform(firstStart, "left", false, workspace.segments.length > 0 ? 0 : null)
                      .then(applyPlayback);
                    setViewRange((prev) => {
                      const span = prev.endMs - prev.startMs;
                      return { startMs: 0, endMs: Math.min(workspace.durationMs ?? span, span) };
                    });
                  }}
                  className="el-group-btn"
                >
                  <ChevronsLeft className="h-3.5 w-3.5" strokeWidth={1.85} />
                  开头
                </button>
                <button
                  type="button"
                  title={t("player.prevSegment")}
                  onClick={() => {
                    void runRepeatAction("segment.prev");
                  }}
                  className="el-group-btn"
                >
                  <SkipBack className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {t("player.prevSegment")}
                </button>
                <button
                  type="button"
                  title={t("player.regionStart")}
                  onClick={() => {
                    void runRepeatAction("seek.regionStart");
                  }}
                  className="el-group-btn"
                >
                  <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {t("player.regionStart")}
                </button>
                <button
                  type="button"
                  title={t("player.nextSegment")}
                  onClick={() => {
                    void runRepeatAction("segment.next");
                  }}
                  className="el-group-btn"
                >
                  {t("player.nextSegment")}
                  <SkipForward className="h-3.5 w-3.5" strokeWidth={1.85} />
                </button>
              </div>

              {playback !== null && (
                <RepeatControls key={workspace.quickHash}
                  playback={playback}
                  onChange={applyPlayback}
                  onError={(err) => { setErrorMsg(formatIpcError(err)); }}
                />
              )}

              <label className="flex items-center gap-2 rounded-lg border border-zinc-800/80 bg-zinc-950/40 px-2.5 py-1 text-xs text-zinc-300">
                <Gauge className="h-3.5 w-3.5 text-sky-400" strokeWidth={1.85} />
                <span className="w-11 font-mono tabular-nums">
                  {(playback?.rate ?? 1).toFixed(2)}x
                </span>
                <input
                  type="range"
                  min={0.3}
                  max={3.0}
                  step={0.05}
                  value={playback?.rate ?? 1}
                  className="w-24"
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    void commands.setPlaybackRate(val).then((r) => {
                      if (r !== null) setPlayback((p) => (p ? { ...p, rate: r } : p));
                    });
                  }}
                />
              </label>

              <label className="flex items-center gap-2 rounded-lg border border-zinc-800/80 bg-zinc-950/40 px-2.5 py-1 text-xs text-zinc-300">
                <Volume2 className="h-3.5 w-3.5 text-emerald-400" strokeWidth={1.85} />
                <span className="w-10 font-mono tabular-nums">
                  {Math.round((playback?.volume ?? 1) * 100)}%
                </span>
                <input
                  type="range"
                  min={0}
                  max={2}
                  step={0.05}
                  value={playback?.volume ?? 1}
                  className="w-20"
                  onChange={(e) => {
                    const val = Number(e.target.value);
                    void commands.setPlaybackVolume(val).then((v) => {
                      if (v !== null) setPlayback((p) => (p ? { ...p, volume: v } : p));
                    });
                  }}
                />
              </label>
            </section>

            <section className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-zinc-800 bg-zinc-900/50 px-4 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-2">
                <div className="el-group">
                  <button
                    type="button"
                    onClick={() => {
                      edit(commands.splitSegmentAt(playheadMsRef.current));
                    }}
                    className="el-group-btn"
                  >
                    <Scissors className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.splitAtPlayhead")}
                  </button>
                  <button type="button" className="el-group-btn" disabled={!activeSegmentId}
                    onClick={() => { if (activeSegmentId) editMarker("mergePrev", activeSegmentId); }}>
                    <GitMerge className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.mergePrev")}
                  </button>
                  <button
                    type="button"
                    disabled={activeSegmentId === null}
                    onClick={() => {
                      if (activeSegmentId !== null) {
                        editMarker("mergeNext", activeSegmentId);
                      }
                    }}
                    className="el-group-btn"
                  >
                    <GitMerge className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.mergeNext")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      edit(commands.undoSegmentEdit());
                    }}
                    className="el-group-btn"
                  >
                    <Undo2 className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.undo")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      edit(commands.redoSegmentEdit());
                    }}
                    className="el-group-btn"
                  >
                    <Redo2 className="h-3.5 w-3.5" strokeWidth={1.85} />
                    {t("player.redo")}
                  </button>
                </div>
                <label className="flex items-center gap-1.5" title={t("player.editHint")}>
                  <input type="checkbox" checked={audition} onChange={event => {
                    void commands.boundaryAudition(event.target.checked).then(setAudition).catch(reportEditError);
                  }} />
                  {t("player.audition")}
                </label>

                <button
                  type="button"
                  disabled={activeSegment === null}
                  onClick={() => {
                    if (activeSegment !== null) {
                      void commands.starHardSentence(activeSegment.id, activeSegment.text, "manual");
                    }
                  }}
                  className="el-btn el-btn-sm el-btn-amber"
                >
                  <Star className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {t("player.starSentence")}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setShowSegPanel((v) => !v);
                  }}
                  className={`el-btn el-btn-sm ${showSegPanel ? "el-btn-primary" : "el-btn-accent-soft"}`}
                >
                  <SlidersHorizontal className="h-3.5 w-3.5" strokeWidth={1.85} />
                  {t("segmentPanel.toggle")}
                </button>
                <button
                  type="button"
                  disabled={transcribing}
                  onClick={() => {
                    setTranscribing(true);
                    setAsrProgress(null);
                    setErrorMsg(null);
                    void commands
                      .transcribeMedia(null)
                      .then((segs) => {
                        updateSegments(segs);
                        void commands.pollPlayback().then((snap) => {
                          if (snap !== null) applyPlayback(snap);
                        });
                      })
                      .catch((err: unknown) => {
                        setErrorMsg(formatIpcError(err));
                      })
                      .finally(() => {
                        setTranscribing(false);
                      });
                  }}
                  className="el-btn el-btn-sm"
                >
                  <Sparkles className="h-3.5 w-3.5 text-emerald-400" strokeWidth={1.85} />
                  {transcribing ? t("player.transcribing") : t("player.transcribeSync")}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setShowAlignPanel((v) => !v);
                  }}
                  className="el-btn el-btn-sm"
                >
                  <AlignLeft className="h-3.5 w-3.5 text-violet-400" strokeWidth={1.85} />
                  {t("player.alignToggle")}
                </button>
              </div>

              <div className="flex items-center gap-1">
                <span className="mr-1 text-zinc-500">{t("player.bookmarks")}:</span>
                {[1, 2, 3, 4, 5].map((slot) => {
                  const saved = bookmarks.some((b) => b.slot === slot);
                  return (
                    <button
                      key={slot}
                      type="button"
                      onClick={() => {
                        void commands
                          .toggleBookmark(slot, playheadMsRef.current)
                          .then(setBookmarks);
                      }}
                      className={`h-6 w-6 rounded-full border text-[11px] font-semibold transition ${
                        saved
                          ? "border-emerald-500/70 bg-emerald-500/20 text-emerald-300 shadow-[0_0_8px_rgba(16,185,129,0.25)]"
                          : "border-zinc-700/80 bg-zinc-900/60 text-zinc-400 hover:border-zinc-500 hover:text-zinc-200"
                      }`}
                    >
                      {slot}
                    </button>
                  );
                })}
              </div>
            </section>

            {showSegPanel && (
              <section className="flex flex-col gap-3 rounded-lg border border-sky-900/60 bg-zinc-900/80 p-4 text-xs">
                <div className="flex flex-wrap items-center gap-4">
                  <label className="flex items-center gap-2">
                    <span>
                      {t("segmentPanel.sentenceLength")}:{" "}
                      <strong className="text-sky-300">
                        {(t("segmentPanel.lengthLabels", { returnObjects: true }) as string[])[segLengthLevel - 1] ?? "标准"}
                      </strong>
                    </span>
                    <input
                      type="range"
                      min={1}
                      max={5}
                      step={1}
                      value={segLengthLevel}
                      onChange={(e) => {
                        const lvl = Number(e.target.value);
                        setSegLengthLevel(lvl);
                        const map: Record<number, [number, number]> = {
                          1: [180, 500],
                          2: [280, 800],
                          3: [400, 1200],
                          4: [550, 2000],
                          5: [750, 3200],
                        };
                        const [pause, seg] = map[lvl] ?? [400, 1200];
                        setMinPauseMs(pause);
                        setMinSegmentMs(seg);
                      }}
                    />
                  </label>
                  <label className="flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={noisyMode}
                      onChange={(e) => {
                        const noisy = e.target.checked;
                        setNoisyMode(noisy);
                        setNoiseThreshold(noisy ? 5000 : 2000);
                        setAllowedBursts(noisy ? 6 : 2);
                      }}
                    />
                    <span>{t("segmentPanel.noisyRecording")}</span>
                  </label>
                  <button
                    type="button"
                    onClick={() => {
                      setShowSegAdvanced((v) => !v);
                    }}
                    className="rounded border border-zinc-700 px-2.5 py-1 text-zinc-300 hover:bg-zinc-800"
                  >
                    {t("segmentPanel.advanced")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void commands
                        .previewAutoSegment(
                          noiseThreshold,
                          minPauseMs,
                          minSegmentMs,
                          allowedBursts,
                          trimSilence,
                        )
                        .then((res) => {
                          setPreviewCount(res.length);
                        });
                    }}
                    className="rounded border border-zinc-700 px-3 py-1.5 hover:bg-zinc-800"
                  >
                    {t("segmentPanel.preview")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void commands
                        .applyAutoSegment(
                          noiseThreshold,
                          minPauseMs,
                          minSegmentMs,
                          allowedBursts,
                          trimSilence,
                        )
                        .then(updateSegments);
                    }}
                    className="rounded bg-sky-600 px-3 py-1.5 font-medium text-white hover:bg-sky-500"
                  >
                    {t("segmentPanel.apply")}
                  </button>
                  {previewCount !== null && (
                    <span className="text-sky-300">
                      {t("segmentPanel.previewResult", { count: previewCount })}
                    </span>
                  )}
                </div>

                {showSegAdvanced && (
                  <div className="flex flex-wrap items-center gap-4 border-t border-zinc-800 pt-3">
                    <label className="flex flex-col gap-1">
                      <span>
                        {t("segmentPanel.noiseThreshold")}: {noiseThreshold}
                      </span>
                      <input
                        type="range"
                        min={500}
                        max={15000}
                        step={100}
                        value={noiseThreshold}
                        onChange={(e) => {
                          setNoiseThreshold(Number(e.target.value));
                        }}
                      />
                    </label>
                    <label className="flex flex-col gap-1">
                      <span>
                        {t("segmentPanel.minPauseMs")}: {minPauseMs}
                      </span>
                      <input
                        type="range"
                        min={50}
                        max={3000}
                        step={50}
                        value={minPauseMs}
                        onChange={(e) => {
                          setMinPauseMs(Number(e.target.value));
                        }}
                      />
                    </label>
                    <label className="flex flex-col gap-1">
                      <span>
                        {t("segmentPanel.minSegmentMs")}: {minSegmentMs}
                      </span>
                      <input
                        type="range"
                        min={200}
                        max={10000}
                        step={100}
                        value={minSegmentMs}
                        onChange={(e) => {
                          setMinSegmentMs(Number(e.target.value));
                        }}
                      />
                    </label>
                    <label className="flex flex-col gap-1">
                      <span>
                        {t("segmentPanel.allowedBursts")}: {allowedBursts}
                      </span>
                      <input
                        type="range"
                        min={0}
                        max={10}
                        step={1}
                        value={allowedBursts}
                        onChange={(e) => {
                          setAllowedBursts(Number(e.target.value));
                        }}
                      />
                    </label>
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={trimSilence}
                        onChange={(e) => {
                          setTrimSilence(e.target.checked);
                        }}
                      />
                      <span>{t("segmentPanel.trimSilence")}</span>
                    </label>
                  </div>
                )}
              </section>
            )}

            {showAlignPanel && (
              <section className="flex flex-col gap-3 rounded-lg border border-violet-800/70 bg-zinc-900/70 p-4 text-xs">
                <span className="font-semibold text-violet-300">{t("player.alignTitle")}</span>
                <textarea
                  rows={4}
                  value={alignText}
                  onChange={(e) => {
                    setAlignText(e.target.value);
                  }}
                  placeholder={t("player.alignPlaceholder")}
                  className="w-full rounded border border-zinc-700 bg-zinc-950 p-2.5 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-violet-500 focus:outline-none"
                />
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={alignText.trim().length === 0}
                    onClick={() => {
                      setErrorMsg(null);
                      void commands
                        .alignTranscript(alignText)
                        .then((segs) => {
                          updateSegments(segs);
                          setShowAlignPanel(false);
                          void commands.pollPlayback().then((snap) => {
                            if (snap !== null) applyPlayback(snap);
                          });
                        })
                        .catch((err: unknown) => {
                          setErrorMsg(formatIpcError(err));
                        });
                    }}
                    className="rounded bg-violet-600 px-3 py-1.5 font-medium text-white hover:bg-violet-500 disabled:opacity-40"
                  >
                    {t("player.alignApply")}
                  </button>
                </div>
              </section>
            )}

            <section className="flex-1 rounded-lg border border-zinc-800 bg-zinc-900/50 p-3">
              <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
                  {t("player.segmentsHeading")} ({workspace.segments.length}) ·{" "}
                  <span className="text-sky-400">
                    {t("player.markedCount", {
                      marked: workspace.segments.filter((s) => s.selected).length,
                      total: workspace.segments.length,
                    })}
                  </span>
                </h2>
                <div className="flex flex-wrap items-center gap-1.5 text-xs">
                  <button type="button" className="el-btn el-btn-sm" onClick={() => { setSearchMode("find"); }}>
                    {t("search.title")}
                  </button>
                  <button type="button" className="el-btn el-btn-sm" onClick={nextIssue}
                    disabled={issues.size === 0} title={t("review.criteria", {ms: minSegmentMs})}>
                    {t("review.next", {count: issues.size})}
                  </button>
                  <div className="el-group">
                    {(
                      [
                        ["all", "显原文"],
                        ["activeOnly", "仅当前句"],
                        ["blind", "盲听隐藏"],
                      ] as const
                    ).map(([rm, lbl]) => (
                      <button
                        key={rm}
                        type="button"
                        data-active={textRevealMode === rm}
                        onClick={() => {
                          setTextRevealMode(rm);
                          setRevealedSegId(null);
                        }}
                        className="el-group-btn px-2 text-[11px]"
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      void commands.setAllSegmentsSelected(true).then(updateSegments).catch((err: unknown) => {
                        setErrorMsg(formatIpcError(err));
                      });
                    }}
                    className="rounded border border-zinc-700 px-2 py-0.5 text-zinc-300 hover:bg-zinc-800"
                  >
                    {t("player.selectAll")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      void commands.setAllSegmentsSelected(false).then(updateSegments).catch((err: unknown) => {
                        setErrorMsg(formatIpcError(err));
                      });
                    }}
                    className="rounded border border-zinc-700 px-2 py-0.5 text-zinc-300 hover:bg-zinc-800"
                  >
                    {t("player.selectNone")}
                  </button>
                </div>
              </div>
              {searchMode && (
                <SubtitleSearch segments={workspace.segments} replace={searchMode === "replace"}
                  onUpdate={updateSegments} onClose={() => { setSearchMode(null); }} locate={locateSegment} />
              )}
              {editor && editing && (
                <SubtitleEditor key={editing.id} segment={editing} index={editor.index}
                  count={workspace.segments.length} column={editor.column} onUpdate={updateSegments}
                  onNavigate={navigateEditor}
                  onPlay={() => {
                    void commands.clickWaveform(editing.startMs ?? 0, "left", false, editor.index)
                      .then(applyPlayback).catch(reportEditError);
                  }} />
              )}
              <ul ref={subtitleList} className="flex max-h-80 flex-col gap-1 overflow-y-auto">
                {workspace.segments.map((seg, idx) => {
                  const isActive = seg.id === activeSegmentId;
                  return (
                    <li key={seg.id} ref={isActive ? activeRow : null}
                      className={`group flex items-center gap-2 rounded-md ${!follow && reviewId === seg.id ? "ring-1 ring-inset ring-sky-500" : ""}`}>
                      <input
                        type="checkbox"
                        checked={seg.selected}
                        aria-label={`mark-${seg.id}`}
                        title="勾选/取消标记该句段（右键波形也可切换）"
                        onChange={(e) => {
                          void commands
                            .setSegmentSelected(seg.id, e.target.checked)
                            .then(updateSegments)
                            .catch((err: unknown) => {
                              setErrorMsg(formatIpcError(err));
                            });
                        }}
                        className="h-3.5 w-3.5 shrink-0 accent-sky-500"
                      />
                      <button
                        type="button"
                        title={t("subtitleEditor.open")}
                        onDoubleClick={() => {
                          window.clearTimeout(subtitleClick.current);
                          navigateEditor(idx, subtitleView === "translationOnly" ? "translation" : "text");
                        }}
                        onClick={event => {
                          deferSubtitleClick(event.detail, () => {
                            void commands.clickWaveform(seg.startMs, "left", isActive, idx)
                              .then(applyPlayback).catch(reportEditError);
                          });
                        }}
                        className={`flex flex-1 items-baseline gap-3 rounded px-3 py-2 text-left text-sm transition ${
                          isActive
                            ? "border border-sky-700 bg-sky-950/60 text-sky-100"
                            : seg.selected
                              ? "text-zinc-300 hover:bg-zinc-800/70"
                              : "text-zinc-500 line-through/30 hover:bg-zinc-800/40"
                        }`}
                      >
                        <span className="shrink-0 font-mono text-xs text-zinc-400">
                          {formatMs(seg.startMs ?? 0)} – {formatMs(seg.endMs ?? 0)}
                          {issues.has(seg.id) && (
                            <span title={t("review.criteria", {ms: minSegmentMs})}
                              className={`ml-2 rounded px-1.5 py-0.5 ${issues.get(seg.id) === "short"
                                ? "bg-amber-500/15 text-amber-500" : "bg-purple-500/15 text-purple-400"}`}>
                              {t(issues.get(seg.id) === "short" ? "review.short" : "review.long")}
                            </span>
                          )}
                        </span>
                        <span className="flex-1">
                          {(blindPass && revealedSegId !== seg.id) ||
                          (subtitleView === "default" && textRevealMode === "activeOnly" && !isActive && revealedSegId !== seg.id) ? (
                            <span
                              onClick={(e) => {
                                e.stopPropagation();
                                setRevealedSegId(seg.id);
                              }}
                              className="cursor-pointer rounded bg-zinc-800/80 px-2 py-0.5 text-xs text-zinc-400 hover:text-sky-300"
                            >
                              ••• 点击揭示原文
                            </span>
                          ) : displayText(seg).length > 0 ? (
                            displayText(seg).split(/(\s+)/).map((part, pIdx) => {
                              const cleaned = part.replaceAll(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "");
                              if (cleaned.length === 0) {
                                return <span key={`${seg.id}-p-${String(pIdx)}`}>{part}</span>;
                              }
                              return (
                                <span
                                  key={`${seg.id}-p-${String(pIdx)}`}
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    deferSubtitleClick(e.detail, () => { setLookupQuery(cleaned); });
                                  }}
                                  className="cursor-pointer rounded px-0.5 hover:bg-sky-500/30 hover:text-sky-200"
                                >
                                  {part}
                                </span>
                              );
                            })
                          ) : (
                            t("player.noText")
                          )}
                        </span>
                      </button>
                      <div className="flex shrink-0 items-center gap-1 opacity-0 transition group-hover:opacity-100 focus-within:opacity-100">
                        <button type="button" aria-label={t("subtitleEditor.title")} title={t("subtitleEditor.open")}
                          className="el-btn el-btn-sm" onClick={() => { navigateEditor(idx, "text"); }}>
                          <PenLine size={13} />
                        </button>
                        <button
                          type="button"
                          title="从句段中点切分"
                          onClick={() => {
                            const mid = Math.round(((seg.startMs ?? 0) + (seg.endMs ?? 0)) / 2);
                            edit(commands.splitSegmentAt(mid));
                          }}
                          className="rounded border border-zinc-700 px-1.5 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-800"
                        >
                          切分
                        </button>
                        {idx < workspace.segments.length - 1 && (
                          <button
                            type="button"
                            title="合并下一句"
                            onClick={() => {
                              editMarker("mergeNext", seg.id);
                            }}
                            className="rounded border border-zinc-700 px-1.5 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-800"
                          >
                            合并
                          </button>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          </>
        ))}

      {activeTab !== "home" && <footer className="mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-zinc-800 pt-3 text-[11px] text-zinc-400">
        <div className="flex items-center gap-3">
          <span>
            {workspace !== null && workspace.segments.length > 0
              ? `第 ${String(Math.max(1, workspace.segments.findIndex((s) => s.id === activeSegmentId) + 1))} / ${String(workspace.segments.length)} 句`
              : "未加载媒体"}
          </span>
          {playback !== null && (
            <span className="rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-zinc-300">
              {t("player.modes." + playback.repeatMode)}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <span>{t("player.keyHint")}</span>
          <button
            type="button"
            onClick={() => {
              setShowShortcuts(true);
            }}
            className="text-sky-400 hover:underline"
          >
            ? 快捷键速查
          </button>
        </div>
      </footer>}

      {showSlideMode && workspace !== null && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="幻灯片精听模式"
          className="fixed inset-0 z-50 flex flex-col justify-between bg-zinc-950/95 p-6 backdrop-blur-md"
        >
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-800/80 pb-3 text-xs text-zinc-400">
            <div className="flex items-center gap-3">
              <span className="font-semibold text-zinc-100">{workspace.title}</span>
              <span className="rounded-full border border-sky-700/60 bg-sky-950/60 px-2.5 py-0.5 font-mono text-sky-300">
                第{" "}
                {String(
                  Math.max(1, workspace.segments.findIndex((s) => s.id === activeSegmentId) + 1),
                )}{" "}
                / {String(workspace.segments.length)} 句
              </span>
            </div>
            <div className="flex items-center gap-2">
              <div className="el-group">
                <button
                  type="button"
                  data-active={textRevealMode !== "blind"}
                  onClick={() => {
                    setTextRevealMode("all");
                  }}
                  className="el-group-btn px-2.5 text-[11px]"
                >
                  显原文
                </button>
                <button
                  type="button"
                  data-active={textRevealMode === "blind"}
                  onClick={() => {
                    setTextRevealMode("blind");
                    setRevealedSegId(null);
                  }}
                  className="el-group-btn px-2.5 text-[11px]"
                >
                  盲听隐藏
                </button>
              </div>
              <button
                type="button"
                onClick={() => {
                  setShowSlideMode(false);
                }}
                className="el-btn el-btn-sm"
              >
                Esc 退出幻灯片
              </button>
            </div>
          </div>

          <div className="mx-auto flex max-w-4xl flex-1 flex-col items-center justify-center gap-6 px-4 text-center">
            {activeSegment === null ? (
              <p className="text-lg text-zinc-500">{t("player.noText")}</p>
            ) : blindPass && revealedSegId !== activeSegment.id ? (
              <button
                type="button"
                onClick={() => {
                  setRevealedSegId(activeSegment.id);
                }}
                className="el-btn el-btn-accent-soft h-11 px-6 text-sm"
              >
                盲听模式已隐藏原文 · 点击临时揭示当前句
              </button>
            ) : (
              <>
                <p className="text-2xl font-medium leading-relaxed tracking-tight text-zinc-50 sm:text-4xl">
                  {subtitleView === "translationOnly" ? displayText(activeSegment) : activeSegment.text.length > 0
                    ? activeSegment.text.split(/(\s+)/).map((part, pIdx) => {
                        const cleaned = part.replaceAll(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "");
                        if (cleaned.length === 0) {
                          return <span key={`slide-p-${String(pIdx)}`}>{part}</span>;
                        }
                        return (
                          <span
                            key={`slide-p-${String(pIdx)}`}
                            onClick={() => {
                              setLookupQuery(cleaned);
                            }}
                            className="cursor-pointer rounded px-1 transition hover:bg-sky-500/30 hover:text-sky-200"
                          >
                            {part}
                          </span>
                        );
                      })
                    : t("player.noText")}
                </p>
                {subtitleView !== "translationOnly" && activeSegment.translation.length > 0 && (
                  <p className="max-w-3xl text-base leading-relaxed text-zinc-400 sm:text-xl">
                    {activeSegment.translation}
                  </p>
                )}
              </>
            )}
          </div>

          <div className="mx-auto flex flex-wrap items-center justify-center gap-3 rounded-2xl border border-zinc-800 bg-zinc-900/90 px-5 py-3 shadow-2xl">
            <button
              type="button"
              title={t("player.fileStart")}
              onClick={() => {
                const firstStart = workspace.segments[0]?.startMs ?? 0;
                void commands
                  .clickWaveform(firstStart, "left", false, workspace.segments.length > 0 ? 0 : null)
                  .then(applyPlayback);
              }}
              className="el-btn el-btn-sm"
            >
              <ChevronsLeft className="h-3.5 w-3.5" strokeWidth={1.85} />
              开头
            </button>
            <button
              type="button"
              onClick={() => {
                void runRepeatAction("segment.prev");
              }}
              className="el-btn el-btn-sm"
            >
              <SkipBack className="h-3.5 w-3.5" strokeWidth={1.85} />
              {t("player.prevSegment")}
            </button>
            <button
              type="button"
              onClick={() => {
                void runRepeatAction("transport.toggle");
              }}
              className="el-btn el-btn-play"
            >
              {(playback?.isPlaying || playback?.phase === "waitingPause") ? (
                <Pause className="h-4 w-4 fill-current" strokeWidth={2} />
              ) : (
                <Play className="h-4 w-4 fill-current" strokeWidth={2} />
              )}
              {(playback?.isPlaying || playback?.phase === "waitingPause") ? t("player.pause") : t("player.play")}
            </button>
            <button
              type="button"
              onClick={() => {
                void runRepeatAction("seek.regionStart");
              }}
              className="el-btn el-btn-sm"
            >
              <RotateCcw className="h-3.5 w-3.5" strokeWidth={1.85} />
              {t("player.regionStart")}
            </button>
            <button
              type="button"
              onClick={() => {
                void runRepeatAction("segment.next");
              }}
              className="el-btn el-btn-sm"
            >
              {t("player.nextSegment")}
              <SkipForward className="h-3.5 w-3.5" strokeWidth={1.85} />
            </button>
          </div>
        </div>
      )}

      {showShortcuts && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="快捷键速查表"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => {
            setShowShortcuts(false);
          }}
        >
          <div
            className="max-h-[90vh] w-full max-w-lg overflow-y-auto rounded-xl border border-zinc-700 bg-zinc-900 p-5 text-sm shadow-2xl"
            onClick={(e) => {
              e.stopPropagation();
            }}
          >
            <div className="mb-3 flex items-center justify-between border-b border-zinc-800 pb-2">
              <h2 className="font-semibold text-zinc-100">快捷键与鼠标手势速查表</h2>
              <button
                type="button"
                onClick={() => {
                  setShowShortcuts(false);
                }}
                className="rounded px-2 py-0.5 text-xs text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
              >
                Esc 关闭
              </button>
            </div>
            <div className="grid gap-2 text-xs text-zinc-300">
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>播放 / 暂停</span>
                <kbd className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono">Tab</kbd>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>上一句 / 下一句</span>
                <kbd className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono">PgUp / PgDn</kbd>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>回到当前句首重听</span>
                <kbd className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono">Home</kbd>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>{t("player.modeLabel")}</span>
                <kbd>Alt+F</kbd>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>{t("player.rangeHint")}</span>
                <kbd>Esc / &#96;</kbd>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>波形图框选区间复读</span>
                <span className="text-sky-400">左键拖拽</span>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>切换句段标记（选中/跳过）</span>
                <span className="text-sky-400">右键点击句段</span>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>切分句段</span>
                <span className="text-sky-400">Shift + 点击波形</span>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>{t("review.menu")}</span>
                <span className="text-sky-400">{t("review.menuGesture")}</span>
              </div>
              <div className="flex justify-between border-b border-zinc-800/60 py-1">
                <span>{t("review.bypass")}</span>
                <kbd>{isMac ? "Option" : "Alt"}</kbd>
              </div>
              {bindings.filter(b => b.id.startsWith("subtitle.") && b.keys.length > 0).map(b => (
                <div key={b.id} className="flex justify-between border-b border-zinc-800/60 py-1">
                  <span>{t(b.id === "subtitle.find" ? "search.title" : "search.replace")}</span>
                  <kbd>{b.keys.map(key => formatKeyStroke(key, isMac)).join(" / ")}</kbd>
                </div>
              ))}
              <div className="flex justify-between py-1">
                <span>打开 / 关闭本速查表</span>
                <kbd className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono">?</kbd>
              </div>
            </div>
          </div>
        </div>
      )}
      {remoteMode && workspace !== null && (
        <aside
          aria-label="遥控模式浮窗"
          className="fixed right-5 bottom-5 z-50 flex items-center gap-1.5 rounded-full border border-sky-700/80 bg-zinc-950/95 px-3 py-2 text-xs text-zinc-100 shadow-2xl backdrop-blur"
        >
          <button
            type="button"
            title="上一句"
            onClick={() => {
              void runRepeatAction("segment.prev");
            }}
            className="rounded-full p-1.5 text-zinc-300 hover:bg-zinc-800"
          >
            <SkipBack className="h-4 w-4" />
          </button>
          <button
            type="button"
            title="播放 / 暂停"
            onClick={() => {
              void runRepeatAction("transport.toggle");
            }}
            className="rounded-full bg-sky-600 p-2 text-white hover:bg-sky-500"
          >
            {playback?.isPlaying ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 fill-current" />}
          </button>
          <button
            type="button"
            title="重听当前句"
            onClick={() => {
              void runRepeatAction("segment.replay");
            }}
            className="rounded-full p-1.5 text-zinc-300 hover:bg-zinc-800"
          >
            <RotateCcw className="h-4 w-4" />
          </button>
          <button
            type="button"
            title="下一句"
            onClick={() => {
              void runRepeatAction("segment.next");
            }}
            className="rounded-full p-1.5 text-zinc-300 hover:bg-zinc-800"
          >
            <SkipForward className="h-4 w-4" />
          </button>
          <button
            type="button"
            title="循环切换倍速 (0.75x / 1.0x / 1.25x)"
            onClick={() => {
              const cur = playback?.rate ?? 1;
              const next = cur < 0.9 ? 1.0 : cur < 1.15 ? 1.25 : 0.75;
              void commands.setPlaybackRate(next).then((r) => {
                setPlayback((p) => (p === null ? null : { ...p, rate: r ?? next }));
              });
            }}
            className="rounded-full border border-zinc-700 px-2 py-1 font-mono text-[11px] text-sky-300 hover:bg-zinc-800"
          >
            {(playback?.rate ?? 1).toFixed(2)}x
          </button>
          {activeSegment !== null && (
            <button
              type="button"
              title="收藏难句"
              onClick={() => {
                void commands.starHardSentence(activeSegment.id, activeSegment.text, "manual");
              }}
              className="rounded-full p-1.5 text-amber-400 hover:bg-zinc-800"
            >
              <Star className="h-4 w-4" />
            </button>
          )}
          <button
            type="button"
            title="关闭遥控"
            onClick={() => {
              setRemoteMode(false);
            }}
            className="ml-1 rounded-full px-1.5 py-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200"
          >
            ×
          </button>
        </aside>
      )}
    </main>
  );
}
