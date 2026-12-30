import { Maximize, Minimize, Pause, Play, RotateCcw, SkipBack, SkipForward, Star } from "lucide-react";
import { useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { commands, type PlaybackViewDto, type SegmentViewDto } from "../../bindings.js";

export function isVideoMedia(pathOrTitle: string): boolean {
  return /\.(mp4|webm|mov|mkv|avi|m4v)$/i.test(pathOrTitle.trim());
}

function elMediaUrl(quickHash: string): string {
  const path = `media/${encodeURIComponent(quickHash)}`;
  return typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent)
    ? `http://el.localhost/${path}` : `el://${path}`;
}

interface VideoStageProps {
  quickHash: string;
  title: string;
  playback: PlaybackViewDto | null;
  activeSegment: SegmentViewDto | null;
  onLookupWord: (word: string) => void;
  onTogglePlay: () => void;
  playhead?: RefObject<number>;
  blind?: boolean;
  revealed?: boolean;
  original?: boolean;
  translation?: boolean;
  onCaption?: (which: "original" | "translation" | "blind" | "reveal") => void;
  onAction?: (action: string) => void;
  onPractice?: (tab: "dictation" | "speaking") => void;
  onRate?: (rate: number) => void;
}

export function VideoStage({
  quickHash, title, playback, activeSegment: seg, onLookupWord, onTogglePlay,
  playhead, blind = false, revealed = false, original = true, translation = true,
  onCaption, onAction, onPractice, onRate,
}: VideoStageProps) {
  const { t } = useTranslation();
  const container = useRef<HTMLElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const [collapsed, setCollapsed] = useState(false);
  const [size, setSize] = useState(1);
  const [full, setFull] = useState(false);
  const [failed, setFailed] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState("");
  const src = elMediaUrl(quickHash);
  const pos = playback?.posMs ?? 0;
  const playing = playback?.isPlaying ?? false;
  const toolbarRate = playback?.rate ?? 1;
  const rate = playback?.effectiveRate ?? toolbarRate;
  const textView = playback?.textView ?? "default";
  const masked = blind || textView === "hideText";
  const hidden = masked && !revealed;
  const showText = original && !hidden && textView !== "translationOnly" && seg?.text.trim();
  const showTranslation = translation && !hidden && seg?.translation.trim();

  // PLY-080: React skips same-sentence snapshots. Read the audio clock directly.
  useEffect(() => {
    const v = video.current;
    if (!v || collapsed) return;
    const align = () => {
      if (v.readyState < 1 || v.seeking) return;
      const target = Math.max(0, playhead?.current ?? pos);
      if (Math.abs(v.currentTime * 1000 - target) > 80) v.currentTime = target / 1000;
    };
    const start = () => {
      v.playbackRate = rate;
      align();
      if (playing) void v.play().catch(() => { /* play may be interrupted by pause */ });
      else v.pause();
    };
    v.addEventListener("loadedmetadata", start);
    start();
    const timer = window.setInterval(align, 50);
    return () => {
      window.clearInterval(timer);
      v.removeEventListener("loadedmetadata", start);
    };
  }, [src, collapsed, playing, rate, pos, playhead]);

  useEffect(() => {
    const sync = () => { setFull(document.fullscreenElement === container.current); };
    const exit = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.fullscreenElement !== container.current) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      void document.exitFullscreen().catch(() => undefined);
    };
    document.addEventListener("fullscreenchange", sync);
    window.addEventListener("keydown", exit, true);
    return () => {
      document.removeEventListener("fullscreenchange", sync);
      window.removeEventListener("keydown", exit, true);
    };
  }, []);

  const leave = async () => {
    if (document.fullscreenElement === container.current) await document.exitFullscreen();
  };
  const fullscreen = async () => {
    try {
      setError("");
      if (full) await leave();
      else await container.current?.requestFullscreen();
    } catch { setError(t("video.fullError")); }
  };
  const button = "el-btn el-btn-sm";
  const caption = (which: "original" | "translation" | "blind", enabled: boolean) =>
    <button type="button" className="el-group-btn" aria-pressed={enabled} data-active={enabled}
      disabled={which === "blind" && !["default", "hideText"].includes(textView)}
      onClick={() => onCaption?.(which)}>{t(`video.${which}`)}</button>;
  const move = (id: string, label: string, icon: React.ReactNode) =>
    <button type="button" className={button} title={label} aria-label={label}
      onClick={() => onAction?.(id)}>{icon}</button>;

  return <section ref={container} className={`flex flex-col overflow-hidden rounded-lg border border-zinc-800 bg-zinc-950 ${full ? "h-screen w-screen" : ""}`}>
    <div className="flex flex-wrap items-center gap-2 px-3 py-2 text-xs text-zinc-300">
      <strong className="mr-auto max-w-52 truncate" title={title}>{title}</strong>
      <div className="el-group">
        {caption("original", original)}
        {caption("translation", translation)}
        {caption("blind", masked)}
      </div>
      <select className="rounded bg-zinc-800 px-2 py-1" aria-label={t("video.size")} value={size}
        onChange={e => { setSize(Number(e.target.value)); }}>
        {["small", "medium", "large"].map((key, i) => <option key={key} value={i}>{t(`video.${key}`)}</option>)}
      </select>
      {!collapsed && <button type="button" className={button} aria-label={t("video.full")} title={t("video.full")}
        onClick={() => { void fullscreen(); }}>{full ? <Minimize size={15} /> : <Maximize size={15} />}</button>}
      {!full && <button type="button" className={button} onClick={() => { setCollapsed(!collapsed); }}>
        {t(collapsed ? "video.expand" : "video.collapse")}</button>}
    </div>
    {!collapsed && <>
      <div className={`relative flex min-h-0 items-center justify-center bg-black ${full ? "flex-1" : ""}`}>
        <video ref={video} src={src} muted playsInline preload="metadata"
          onClick={onTogglePlay}
          onMouseDown={e => { if (e.button === 1) { e.preventDefault(); void fullscreen(); } }}
          onError={() => { setFailed(true); }} onLoadedMetadata={() => { setFailed(false); }}
          className={`w-full cursor-pointer object-contain ${full ? "absolute inset-0 h-full" : "max-h-[360px]"}`} />
        {failed && <p className="absolute top-2 bg-black/80 p-2 text-xs text-amber-300">{t("video.error")}</p>}
        {seg && <div className="pointer-events-none absolute inset-x-4 bottom-3 text-center">
          {hidden && <button type="button" className="pointer-events-auto rounded-full bg-black/80 px-4 py-2 text-sm text-white"
            onClick={() => onCaption?.("reveal")}>{t("video.reveal")}</button>}
          {(showText || showTranslation) && <div className="pointer-events-auto inline-block max-h-44 overflow-y-auto max-w-4xl rounded-md bg-black/80 px-4 py-2"
            style={{ fontSize: [15, 19, 25][size] }}>
            {showText && <p className="text-white">{seg.text.split(/(\s+)/).map((part, i) => {
              const word = part.replaceAll(/^[^\p{L}\p{N}']+|[^\p{L}\p{N}']+$/gu, "");
              return word ? <button key={i} type="button" className="rounded hover:bg-sky-600/60"
                title={t("video.lookup")} onClick={() => { void leave().then(() => { onLookupWord(word); }).catch(() => { setError(t("video.fullError")); }); }}>{part}</button> : part;
            })}</p>}
            {showTranslation && <p className="text-[0.85em] text-amber-200">{seg.translation}</p>}
          </div>}
        </div>}
      </div>
      <div className="flex flex-wrap items-center justify-center gap-2 px-3 py-2 text-xs">
        {move("segment.prev", t("video.prev"), <SkipBack size={15} />)}
        {move("seek.back", t("video.back"), "−1s")}
        <button type="button" className="el-btn el-btn-accent-soft" aria-label={t(playing ? "video.pause" : "video.play")}
          onClick={onTogglePlay}>{playing ? <Pause size={16} /> : <Play size={16} />}</button>
        {move("seek.fwd", t("video.forward"), "+1s")}
        {move("segment.next", t("video.next"), <SkipForward size={15} />)}
        {move("seek.regionStart", t("video.replay"), <><RotateCcw size={14} />{t("video.replay")}</>)}
        {rate !== toolbarRate && <span className="text-sky-300">{t("video.passRate", { rate: rate.toFixed(2) })}</span>}
        <select aria-label={t("video.rate")} value={toolbarRate} className="rounded bg-zinc-800 px-2 py-1"
          onChange={e => onRate?.(Number(e.target.value))}>
          {[...new Set([0.5, 0.75, 1, 1.25, 1.5, toolbarRate])].sort((a,b) => a-b).map(r =>
            <option value={r} key={r}>{r.toFixed(2)}×</option>)}
        </select>
        {(["dictation", "speaking"] as const).map(tab =>
          <button key={tab} type="button" disabled={!seg} className={button}
            onClick={() => { void leave().then(() => onPractice?.(tab)).catch(() => { setError(t("video.fullError")); }); }}>{t(`video.${tab}`)}</button>)}
        <button type="button" disabled={!seg || saved === seg.id} className={button} onClick={() => {
          if (seg) {
            setError("");
            void commands.starHardSentence(seg.id, seg.text, "manual").then(() => { setSaved(seg.id); })
              .catch(() => { setError(t("library.saveFailed")); });
          }
        }}><Star size={14} />{t(seg && saved === seg.id ? "library.saved" : "library.save")}</button>
      </div>
      {error && <p role="alert" className="px-3 pb-2 text-xs text-amber-300">{error}</p>}
    </>}
  </section>;
}
