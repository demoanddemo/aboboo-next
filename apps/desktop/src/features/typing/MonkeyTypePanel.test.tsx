import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { computeMonkeyMetrics, ENGLISH_200_WORDS, generateMonkeyWords } from "./english200.js";
import { ENGLISH_1K_WORDS, MONKEY_QUOTES } from "./monkeyData.js";
import { MonkeyTypePanel } from "./MonkeyTypePanel.js";

describe("MonkeyTypePanel & 100% authentic engine", () => {
  it("computes Monkeytype-standard WPM, raw WPM, accuracy, and consistency", () => {
    const targets = ["the", "quick", "brown", "fox"];
    const typed = ["the", "quick", "brwon", "fox"];
    const m = computeMonkeyMetrics(targets, typed, 10, 17, 19, [95, 100, 98, 102]);
    expect(m.wpm).toBeGreaterThan(0);
    expect(m.rawWpm).toBeGreaterThanOrEqual(m.wpm);
    expect(m.accuracy).toBe(89);
    expect(m.consistency).toBeGreaterThan(90);
    expect(m.incorrectChars).toBe(2);
  });

  it("bundles authentic Monkeytype English 200, English 1k, and 4 quote buckets", () => {
    expect(ENGLISH_200_WORDS.length).toBe(200);
    expect(ENGLISH_1K_WORDS.length).toBe(1000);
    expect(MONKEY_QUOTES.short.length).toBe(20);
    expect(MONKEY_QUOTES.medium.length).toBe(20);
    expect(MONKEY_QUOTES.long.length).toBe(20);
    expect(MONKEY_QUOTES.thicc.length).toBe(20);

    const list = generateMonkeyWords(20, { punctuation: true, numbers: true });
    expect(list.length).toBe(20);

    const html = renderToStaticMarkup(<MonkeyTypePanel segments={[]} />);
    expect(html).toContain("punctuation");
    expect(html).toContain("quote");
    expect(html).toContain("zen");
    expect(html).toContain("serika dark");
  });
});
