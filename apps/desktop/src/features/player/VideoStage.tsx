import { Eye, EyeOff, Maximize, Minimize, Subtitles, Video } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { PlaybackViewDto, SegmentViewDto } from "../../bindings.js";

const VIDEO_EXT_RE = /\.(mp4|webm|mov|mkv|avi|m4v)$/i;

export function isVideoMedia(pathOrTitle: string): boolean {
  return VIDEO_EXT_RE.test(pathOrTitle.trim());
}

function elMediaUrl(quickHash: string): string {
  const isWindows =
    typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  const path = `media/${encodeURIComponent(quickHash)}`;
  return isWindows ? `http://el.localhost/${path}` : `el://${path}`;
}

interface VideoStageProps {
  quickHash: string;
  title: string;
  playback: PlaybackViewDto | null;
  activeSegment: SegmentViewDto | null;
  onLookupWord: (word: string) => void;
  onTogglePlay: () => void;
}

export function VideoStage({
  quickHash,
  title,
  playback,
  activeSegment,
  onLookupWord,
  onTogglePlay,
}: VideoStageProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const [showOrig, setShowOrig] = useState(true);
  const [showTrans, setShowTrans] = useState(true);
  const [fontScale, setFontScale] = useState<"sm" | "md" | "lg">("md");
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [videoError, setVideoError] = useState<string | null>(null);

  const src = elMediaUrl(quickHash);
  const posMs = playback?.posMs ?? 0;
  const isPlaying = playback?.isPlaying ?? false;
  const rate = playback?.rate ?? 1;
  const textView = playback?.textView ?? "default";

  useEffect(() => {
    setVideoError(null);
  }, [quickHash]);

  useEffect(() => {
    const onFs = (): void => {
      setIsFullscreen(document.fullscreenElement === containerRef.current);
    };
    document.addEventListener("fullscreenchange", onFs);
    return () => {
      document.removeEventListener("fullscreenchange", onFs);
    };
  }, []);

  // Slave-sync <video> to el-engine's authoritative playhead, play state, and speed
  useEffect(() => {
    const v = videoRef.current;
    if (v === null || collapsed) return;
    if (Number.isFinite(rate) && rate > 0 && Math.abs(v.playbackRate - rate) > 0.01) {
      v.playbackRate = Math.max(0.25, Math.min(4, rate));
    }
    const targetSec = Math.max(0, posMs / 1000);
    if (Number.isFinite(v.currentTime) && Math.abs(v.currentTime - targetSec) > 0.14) {
      try {
        v.currentTime = targetSec;
      } catch {
        // ignore before metadata loads
      }
    }
    if (isPlaying && v.paused) {
      void v.play().catch(() => {
        // ignore autoplay rejections before user gesture
      });
    } else if (!isPlaying && !v.paused) {
      v.pause();
    }
  }, [posMs, isPlaying, rate, collapsed]);

  const toggleFullscreen = (): void => {
    const el = containerRef.current;
    if (el === null) return;
    if (document.fullscreenElement === el) {
      void document.exitFullscreen().catch(() => {});
    } else {
      void el.requestFullscreen().catch(() => {});
    }
  };

  const hideSubtitlesForPass = textView === "hideText";
  const showOrigNow =
    showOrig &&
    !hideSubtitlesForPass &&
    textView !== "translationOnly" &&
    (activeSegment?.text.trim().length ?? 0) > 0;
  const showTransNow =
    showTrans &&
    !hideSubtitlesForPass &&
    (activeSegment?.translation.trim().length ?? 0) > 0;

  const origSizeCls =
    fontScale === "lg" ? "text-xl" : fontScale === "sm" ? "text-sm" : "text-base";
  const transSizeCls =
    fontScale === "lg" ? "text-base" : fontScale === "sm" ? "text-xs" : "text-sm";

  return (
    <section
      ref={containerRef}
      className="flex flex-col overflow-hidden rounded-lg border border-zinc-800 bg-black"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-800 bg-zinc-950/90 px-3 py-1.5 text-xs text-zinc-300">
        <div className="flex items-center gap-2">
          <Video className="h-3.5 w-3.5 text-sky-400" strokeWidth={1.85} />
          <span className="max-w-xs truncate font-medium text-zinc-200">{title}</span>
          <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-400">
            音画从属同步 · {rate.toFixed(2)}x
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => {
              setShowOrig((v) => !v);
            }}
            className={`rounded px-2 py-0.5 text-[11px] ${
              showOrig ? "bg-sky-600 text-white" : "bg-zinc-800 text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Subtitles className="mr-1 inline h-3 w-3" />
            原文
          </button>
          <button
            type="button"
            onClick={() => {
              setShowTrans((v) => !v);
            }}
            className={`rounded px-2 py-0.5 text-[11px] ${
              showTrans ? "bg-emerald-600 text-white" : "bg-zinc-800 text-zinc-400 hover:text-zinc-200"
            }`}
          >
            译文
          </button>
          <div className="flex items-center rounded border border-zinc-800 bg-zinc-900 p-0.5 text-[10px]">
            {(["sm", "md", "lg"] as const).map((sz) => (
              <button
                key={sz}
                type="button"
                onClick={() => {
                  setFontScale(sz);
                }}
                className={`rounded px-1.5 py-0.5 ${
                  fontScale === sz ? "bg-zinc-700 text-white" : "text-zinc-400"
                }`}
              >
                {sz === "sm" ? "小" : sz === "md" ? "中" : "大"}
              </button>
            ))}
          </div>
          <button
            type="button"
            onClick={toggleFullscreen}
            title="全屏视频精听"
            className="rounded bg-zinc-800 px-2 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-700"
          >
            {isFullscreen ? (
              <Minimize className="inline h-3 w-3" />
            ) : (
              <Maximize className="inline h-3 w-3" />
            )}
          </button>
          <button
            type="button"
            onClick={() => {
              setCollapsed((v) => !v);
            }}
            className="rounded bg-zinc-800 px-2 py-0.5 text-[11px] text-zinc-300 hover:bg-zinc-700"
          >
            {collapsed ? (
              <>
                <Eye className="mr-1 inline h-3 w-3" />
                展开视频
              </>
            ) : (
              <>
                <EyeOff className="mr-1 inline h-3 w-3" />
                收起
              </>
            )}
          </button>
        </div>
      </div>

      {!collapsed && (
        <div className="relative flex items-center justify-center bg-black">
          <video
            ref={videoRef}
            src={src}
            muted
            playsInline
            preload="metadata"
            onClick={onTogglePlay}
            onError={() => {
              setVideoError("当前浏览器内核无法直接解码该视频容器（音频引擎仍可正常精听）。");
            }}
            className={`w-full cursor-pointer object-contain ${
              isFullscreen ? "h-[calc(100vh-36px)]" : "max-h-[340px]"
            }`}
          />

          {videoError !== null && (
            <div className="absolute inset-0 flex items-center justify-center bg-zinc-950/85 p-4 text-center text-xs text-amber-300">
              {videoError}
            </div>
          )}

          {(showOrigNow || showTransNow) && activeSegment !== null && (
            <div className="pointer-events-none absolute inset-x-4 bottom-4 flex flex-col items-center gap-1 text-center">
              <div className="pointer-events-auto max-w-3xl rounded-md bg-black/75 px-3.5 py-2 backdrop-blur-xs">
                {showOrigNow && (
                  <p className={`${origSizeCls} font-medium leading-snug text-white`}>
                    {activeSegment.text.split(/(\s+)/).map((tok, i) => {
                      const clean = tok.replace(/^[^a-zA-Z0-9']+|[^a-zA-Z0-9']+$/g, "");
                      if (clean.length === 0) {
                        return <span key={i}>{tok}</span>;
                      }
                      return (
                        <span
                          key={i}
                          onClick={(ev) => {
                            ev.stopPropagation();
                            onLookupWord(clean);
                          }}
                          title="点击查词"
                          className="cursor-pointer rounded px-0.5 hover:bg-sky-500/40"
                        >
                          {tok}
                        </span>
                      );
                    })}
                  </p>
                )}
                {showTransNow && (
                  <p className={`${transSizeCls} mt-0.5 text-amber-200/95`}>
                    {activeSegment.translation}
                  </p>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
