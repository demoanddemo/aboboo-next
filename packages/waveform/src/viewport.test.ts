import { expect, it } from "vitest";
import { adjustView, boundaryTime, nudge, rulerStep, timestamp, page } from "./viewport.js";

const view = { startMs: 1000, endMs: 5000 };
it("T-110a keeps the pointer time fixed when zooming", () => {
  expect(adjustView(view, 6000, 0.5, 0.25, 0)).toEqual({ startMs: 1500, endMs: 3500 });
});
it("T-110a clamps pans and very short media", () => {
  expect(adjustView(view, 6000, 1, 0, 2)).toEqual({ startMs: 2000, endMs: 6000 });
  expect(adjustView(view, 320, 0.1, 1, 0)).toEqual({ startMs: 0, endMs: 320 });
});
it("T-110a pages forward and back while preserving span", () => {
  expect(page(view, 7000, 4200)).toBe(view);
  expect(page(view, 7000, 5000).startMs).toBe(3000);
  expect(page(view, 7000, 100).startMs).toBe(0);
});
it("T-110a labels fractional ticks and limits density", () => {
  expect(timestamp(61505)).toBe("01:01.505");
  expect(rulerStep(1000, 800)).toBeLessThan(1000);
  expect(rulerStep(3600000, 320)).toBeGreaterThanOrEqual(900000);
});
const segments = [0, 1200, 2400].map(startMs => ({startMs, endMs: startMs + 1000, id: String(startMs), selected: true}));
it("SEG-022 snaps strictly inside 8 CSS pixels on either side", () => {
  expect(boundaryTime(segments, 1, "start", 1079, 10, 4000)).toBe(1000);
  expect(boundaryTime(segments, 1, "start", 1080, 10, 4000)).toBe(1080);
  expect(boundaryTime(segments, 1, "end", 2330, 10, 4000)).toBe(2400);
});
it("SEG-022 respects gaps, shared cuts and minimum segment length", () => {
  expect(boundaryTime(segments, 1, "end", 3800, 1, 4000)).toBe(2400);
  expect(boundaryTime(segments, 1, "start", 2200, 1, 4000)).toBe(2150);
  const joined = segments.map(s => ({...s, endMs: s.startMs + 1200}));
  expect(boundaryTime(joined, 1, "start", 800, 1, 4000)).toBe(800);
  expect(boundaryTime(joined, 1, "start", 0, 1, 4000)).toBe(50);
});
it("PLY-065 keeps A/B ordered and inside the recording", () => {
  const region = {fromMs: 50, toMs: 190};
  expect(nudge(region, "fromMs", 100, 200).fromMs).toBe(70);
  expect(nudge(region, "toMs", 100, 200).toMs).toBe(200);
  expect(nudge(region, "fromMs", -10, 200).fromMs).toBe(40);
});

it("PLY-065 never extends an existing short sentence beyond the recording", () => {
  expect(nudge({ fromMs: 930, toMs: 1000 }, "toMs", 10, 1000).toMs).toBe(1000);
});

it("SEG-022 prefers adjacent cuts, caps silence attraction and respects minimum duration", () => {
  expect(boundaryTime(segments, 1, "start", 1060, 10, 4000, [1050])).toBe(1000);
  expect(boundaryTime(segments, 1, "start", 1320, 10, 4000, [1200, 1350, 1900])).toBe(1350);
  expect(boundaryTime(segments, 1, "start", 1320, 10, 4000, [1400])).toBe(1320);
  expect(boundaryTime(segments, 1, "end", 1900, 100, 4000, [1700])).toBe(2400);
  expect(boundaryTime(segments, 0, "start", 600, 100, 4000, [800])).toBe(600);
  expect(boundaryTime(segments, 0, "start", 940, 10, 4000, [970])).toBe(940);
});
