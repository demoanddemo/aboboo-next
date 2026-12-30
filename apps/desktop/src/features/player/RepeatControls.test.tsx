import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { PlaybackViewDto } from "../../bindings.js";
import "../../i18n/index.js";
import { RepeatControls } from "./RepeatControls.js";

const snapshot: PlaybackViewDto = {
  posMs: 2400, phase: "waitingPause", isPlaying: false, repeatMode: "marked",
  region: null, currentSegmentId: "1", planId: "builtin-listening",
  passIndex: 1, passCount: 3, loopIndex: 2, loopCount: 5,
  waitMs: 499, textView: "hideText", effectiveRate: 1, rate: 1, volume: 1,
};

function render(playback: PlaybackViewDto) {
  return renderToStaticMarkup(
    <RepeatControls playback={playback} onChange={() => undefined} onError={() => undefined} />,
  );
}

describe("PLY-040/043/048 repeat toolbar", () => {
  it("shows the current pass, round, pause and all four presets", () => {
    const html = render(snapshot);
    expect(html).toContain("第 2/3 遍 · 第 3/5 轮");
    expect(html).toContain("停顿 0.5 秒");
    expect(html).toContain('value="99"');
    for (const label of ["单遍精听", "慢速磨耳", "影子跟读", "盲听挑战"]) {
      expect(html).toContain(label);
    }
  });

  it("distinguishes forever from unbounded playback", () => {
    const html = render({ ...snapshot, phase: "playing", loopCount: null });
    expect(html).toContain("第 3/∞ 轮");
    expect(html).not.toContain('role="timer"');
    expect(render({ ...snapshot, repeatMode: "continuous" })).not.toContain("慢速磨耳");
  });
});
