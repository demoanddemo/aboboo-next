import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import "../../i18n/index.js";
import { SubtitleEditor } from "./SubtitleEditor.js";

it("CWE-010/011 opens both subtitle fields and keeps line breaks and timestamps", () => {
  const html = renderToStaticMarkup(<SubtitleEditor
    segment={{ id: "a", text: "One\nTwo", translation: "一二", selected: false, startMs: 1700, endMs: 2900 }}
    index={1} count={3} column="translation"
    onNavigate={() => undefined} onUpdate={() => undefined} onPlay={() => undefined}
  />);
  expect(html).toContain("One\nTwo");
  expect(html).toContain("一二");
  expect(html).toContain("00:01.700");
  expect(html).toContain("00:02.900");
  expect(html.match(/<textarea/g)).toHaveLength(2);
});
