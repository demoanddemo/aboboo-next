export const PEAK_BIN_FRAMES = [256, 2048, 16384] as const;
export type PeakLevel = 0 | 1 | 2;

/** Picks the coarsest peak level whose bin size stays <= `framesPerPixel` (CODING-FRONTEND §3). */
export function choosePeakLevel(
  viewDurationMs: number,
  widthPx: number,
  sampleRate: number,
): PeakLevel {
  if (widthPx <= 0 || viewDurationMs <= 0 || sampleRate <= 0) {
    return 1;
  }
  const visibleFrames = (viewDurationMs / 1000) * sampleRate;
  const framesPerPixel = visibleFrames / widthPx;
  if (framesPerPixel >= PEAK_BIN_FRAMES[2]) return 2;
  if (framesPerPixel >= PEAK_BIN_FRAMES[1]) return 1;
  return 0;
}

export function msToX(ms: number, viewStartMs: number, viewEndMs: number, widthPx: number): number {
  const span = viewEndMs - viewStartMs;
  if (span <= 0 || widthPx <= 0) return 0;
  return ((ms - viewStartMs) / span) * widthPx;
}

export function xToMs(x: number, viewStartMs: number, viewEndMs: number, widthPx: number): number {
  const span = viewEndMs - viewStartMs;
  if (span <= 0 || widthPx <= 0) return viewStartMs;
  return viewStartMs + (x / widthPx) * span;
}

const peakCache = new Map<string, Int16Array>();

/** Builds candidate URLs for Tauri custom `el` protocol across Windows (WebView2) and macOS/Linux. */
function peakCandidateUrls(hash: string, level: PeakLevel): string[] {
  const path = `peaks/${encodeURIComponent(hash)}/${String(level)}`;
  const isWindows =
    typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
  return isWindows
    ? [`http://el.localhost/${path}`, `https://el.localhost/${path}`, `el://${path}`]
    : [`el://${path}`, `http://el.localhost/${path}`, `https://el.localhost/${path}`];
}

/** Fetches and caches `Int16Array` `[min, max, ...]` pairs from `el://peaks/<hash>/<level>`. */
export async function fetchPeakLevel(hash: string, level: PeakLevel): Promise<Int16Array> {
  const key = `${hash}:${String(level)}`;
  const cached = peakCache.get(key);
  if (cached !== undefined) {
    return cached;
  }

  let lastErr: unknown = null;
  for (const url of peakCandidateUrls(hash, level)) {
    try {
      const resp = await fetch(url);
      if (!resp.ok) {
        lastErr = new Error(`Failed to fetch peaks (${String(resp.status)})`);
        continue;
      }
      const buf = await resp.arrayBuffer();
      const data = new Int16Array(buf);
      peakCache.set(key, data);
      return data;
    } catch (err) {
      lastErr = err;
    }
  }
  throw lastErr instanceof Error ? lastErr : new Error("Failed to fetch peaks");
}
