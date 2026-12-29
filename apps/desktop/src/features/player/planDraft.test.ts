import { describe, it, expect } from "vitest";
import { createDraft, toPlan, reorder } from "./planDraft.js";
import type { RepeatPlanDto } from "../../bindings.js";

const plan: RepeatPlanDto = {
  id: "builtin-example", name: "Original", builtin: true, passes: [
    { rate: 0.7, volume: 0, pause: { fixedMs: 500 }, textView: "translationOnly" },
    { rate: 1.05, volume: null, pause: { segmentRatio: 1.2 }, textView: "showAll" },
    { rate: null, volume: 1.5, pause: "default", textView: "hideText" },
  ],
};

describe("PLY-042/044 plan drafts", () => {
  it("copies a preset without overwriting it and distinguishes mute from inherited volume", () => {
    const draft = createDraft(plan, "Copy");
    expect(draft.passes.map((p) => p.volume)).toEqual(["0", "", "150"]);
    expect(toPlan(draft)).toEqual({ ...plan, name: "Copy", id: "", builtin: false });
    expect(plan.name).toBe("Original");
  });
  it("retains identity on rename and preserves the edited pass order", () => {
    const draft = createDraft({ ...plan, builtin: false, id: "abc" });
    draft.name = " Renamed ";
    draft.passes = reorder(draft.passes, 1, 0);
    expect(toPlan(draft)).toMatchObject({ id: "abc", name: "Renamed" });
    expect(toPlan(draft).passes.map((p) => p.rate)).toEqual([1.05, 0.7, null]);
  });
});
