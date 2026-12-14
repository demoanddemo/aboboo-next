import type { MouseEvent } from "react";
import { useEffect, useRef, useState } from "react";
import { choosePeakLevel, fetchPeakLevel, msToX, PEAK_BIN_FRAMES, xToMs } from "./peaks.js";
import type { WaveformProps } from "./types.js";

const BOUNDARY_HIT_PX = 6;

export function WaveformCanvas(props: WaveformProps) {
  const {
    mediaHash,
    sampleRate,
    durationMs,
    viewStartMs,
    viewEndMs,
    segments,
    activeRegion = null,
    playheadMsRef,
    isPlaying = false,
    playbackRate = 1,
    onSegmentClick,
    onSplitRequest,
    onBoundaryDrag,
    onRegionDrag,
  } = props;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [peaks, setPeaks] = useState<Int16Array | null>(null);
  const [widthPx, setWidthPx] = useState<number>(800);

  const level = choosePeakLevel(viewEndMs - viewStartMs, widthPx, sampleRate);

  useEffect(() => {
    let cancelled = false;
    fetchPeakLevel(mediaHash, level)
      .then((data) => {
        if (!cancelled) setPeaks(data);
      })
      .catch(() => {
        if (!cancelled) setPeaks(null);
      });
    return () => {
      cancelled = true;
    };
  }, [mediaHash, level]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (canvas === null) return;

    const updateSize = (): void => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width > 0) setWidthPx(rect.width);
    };
    updateSize();

    let rafId = 0;
    let lastObservedTick = playheadMsRef.current;
    let lastTickTime = performance.now();
    const highlightedSeg = segments.find((s) => s.highlighted === true) ?? null;

    const draw = (now: number): void => {
      const latestTick = playheadMsRef.current;
      if (latestTick !== lastObservedTick) {
        lastObservedTick = latestTick;
        lastTickTime = now;
      }

      let interpolatedMs = lastObservedTick;
      if (isPlaying && now - lastTickTime <= 120) {
        const extra = Math.min(55, Math.max(0, (now - lastTickTime) * playbackRate));
        interpolatedMs = lastObservedTick + extra;
      }

      if (
        activeRegion !== null &&
        lastObservedTick >= activeRegion.fromMs - 50 &&
        lastObservedTick <= activeRegion.toMs + 50
      ) {
        interpolatedMs = Math.max(activeRegion.fromMs, Math.min(activeRegion.toMs, interpolatedMs));
      } else if (
        highlightedSeg !== null &&
        lastObservedTick >= highlightedSeg.startMs - 50 &&
        lastObservedTick <= highlightedSeg.endMs + 50
      ) {
        interpolatedMs = Math.max(
          highlightedSeg.startMs,
          Math.min(highlightedSeg.endMs, interpolatedMs),
        );
      } else {
        interpolatedMs = Math.max(0, Math.min(durationMs, interpolatedMs));
      }

      const ctx = canvas.getContext("2d");
      if (ctx !== null) {
        const dpr = window.devicePixelRatio || 1;
        const cssW = canvas.clientWidth || 800;
        const cssH = canvas.clientHeight || 120;
        const targetW = Math.floor(cssW * dpr);
        const targetH = Math.floor(cssH * dpr);
        if (canvas.width !== targetW || canvas.height !== targetH) {
          canvas.width = targetW;
          canvas.height = targetH;
        }

        ctx.save();
        ctx.scale(dpr, dpr);
        ctx.clearRect(0, 0, cssW, cssH);

        // Segment blocks (visible range only — UI-UX §3 visual states)
        for (const seg of segments) {
          if (seg.endMs < viewStartMs || seg.startMs > viewEndMs) continue;
          const x1 = msToX(seg.startMs, viewStartMs, viewEndMs, cssW);
          const x2 = msToX(seg.endMs, viewStartMs, viewEndMs, cssW);
          const segW = Math.max(1, x2 - x1);

          if (seg.highlighted === true) {
            ctx.fillStyle = "rgba(59, 130, 246, 0.24)";
            ctx.fillRect(x1, 0, segW, cssH);
            ctx.strokeStyle = "rgba(96, 165, 250, 0.85)";
            ctx.lineWidth = 2;
            ctx.strokeRect(x1 + 1, 1, Math.max(1, segW - 2), cssH - 2);
          } else if (seg.selected) {
            ctx.fillStyle = "rgba(148, 163, 184, 0.10)";
            ctx.fillRect(x1, 0, segW, cssH);
            ctx.strokeStyle = "rgba(148, 163, 184, 0.22)";
            ctx.lineWidth = 1;
            ctx.beginPath();
            ctx.moveTo(x1, 0);
            ctx.lineTo(x1, cssH);
            ctx.stroke();
          } else {
            ctx.fillStyle = "rgba(148, 163, 184, 0.03)";
            ctx.fillRect(x1, 0, segW, cssH);
            // Diagonal hatch pattern for unselected segments
            ctx.save();
            ctx.beginPath();
            ctx.rect(x1, 0, segW, cssH);
            ctx.clip();
            ctx.strokeStyle = "rgba(148, 163, 184, 0.14)";
            ctx.lineWidth = 1;
            const step = 10;
            for (let hx = x1 - cssH; hx < x2 + cssH; hx += step) {
              ctx.beginPath();
              ctx.moveTo(hx, cssH);
              ctx.lineTo(hx + cssH, 0);
              ctx.stroke();
            }
            ctx.restore();
          }
        }

        // Active A-B region
        if (activeRegion !== null) {
          const rx1 = msToX(activeRegion.fromMs, viewStartMs, viewEndMs, cssW);
          const rx2 = msToX(activeRegion.toMs, viewStartMs, viewEndMs, cssW);
          const rw = Math.max(1, rx2 - rx1);
          ctx.fillStyle = "rgba(16, 185, 129, 0.22)";
          ctx.fillRect(rx1, 0, rw, cssH);
          ctx.strokeStyle = "rgba(16, 185, 129, 0.85)";
          ctx.lineWidth = 1.5;
          ctx.strokeRect(rx1, 0.5, rw, cssH - 1);
          ctx.fillStyle = "rgba(16, 185, 129, 0.95)";
          ctx.font = "bold 10px sans-serif";
          ctx.fillText("A", rx1 + 3, cssH - 6);
          if (rw > 20) {
            ctx.fillText("B", rx2 - 10, cssH - 6);
          }
        }

        // Live drag box-selection preview
        const dragPreview = dragPreviewRef.current;
        if (dragPreview !== null) {
          const dx1 = msToX(dragPreview.fromMs, viewStartMs, viewEndMs, cssW);
          const dx2 = msToX(dragPreview.toMs, viewStartMs, viewEndMs, cssW);
          ctx.fillStyle = "rgba(245, 158, 11, 0.24)";
          ctx.fillRect(dx1, 0, Math.max(1, dx2 - dx1), cssH);
          ctx.strokeStyle = "rgba(245, 158, 11, 0.85)";
          ctx.lineWidth = 1.5;
          ctx.strokeRect(dx1, 0.5, Math.max(1, dx2 - dx1), cssH - 1);
        }

        // Center zero-crossing axis
        const midY = cssH / 2;
        ctx.strokeStyle = "rgba(148, 163, 184, 0.18)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(0, midY);
        ctx.lineTo(cssW, midY);
        ctx.stroke();

        // Waveform peaks (per-pixel min/max decimation for studio-grade accuracy at all zoom levels)
        if (peaks !== null && peaks.length >= 2) {
          const binFrames = PEAK_BIN_FRAMES[level];
          const ampH = midY - 6;
          ctx.fillStyle = "#60a5fa";
          const totalBins = peaks.length / 2;
          const startBin = Math.max(0, Math.floor(((viewStartMs / 1000) * sampleRate) / binFrames));
          const endBin = Math.min(
            totalBins,
            Math.ceil(((viewEndMs / 1000) * sampleRate) / binFrames),
          );

          if (endBin - startBin > cssW) {
            const pxCount = Math.max(1, Math.floor(cssW));
            for (let x = 0; x < pxCount; x += 1) {
              const t0 = xToMs(x, viewStartMs, viewEndMs, cssW);
              const t1 = xToMs(x + 1, viewStartMs, viewEndMs, cssW);
              const b0 = Math.max(startBin, Math.floor(((t0 / 1000) * sampleRate) / binFrames));
              const b1 = Math.min(endBin, Math.max(b0 + 1, Math.ceil(((t1 / 1000) * sampleRate) / binFrames)));
              let minVal = 1;
              let maxVal = -1;
              for (let b = b0; b < b1; b += 1) {
                const lo = (peaks[b * 2] ?? 0) / 32768;
                const hi = (peaks[b * 2 + 1] ?? 0) / 32768;
                if (lo < minVal) minVal = lo;
                if (hi > maxVal) maxVal = hi;
              }
              const yTop = midY - maxVal * ampH;
              const yBot = midY - minVal * ampH;
              ctx.fillRect(x, yTop, 1, Math.max(1, yBot - yTop));
            }
          } else {
            for (let b = startBin; b < endBin; b += 1) {
              const minVal = (peaks[b * 2] ?? 0) / 32768;
              const maxVal = (peaks[b * 2 + 1] ?? 0) / 32768;
              const binMs = ((b * binFrames) / sampleRate) * 1000;
              const nextBinMs = (((b + 1) * binFrames) / sampleRate) * 1000;
              const x = msToX(binMs, viewStartMs, viewEndMs, cssW);
              const w = Math.max(1, msToX(nextBinMs, viewStartMs, viewEndMs, cssW) - x);
              const yTop = midY - maxVal * ampH;
              const yBot = midY - minVal * ampH;
              ctx.fillRect(x, yTop, w, Math.max(1, yBot - yTop));
            }
          }
        }

        // Subtle time ruler ticks
        const spanMs = Math.max(1, viewEndMs - viewStartMs);
        const rawStep = spanMs / 8;
        const niceSteps = [500, 1000, 2000, 5000, 10000, 30000, 60000, 120000];
        const tickMs = niceSteps.find((s) => s >= rawStep) ?? 120000;
        const firstTick = Math.ceil(viewStartMs / tickMs) * tickMs;
        ctx.fillStyle = "rgba(148, 163, 184, 0.55)";
        ctx.font = "10px monospace";
        for (let t = firstTick; t <= viewEndMs; t += tickMs) {
          const tx = msToX(t, viewStartMs, viewEndMs, cssW);
          ctx.fillRect(tx, 0, 1, 5);
          const totalSec = Math.floor(t / 1000);
          const m = Math.floor(totalSec / 60);
          const s = totalSec % 60;
          ctx.fillText(`${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`, tx + 3, 11);
        }

        // Live drag boundary preview
        const boundaryPreview = boundaryPreviewRef.current;
        if (boundaryPreview !== null) {
          const bx = msToX(boundaryPreview, viewStartMs, viewEndMs, cssW);
          ctx.strokeStyle = "#38bdf8";
          ctx.lineWidth = 2;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.moveTo(bx, 0);
          ctx.lineTo(bx, cssH);
          ctx.stroke();
          ctx.setLineDash([]);
        }

        // Playhead
        const px = msToX(interpolatedMs, viewStartMs, viewEndMs, cssW);
        if (px >= 0 && px <= cssW) {
          ctx.strokeStyle = "#f43f5e";
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.moveTo(px, 0);
          ctx.lineTo(px, cssH);
          ctx.stroke();
        }

        ctx.restore();
      }

      rafId = requestAnimationFrame(draw);
    };

    rafId = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(rafId);
    };
  }, [
    activeRegion,
    durationMs,
    isPlaying,
    level,
    peaks,
    playbackRate,
    playheadMsRef,
    sampleRate,
    segments,
    viewEndMs,
    viewStartMs,
  ]);

  const dragRef = useRef<
    | { kind: "boundary"; segmentId: string; edge: "start" | "end" }
    | { kind: "region"; originMs: number }
    | null
  >(null);
  const dragPreviewRef = useRef<{ fromMs: number; toMs: number } | null>(null);
  const boundaryPreviewRef = useRef<number | null>(null);

  const clientXToMs = (clientX: number): { ms: number; x: number; width: number } => {
    const canvas = canvasRef.current;
    if (canvas === null) return { ms: viewStartMs, x: 0, width: 1 };
    const rect = canvas.getBoundingClientRect();
    const x = Math.max(0, Math.min(rect.width, clientX - rect.left));
    return {
      ms: Math.round(xToMs(x, viewStartMs, viewEndMs, rect.width)),
      x,
      width: rect.width,
    };
  };

  const handleMouseDown = (e: MouseEvent<HTMLCanvasElement>): void => {
    const { ms, x, width } = clientXToMs(e.clientX);
    if (e.shiftKey && onSplitRequest !== undefined) {
      onSplitRequest(ms);
      return;
    }
    if (onBoundaryDrag !== undefined) {
      for (const seg of segments) {
        const sx = msToX(seg.startMs, viewStartMs, viewEndMs, width);
        if (Math.abs(x - sx) <= BOUNDARY_HIT_PX) {
          dragRef.current = { kind: "boundary", segmentId: seg.id, edge: "start" };
          return;
        }
        const ex = msToX(seg.endMs, viewStartMs, viewEndMs, width);
        if (Math.abs(x - ex) <= BOUNDARY_HIT_PX) {
          dragRef.current = { kind: "boundary", segmentId: seg.id, edge: "end" };
          return;
        }
      }
    }
    if (e.button === 0) {
      dragRef.current = { kind: "region", originMs: ms };
      dragPreviewRef.current = null;
    }
  };

  const handleMouseMove = (e: MouseEvent<HTMLCanvasElement>): void => {
    const drag = dragRef.current;
    if (drag?.kind === "boundary" && onBoundaryDrag !== undefined) {
      const { ms } = clientXToMs(e.clientX);
      boundaryPreviewRef.current = ms;
      onBoundaryDrag({ segmentId: drag.segmentId, edge: drag.edge, toMs: ms, phase: "move" });
    } else if (drag?.kind === "region") {
      const { ms } = clientXToMs(e.clientX);
      if (Math.abs(ms - drag.originMs) >= 15) {
        dragPreviewRef.current = {
          fromMs: Math.min(drag.originMs, ms),
          toMs: Math.max(drag.originMs, ms),
        };
      } else {
        dragPreviewRef.current = null;
      }
    } else if (onBoundaryDrag !== undefined && canvasRef.current !== null) {
      const { x, width } = clientXToMs(e.clientX);
      const nearEdge = segments.some((seg) => {
        const sx = msToX(seg.startMs, viewStartMs, viewEndMs, width);
        const ex = msToX(seg.endMs, viewStartMs, viewEndMs, width);
        return Math.abs(x - sx) <= BOUNDARY_HIT_PX || Math.abs(x - ex) <= BOUNDARY_HIT_PX;
      });
      canvasRef.current.style.cursor = nearEdge ? "col-resize" : "crosshair";
    }
  };

  const handleMouseUp = (e: MouseEvent<HTMLCanvasElement>): void => {
    const { ms } = clientXToMs(e.clientX);
    const drag = dragRef.current;
    dragRef.current = null;
    dragPreviewRef.current = null;
    boundaryPreviewRef.current = null;

    if (drag?.kind === "boundary") {
      onBoundaryDrag?.({ segmentId: drag.segmentId, edge: drag.edge, toMs: ms, phase: "commit" });
      return;
    }

    if (drag?.kind === "region" && Math.abs(ms - drag.originMs) >= 50) {
      onRegionDrag?.({
        fromMs: Math.min(drag.originMs, ms),
        toMs: Math.max(drag.originMs, ms),
      });
      return;
    }

    const hitSeg = segments.find((s) => s.startMs <= ms && ms < s.endMs);
    onSegmentClick?.({
      segmentId: hitSeg?.id ?? null,
      atMs: ms,
      button: e.button === 2 ? "right" : "left",
      highlighted: hitSeg?.highlighted === true,
    });
  };

  return (
    <canvas
      ref={canvasRef}
      style={{ width: "100%", height: "120px", display: "block", cursor: "crosshair" }}
      onMouseDown={handleMouseDown}
      onMouseMove={handleMouseMove}
      onMouseUp={handleMouseUp}
      onMouseLeave={() => {
        dragRef.current = null;
        dragPreviewRef.current = null;
        boundaryPreviewRef.current = null;
      }}
      onContextMenu={(e) => {
        e.preventDefault();
      }}
    />
  );
}
