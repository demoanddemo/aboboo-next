import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import "../../i18n/index.js";
import { StudyProgress } from "./StudyCard.js";

function render(todayMs: number, checkedInToday = false) {
  return renderToStaticMarkup(<StudyProgress data={{
    todayMs, weekMs: todayMs, goalMs: 60_000, totalActiveMs: String(todayMs),
    checkedInToday, checkinDays: 3, streak: 2, days: [["2026-12-30", checkedInToday, todayMs]],
    activities: [["dictation", todayMs]], recent: [],
  }} pending={false} onCheck={() => undefined} />);
}

it("LIB-050 enables check-in only when the time goal is met and not claimed", () => {
  expect(render(59_999)).toContain("disabled=");
  expect(render(60_000)).not.toContain("disabled=");
  expect(render(60_000, true)).toContain("disabled=");
  expect(render(60_000, true)).toContain("今日已打卡");
});

it("LIB-051 renders the server's local date and activity breakdown", () => {
  expect(render(45_000)).toContain("2026-12-30");
  expect(render(45_000)).toContain("听写");
  expect(render(45_000)).toContain("0:45");
});

it("LIB-031 shows elapsed study on each trend bar", () => {
  expect(render(45_000)).toContain('title="2026-12-30 · 0:45"');
});
