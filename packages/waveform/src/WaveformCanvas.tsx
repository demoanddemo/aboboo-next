import type { PointerEvent } from "react";
import { useEffect, useRef, useState } from "react";
import { choosePeakLevel, fetchPeakLevel, msToX, PEAK_BIN_FRAMES, xToMs } from "./peaks.js";
import { useNavigation } from "./useNavigation.js";
import { boundaryTime, rulerStep, timestamp } from "./viewport.js";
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
    heightPx = 120,
    waveStyle = "envelope",
    showSegmentBounds = true,
    onSegmentClick,
    onSplitRequest,
    onBoundaryDrag,
    onRegionDrag,
  } = props;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const cursor = useRef<HTMLDivElement>(null);
  const hover = useRef<HTMLDivElement>(null);
  const dirty = useRef(true);
  const [peaks, setPeaks] = useState<Int16Array | null>(null);
  const [widthPx, setWidthPx] = useState<number>(800);

  const level = choosePeakLevel(viewEndMs - viewStartMs, widthPx, sampleRate);

  useEffect(() => {
    let cancelled = false;
    setPeaks(null);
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
    const observer = new ResizeObserver(updateSize);
    observer.observe(canvas);
    dirty.current = true;
    if (hover.current) hover.current.hidden = true;

    let rafId = 0;
    let lastObservedTick = playheadMsRef.current;
    let lastTickTime = performance.now();
    const highlightedSeg = segments.find((s) => s.highlighted === true) ?? null;

    const draw = (now: number): void => {
      rafId = requestAnimationFrame(draw);
      const latestTick = playheadMsRef.current;
      if (!isPlaying && !dirty.current && latestTick === lastObservedTick) return;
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

      const px = msToX(interpolatedMs, viewStartMs, viewEndMs, widthPx);
      if (cursor.current) {
        cursor.current.hidden = px < 0 || px > widthPx;
        cursor.current.style.transform = `translateX(${String(px - 1)}px)`;
      }
      // Only the DOM playhead moves during playback. Repaint on edits or view changes.
      if (!dirty.current) return;
      dirty.current = false;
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
        if (showSegmentBounds) {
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
            for (let hx = Math.max(x1, 0) - cssH; hx < Math.min(cssW, x2); hx += step) {
              ctx.beginPath();
              ctx.moveTo(hx, cssH);
              ctx.lineTo(hx + cssH, 0);
              ctx.stroke();
            }
            ctx.restore();
          }
          if (seg.review) {
            ctx.fillStyle = seg.review === "short" ? "#f59e0b" : "#c084fc";
            ctx.fillRect(x1, cssH - 3, segW, 3);
          }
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
          const dw = Math.max(1, dx2 - dx1);
          ctx.fillStyle = "rgba(245, 158, 11, 0.24)";
          ctx.fillRect(dx1, 0, dw, cssH);
          ctx.strokeStyle = "rgba(245, 158, 11, 0.9)";
          ctx.lineWidth = 1.5;
          ctx.strokeRect(dx1, 0.5, dw, cssH - 1);
          const durSec = ((dragPreview.toMs - dragPreview.fromMs) / 1000).toFixed(2);
          const label = `${durSec}s`;
          ctx.font = "bold 11px monospace";
          const tw = ctx.measureText(label).width;
          const lx = Math.max(4, Math.min(cssW - tw - 12, dx1 + dw / 2 - tw / 2 - 4));
          ctx.fillStyle = "rgba(15, 23, 42, 0.85)";
          ctx.fillRect(lx, 16, tw + 8, 16);
          ctx.fillStyle = "#fcd34d";
          ctx.fillText(label, lx + 4, 28);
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
          ctx.strokeStyle = "#60a5fa";
          const totalBins = peaks.length / 2;
          const startBin = Math.max(0, Math.floor(((viewStartMs / 1000) * sampleRate) / binFrames));
          const endBin = Math.min(
            totalBins,
            Math.ceil(((viewEndMs / 1000) * sampleRate) / binFrames),
          );

          const stepPx = waveStyle === "bars" ? 3 : 1;
          const pxCount = Math.max(1, Math.floor(cssW));

          if (waveStyle === "line") {
            ctx.lineWidth = 1.4;
            ctx.beginPath();
            for (let x = 0; x < pxCount; x += 2) {
              const t0 = xToMs(x, viewStartMs, viewEndMs, cssW);
              const t1 = xToMs(x + 2, viewStartMs, viewEndMs, cssW);
              const b0 = Math.max(startBin, Math.floor(((t0 / 1000) * sampleRate) / binFrames));
              const b1 = Math.min(endBin, Math.max(b0 + 1, Math.ceil(((t1 / 1000) * sampleRate) / binFrames)));
              let maxAbs = 0;
              let signed = 0;
              for (let b = b0; b < b1; b += 1) {
                const lo = (peaks[b * 2] ?? 0) / 32768;
                const hi = (peaks[b * 2 + 1] ?? 0) / 32768;
                if (Math.abs(hi) >= maxAbs) {
                  maxAbs = Math.abs(hi);
                  signed = hi;
                }
                if (Math.abs(lo) > maxAbs) {
                  maxAbs = Math.abs(lo);
                  signed = lo;
                }
              }
              const y = midY - signed * ampH;
              if (x === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.stroke();
          } else if (endBin - startBin > cssW || waveStyle === "bars") {
            for (let x = 0; x < pxCount; x += stepPx) {
              const t0 = xToMs(x, viewStartMs, viewEndMs, cssW);
              const t1 = xToMs(x + stepPx, viewStartMs, viewEndMs, cssW);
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
              if (minVal > maxVal) {
                minVal = 0;
                maxVal = 0;
              }
              const yTop = midY - maxVal * ampH;
              const yBot = midY - minVal * ampH;
              ctx.fillRect(x, yTop, waveStyle === "bars" ? 2 : 1, Math.max(1, yBot - yTop));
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
        const tickMs = rulerStep(spanMs, cssW);
        const firstTick = Math.ceil(viewStartMs / tickMs) * tickMs;
        ctx.fillStyle = "rgba(148, 163, 184, 0.55)";
        ctx.font = "10px monospace";
        for (let t = firstTick; t <= viewEndMs; t += tickMs) {
          const tx = msToX(t, viewStartMs, viewEndMs, cssW);
          ctx.fillRect(tx, 0, 1, 5);
          const label = timestamp(t, tickMs < 1000);
          if (tx + ctx.measureText(label).width + 3 <= cssW) ctx.fillText(label, tx + 3, 11);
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

        ctx.restore();
      }
    };

    rafId = requestAnimationFrame(draw);
    return () => {
      observer.disconnect();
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
    showSegmentBounds,
    viewEndMs,
    viewStartMs,
    waveStyle,
    widthPx,
    heightPx,
  ]);

  const dragRef = useRef<
    | { kind: "boundary"; index: number; segmentId: string; edge: "start" | "end" }
    | { kind: "regionEdge"; anchorMs: number }
    | { kind: "region"; originMs: number; originX: number }
    | null
  >(null);
  const dragPreviewRef = useRef<{ fromMs: number; toMs: number } | null>(null);
  const boundaryPreviewRef = useRef<number | null>(null);

  const auditionTimer = useRef<number | undefined>(undefined);
  const modifiedPointer = useRef<number | null>(null);
  useEffect(() => () => { window.clearTimeout(auditionTimer.current); }, [mediaHash, props.onAudition]);

  useNavigation(canvasRef, dragRef, props.onNavigate);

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

  const handlePointerDown = (e: PointerEvent<HTMLCanvasElement>): void => {
    const { ms, x, width } = clientXToMs(e.clientX);
    modifiedPointer.current = null;
    if (e.button === 2 && e.shiftKey && props.onEditMenu) {
      modifiedPointer.current = e.pointerId;
      props.onEditMenu(ms, e.clientX, e.clientY);
      return;
    }
    if ((props.isMac ? e.metaKey : e.ctrlKey) && (e.button === 0 || e.button === 2)) {
      modifiedPointer.current = e.pointerId;
      if (e.button === 0 && (props.detail !== true || e.altKey)) {
        onSplitRequest?.(ms);
      } else if (props.detail === true) {
        const index = segments.findIndex(seg => seg.highlighted);
        const current = segments[index];
        if (current) {
          const edge = e.button === 0 ? "start" : "end";
          const toMs = boundaryTime(segments, index, edge, ms, 0, durationMs);
          onBoundaryDrag?.({ segmentId: current.id, edge, toMs, phase: "commit" });
        }
      } else if (e.altKey) {
        const hit = segments.find(seg => seg.startMs <= ms && ms < seg.endMs);
        if (hit) props.onMarkerEdit?.("delete", hit.id);
      } else if (showSegmentBounds) {
        for (const seg of segments) {
          if (Math.abs(x - msToX(seg.startMs, viewStartMs, viewEndMs, width)) <= BOUNDARY_HIT_PX) {
            props.onMarkerEdit?.("mergePrev", seg.id);
            break;
          }
          if (Math.abs(x - msToX(seg.endMs, viewStartMs, viewEndMs, width)) <= BOUNDARY_HIT_PX) {
            props.onMarkerEdit?.("mergeNext", seg.id);
            break;
          }
        }
      }
      return;
    }
    if (e.shiftKey && e.button === 0 && onSplitRequest !== undefined) {
      onSplitRequest(ms);
      return;
    }
    if (e.button === 0 && activeRegion !== null && onRegionDrag !== undefined) {
      const rx1 = msToX(activeRegion.fromMs, viewStartMs, viewEndMs, width);
      const rx2 = msToX(activeRegion.toMs, viewStartMs, viewEndMs, width);
      if (Math.abs(x - rx1) <= BOUNDARY_HIT_PX) {
        dragRef.current = { kind: "regionEdge", anchorMs: activeRegion.toMs };
        e.currentTarget.setPointerCapture(e.pointerId);
        return;
      }
      if (Math.abs(x - rx2) <= BOUNDARY_HIT_PX) {
        dragRef.current = { kind: "regionEdge", anchorMs: activeRegion.fromMs };
        e.currentTarget.setPointerCapture(e.pointerId);
        return;
      }
    }
    if (e.button === 0 && showSegmentBounds && onBoundaryDrag !== undefined) {
      for (const [index, seg] of segments.entries()) {
        const sx = msToX(seg.startMs, viewStartMs, viewEndMs, width);
        if (Math.abs(x - sx) <= BOUNDARY_HIT_PX) {
          dragRef.current = { kind: "boundary", index, segmentId: seg.id, edge: "start" };
          e.currentTarget.setPointerCapture(e.pointerId);
          return;
        }
        const ex = msToX(seg.endMs, viewStartMs, viewEndMs, width);
        if (Math.abs(x - ex) <= BOUNDARY_HIT_PX) {
          dragRef.current = { kind: "boundary", index, segmentId: seg.id, edge: "end" };
          e.currentTarget.setPointerCapture(e.pointerId);
          return;
        }
      }
    }
    if (e.button === 0) {
      dragRef.current = { kind: "region", originMs: ms, originX: x };
      dragPreviewRef.current = null;
      e.currentTarget.setPointerCapture(e.pointerId);
    }
  };

  const pointerTime = (clientX: number, bypass: boolean) => {
    const point = clientXToMs(clientX);
    const drag = dragRef.current;
    if (drag?.kind === "boundary") {
      point.ms = boundaryTime(segments, drag.index, drag.edge, point.ms,
        (viewEndMs - viewStartMs) / point.width, durationMs, bypass ? [] : props.pauses);
    }
    return point;
  };

  const handlePointerMove = (e: PointerEvent<HTMLCanvasElement>): void => {
    const drag = dragRef.current;
    const { ms, x, width } = pointerTime(e.clientX, e.altKey);
    if (hover.current) {
      hover.current.hidden = false;
      hover.current.textContent = timestamp(ms);
      hover.current.style.left = String(Math.max(0, Math.min(width - 90, x + 8))) + "px";
    }
    if (drag) dirty.current = true;
    if (drag?.kind === "boundary" && onBoundaryDrag !== undefined) {
      if (props.onAudition && boundaryPreviewRef.current !== ms) {
        window.clearTimeout(auditionTimer.current);
        auditionTimer.current = window.setTimeout(() => { props.onAudition?.(ms); }, 100);
      }
      boundaryPreviewRef.current = ms;
      onBoundaryDrag({ segmentId: drag.segmentId, edge: drag.edge, toMs: ms, phase: "move" });
    } else if (drag?.kind === "regionEdge") {
      dragPreviewRef.current = {
        fromMs: Math.min(drag.anchorMs, ms),
        toMs: Math.max(drag.anchorMs, ms),
      };
    } else if (drag?.kind === "region") {
      if (Math.abs(x - drag.originX) >= 6 && Math.abs(ms - drag.originMs) >= 30) {
        dragPreviewRef.current = {
          fromMs: Math.min(drag.originMs, ms),
          toMs: Math.max(drag.originMs, ms),
        };
      } else {
        dragPreviewRef.current = null;
      }
    } else if (canvasRef.current !== null) {
      const nearRegionEdge =
        activeRegion !== null &&
        onRegionDrag !== undefined &&
        (Math.abs(x - msToX(activeRegion.fromMs, viewStartMs, viewEndMs, width)) <=
          BOUNDARY_HIT_PX ||
          Math.abs(x - msToX(activeRegion.toMs, viewStartMs, viewEndMs, width)) <= BOUNDARY_HIT_PX);
      const nearSegEdge =
        showSegmentBounds && onBoundaryDrag !== undefined &&
        segments.some((seg) => {
          const sx = msToX(seg.startMs, viewStartMs, viewEndMs, width);
          const ex = msToX(seg.endMs, viewStartMs, viewEndMs, width);
          return Math.abs(x - sx) <= BOUNDARY_HIT_PX || Math.abs(x - ex) <= BOUNDARY_HIT_PX;
        });
      canvasRef.current.style.cursor = nearRegionEdge || nearSegEdge ? "col-resize" : "crosshair";
    }
  };

  const handlePointerUp = (e: PointerEvent<HTMLCanvasElement>): void => {
    window.clearTimeout(auditionTimer.current);
    if (modifiedPointer.current === e.pointerId) {
      modifiedPointer.current = null;
      return;
    }
    const { ms, x } = pointerTime(e.clientX, e.altKey);
    dirty.current = true;
    if (hover.current) hover.current.hidden = true;
    const drag = dragRef.current;
    dragRef.current = null;
    dragPreviewRef.current = null;
    boundaryPreviewRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }

    if (drag === null && e.button !== 2) return;
    if (drag?.kind === "boundary") {
      const segment = segments[drag.index];
      if (segment?.id !== drag.segmentId ||
        ms === (drag.edge === "start" ? segment.startMs : segment.endMs)) return;
      onBoundaryDrag?.({ segmentId: drag.segmentId, edge: drag.edge, toMs: ms, phase: "commit" });
      return;
    }

    if (drag?.kind === "regionEdge") {
      const fromMs = Math.min(drag.anchorMs, ms);
      const toMs = Math.max(drag.anchorMs, ms);
      if (toMs - fromMs >= 60) {
        onRegionDrag?.({ fromMs, toMs });
      }
      return;
    }

    if (drag?.kind === "region" && Math.abs(x - drag.originX) >= 6 && Math.abs(ms - drag.originMs) >= 60) {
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
    <div style={{ position: "relative", overflow: "hidden" }}>
      <canvas
        ref={canvasRef}
        style={{
          width: "100%",
          height: `${String(heightPx)}px`,
          display: "block",
          cursor: "crosshair",
          touchAction: "none",
        }}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={() => {
          if (hover.current) hover.current.hidden = true;
        }}
        onPointerCancel={() => {
          window.clearTimeout(auditionTimer.current);
          modifiedPointer.current = null;
          dirty.current = true;
          if (hover.current) hover.current.hidden = true;
          dragRef.current = null;
          dragPreviewRef.current = null;
          boundaryPreviewRef.current = null;
        }}
        onContextMenu={(e) => {
          e.preventDefault();
        }}
      />
      <div hidden ref={cursor} aria-hidden="true" style={{ position: "absolute", inset: "0 auto 0 0",
        width: 2, background: "#f43f5e", pointerEvents: "none" }} />
      <div hidden ref={hover} aria-hidden="true" style={{ position: "absolute", top: 16,
        pointerEvents: "none", background: "#0f172a", color: "#e0f2fe", font: "12px monospace",
        padding: "2px 6px", borderRadius: 4 }} />
    </div>
  );
}
