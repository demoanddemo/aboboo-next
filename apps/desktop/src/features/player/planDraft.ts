import type { RepeatPassDto, RepeatPlanDto, SubtitleView } from "../../bindings.js";

export interface PassDraft {
  rate: string;
  volume: string;
  kind: "default" | "custom" | "fixed" | "ratio";
  delay: string;
  textView: SubtitleView;
}
export interface PlanDraft { id: string; name: string; passes: PassDraft[] }

const percent = (v?: number | null) => v == null ? "" : String(Math.round(v * 100));
export function passDraft(pass: RepeatPassDto = { pause: "default", textView: "default" }): PassDraft {
  const { pause } = pass;
  const base = { rate: percent(pass.rate), volume: percent(pass.volume), textView: pass.textView };
  if (typeof pause === "string") return { ...base, kind: pause, delay: "" };
  if (pause.fixedMs !== undefined) return { ...base, kind: "fixed", delay: String(pause.fixedMs) };
  return { ...base, kind: "ratio", delay: String(pause.segmentRatio ?? 1) };
}

// PLY-044: only existing custom plans can keep an ID.
export function createDraft(plan: RepeatPlanDto, copyName?: string): PlanDraft {
  return {
    id: plan.builtin || copyName !== undefined ? "" : plan.id,
    name: copyName ?? plan.name,
    passes: plan.passes.map(passDraft),
  };
}

export function toPlan(draft: PlanDraft): RepeatPlanDto {
  return {
    id: draft.id, builtin: false, name: draft.name.trim(),
    passes: draft.passes.map(({ rate, volume, textView, kind, delay }) => ({
      rate: rate === "" ? null : Number(rate) / 100,
      volume: volume === "" ? null : Number(volume) / 100,
      textView,
      pause: kind === "fixed" ? { fixedMs: Number(delay) }
        : kind === "ratio" ? { segmentRatio: Number(delay) } : kind,
    })),
  };
}

export function reorder(rows: PassDraft[], from: number, to: number) {
  const result = rows.slice();
  const [row] = result.splice(from, 1);
  if (row !== undefined) result.splice(to, 0, row);
  return result;
}
