import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { PlaybackViewDto, SegmentViewDto } from "../../bindings.js";
import "../../i18n/index.js";
import { isVideoMedia, VideoStage } from "../player/VideoStage.js";
import { DictationPanel } from "./DictationPanel.js";
import { EarthwormPanel } from "./EarthwormPanel.js";

const SEG: SegmentViewDto = {
  id: "seg-1",
  startMs: 0,
  endMs: 3000,
  text: "Hello world from EchoLoop.",
  translation: "来自 EchoLoop 的问候。",
  selected: true,
};

const PLAYBACK: PlaybackViewDto = {
  posMs: 1200,
  phase: "playing",
  isPlaying: true,
  repeatMode: "marked",
  region: null,
  currentSegmentId: "seg-1",
  planId: "builtin-listening",
  passIndex: 0,
  passCount: 1,
  loopIndex: 0,
  loopCount: null,
  waitMs: 0,
  textView: "default",
  effectiveRate: 0.75,
  rate: 1,
  volume: 1,
};

describe("DictationPanel & VideoStage", () => {
  it("renders cloze, sentence, free mode switches, vocab selector, and history controls", () => {
    const html = renderToStaticMarkup(
      <DictationPanel
        activeSegment={SEG}
        segments={[SEG]}
        onReplay={() => undefined}
        onPrevSegment={() => undefined}
        onNextSegment={() => undefined}
        onContinuousMode={() => undefined}
      />,
    );
    expect(html).toContain("句乐部打字");
    expect(html).toContain("抠词听写");
    expect(html).toContain("保存成绩单");
    expect(html).toContain("历史 (0)");
    expect(html).toContain("词汇量基准");
    expect(html).toContain("分级提示 (Alt+H)");
  });

  it("detects video extensions and respects SubtitleView hideText / translationOnly", () => {
    expect(isVideoMedia("lesson.mp4")).toBe(true);
    expect(isVideoMedia("talk.WEBM")).toBe(true);
    expect(isVideoMedia("podcast.mp3")).toBe(false);

    const visibleHtml = renderToStaticMarkup(
      <VideoStage
        quickHash="abc123"
        title="lesson.mp4"
        playback={PLAYBACK}
        activeSegment={SEG}
        onLookupWord={() => undefined}
        onTogglePlay={() => undefined}
      />,
    );
    expect(visibleHtml).toContain("Hello");
    expect(visibleHtml).toContain("本遍固定 0.75×");
    expect(visibleHtml).toContain("跟读本句");
    const blind = renderToStaticMarkup(<VideoStage quickHash="abc" title="lesson.mp4"
      playback={PLAYBACK} activeSegment={SEG} blind onLookupWord={() => undefined} onTogglePlay={() => undefined} />);
    expect(blind).not.toContain("Hello");
    expect(blind).not.toContain("来自 EchoLoop 的问候。");
    const translation = renderToStaticMarkup(<VideoStage quickHash="abc" title="lesson.mp4"
      playback={{ ...PLAYBACK, textView: "translationOnly" }} activeSegment={SEG}
      onLookupWord={() => undefined} onTogglePlay={() => undefined} />);
    expect(translation).not.toContain("Hello");
    expect(translation).toContain("来自 EchoLoop 的问候。");
    expect(visibleHtml).toContain("来自 EchoLoop 的问候。");

    const hiddenHtml = renderToStaticMarkup(
      <VideoStage
        quickHash="abc123"
        title="lesson.mp4"
        playback={{ ...PLAYBACK, textView: "hideText" }}
        activeSegment={SEG}
        onLookupWord={() => undefined}
        onTogglePlay={() => undefined}
      />,
    );
    expect(hiddenHtml).not.toContain("来自 EchoLoop 的问候。");
  });

  it("renders Earthworm / Julebu typing slots with zh2en prompt and controls", () => {
    const html = renderToStaticMarkup(
      <EarthwormPanel
        activeSegment={SEG}
        onReplay={() => undefined}
        onNextSegment={() => undefined}
      />,
    );
    expect(html).toContain("句乐部极速打字");
    expect(html).toContain("汉译英输出");
    expect(html).toContain("盲听打字");
    expect(html).toContain("来自 EchoLoop 的问候。");
    expect(html).toContain("词宽提示");
    expect(html).toContain("答对自动下一句");
  });
});
