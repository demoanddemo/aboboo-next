import type { WaveformRegion, WaveformSegment } from "./types.js";

export interface ViewRange {
  startMs: number;
  endMs: number;
}

function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(max, Math.round(value)));
}

export function adjustView(view: ViewRange, duration: number, factor: number, anchor: number, pan: number): ViewRange {
  const span = view.endMs - view.startMs;
  const next = clamp(span * factor, Math.min(duration, 500), duration);
  const startMs = clamp(view.startMs + (span - next) * anchor + span * pan, 0, duration - next);
  if (startMs === view.startMs && span === next) return view;
  return { startMs, endMs: startMs + next };
}

export function page(view: ViewRange, duration: number, position: number): ViewRange {
  if (position >= view.startMs && position < view.endMs) return view;
  const span = view.endMs - view.startMs;
  if (span <= 0) return view;
  return adjustView(view, duration, 1, 0, (position - view.startMs - Math.min(500, span / 10)) / span);
}

export function rulerStep(span: number, width: number) {
  const minimum = Math.max(1, span / Math.max(1, Math.floor(width / 90)));
  const unit = 10 ** Math.floor(Math.log10(minimum));
  return ([1, 2, 5].find(n => n * unit >= minimum) ?? 10) * unit;
}

export function timestamp(ms: number, precise = true) {
  const minutes = String(Math.floor(ms / 60000)).padStart(2, "0");
  const seconds = String(Math.floor(ms / 1000) % 60).padStart(2, "0");
  return minutes + ":" + seconds + (precise ? "." + String(ms % 1000).padStart(3, "0") : "");
}

// SEG-022. Mirror the 50ms model limit for previews, including linked cuts.
export function boundaryTime(segments: readonly WaveformSegment[], index: number, edge: "start" | "end",
  ms: number, msPerPixel: number, duration: number, pauses: readonly number[] = []) {
  const segment = segments[index];
  if (!segment) return ms;
  const start = edge === "start";
  const neighbor = segments[index + (start ? -1 : 1)];
  const target = start ? neighbor?.endMs : neighbor?.startMs;
  const shared = target === (start ? segment.startMs : segment.endMs);
  const lower = start
    ? (neighbor ? (shared ? neighbor.startMs + 50 : neighbor.endMs) : 0)
    : segment.startMs + 50;
  const upper = start ? segment.endMs - 50
    : (neighbor ? (shared ? neighbor.endMs - 50 : neighbor.startMs) : duration);
  const radius = 8 * msPerPixel;
  if (target !== undefined && Math.abs(ms - target) < radius) return clamp(target, lower, upper);
  // TODO(Q-012) Prefer the nearest valid internal pause, even on long recordings.
  let lo = 0;
  let hi = pauses.length;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if ((pauses[mid] ?? Infinity) < ms) lo = mid + 1;
    else hi = mid;
  }
  let best = ms;
  let distance = radius;
  for (const at of [pauses[lo - 1], pauses[lo]]) {
    if (at === undefined || at < lower || at > upper) continue;
    const delta = Math.abs(ms - at);
    if (delta <= 150 && delta < distance) {
      best = at;
      distance = delta;
    }
  }
  return clamp(best, lower, upper);
}

export function nudge(region: WaveformRegion, edge: keyof WaveformRegion, delta: number, duration: number) {
  const minimum = Math.min(120, duration);
  return edge === "fromMs"
    ? { ...region, fromMs: clamp(region.fromMs + delta, 0, region.toMs - minimum) }
    : { ...region, toMs: clamp(region.toMs + delta, Math.min(duration, region.fromMs + minimum), duration) };
}
