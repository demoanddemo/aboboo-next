import { describe, expect, it } from "vitest";
import { choosePeakLevel, msToX, xToMs } from "./peaks.js";

describe("@echoloop/waveform", () => {
  it("selects appropriate peak resolution level for zoom", () => {
    // 10s visible on 1000px at 44.1kHz => 441 frames/px => level 0 (256)
    expect(choosePeakLevel(10_000, 1000, 44_100)).toBe(0);
    // 60s visible on 1000px => 2646 frames/px => level 1 (2048)
    expect(choosePeakLevel(60_000, 1000, 44_100)).toBe(1);
    // 600s visible on 1000px => 26460 frames/px => level 2 (16384)
    expect(choosePeakLevel(600_000, 1000, 44_100)).toBe(2);
  });

  it("roundtrips msToX and xToMs", () => {
    const x = msToX(2500, 1000, 5000, 800);
    expect(x).toBeCloseTo(300, 5);
    expect(xToMs(x, 1000, 5000, 800)).toBeCloseTo(2500, 5);
  });
});
