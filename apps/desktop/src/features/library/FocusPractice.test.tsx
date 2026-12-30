import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import "../../i18n/index.js";
import { FocusPractice } from "./FocusPractice.js";

it("DCT-075 hides solutions before retry and LIB-071 excludes deleted sources", () => {
  const html = renderToStaticMarkup(<FocusPractice
    attempts={[{id:"focus-1", path:"/course/unit.mp3", source:"dictation", words:["wrongword"],
      snapshotText:"The wrongword", extra:false}]}
    saved={[{ id:"stale", path:"deleted.mp3", segmentId:"s", source:"manual",
      snapshotText:"Old", day:"2026-12-31", changed:true }]}
    loading={false} onPractice={() => undefined} />);
  expect(html).toContain("unit.mp3");
  expect(html).not.toContain("wrongword");
  expect(html).not.toContain("deleted.mp3");
  expect(html).toContain("重新听写");
});
