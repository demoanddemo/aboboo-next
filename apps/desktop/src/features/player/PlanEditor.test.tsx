import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import "../../i18n/index.js";
import { PlanEditor } from "./PlanEditor.js";

function render(builtin: boolean) {
  return renderToStaticMarkup(<PlanEditor
    plan={{
      id: builtin ? "builtin-listening" : "user-id", name: "My lesson", builtin,
      passes: [
        { rate: 0.75, volume: 0, pause: { fixedMs: 500 }, textView: "translationOnly" },
        { rate: null, volume: null, pause: { segmentRatio: 1.5 }, textView: "showAll" },
      ],
    }}
    onClose={() => undefined}
    onDelete={() => Promise.resolve()}
    onSave={() => Promise.resolve()}
  />);
}

it("PLY-044 opens built-ins as copies and protects them from deletion", () => {
  const html = render(true);
  expect(html).toContain("慢速磨耳 副本");
  expect(html).not.toContain("删除方案");
  expect(html).toContain('value="500"');
  expect(html).toContain('value="1.5"');
  expect(html).toContain("第 2 遍");
});

it("PLY-044 exposes copy, rename and delete for a custom plan", () => {
  const html = render(false);
  expect(html).toContain('value="My lesson"');
  expect(html).toContain("复制");
  expect(html).toContain("删除方案");
});
