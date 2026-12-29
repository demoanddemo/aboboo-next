import { useEffect, useState } from "react";
import { PlanEditor } from "./PlanEditor.js";
import { useTranslation } from "react-i18next";
import { commands, type PlaybackViewDto, type RepeatPlanDto } from "../../bindings.js";

const presets = ["builtin-simple", "builtin-listening", "builtin-oral", "builtin-blind"];
const quickCounts = [1, 3, 5, 10];
const counts = [...quickCounts, ...Array.from({ length: 99 }, (_, i) => i + 1).filter(
  (n) => !quickCounts.includes(n),
)];

interface Props {
  playback: PlaybackViewDto;
  onChange: (value: PlaybackViewDto) => void;
  onError: (error: unknown) => void;
}

// PLY-040/043/048: Rust owns the plan, round counters and pause deadline.
export function RepeatControls({ playback, onChange, onError }: Props) {
  const { t } = useTranslation();
  const [plans, setPlans] = useState<RepeatPlanDto[]>([]);
  const [editing, setEditing] = useState<RepeatPlanDto | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const selected = plans.find((plan) => plan.id === playback.planId);
  useEffect(() => {
    let cancelled = false;
    void commands.listRepeatPlans().then((list) => {
      if (!cancelled) setPlans(list);
    }).catch(() => { if (!cancelled) setLoadFailed(true); });
    return () => { cancelled = true; };
  }, []);
  const update = (request: Promise<PlaybackViewDto>) => {
    void request.then(onChange).catch(onError);
  };
  const mode = playback.repeatMode;
  const looping = mode === "marked" || playback.region != null;
  const waiting = playback.phase === "waitingPause";
  return (
    <div className="flex flex-wrap items-center gap-3 text-xs text-zinc-300">
      <label className="flex items-center gap-2" title={t("player.cycle")}>
        {t("player.modeLabel")}
        <select className="h-8 px-2.5" value={mode}
          onChange={(e) => { update(commands.setRepeatMode(e.target.value)); }}>
          {["marked", "range", "continuous"].map((key) => (
            <option key={key} value={key}>{t("player.modes." + key)}</option>
          ))}
        </select>
      </label>
      {mode !== "continuous" && (
        <>
          <label className="flex items-center gap-2">
            {t("player.plan")}
            <select value={playback.planId} className="h-8 max-w-48 px-2.5"
              onChange={(e) => { update(commands.setRepeatPlan(e.target.value)); }}>
              {presets.map((id) => <option key={id} value={id}>{t("player." + id)}</option>)}
              {plans.filter((plan) => !plan.builtin).map((plan) => (
                <option key={plan.id} value={plan.id}>{plan.name}</option>
              ))}
            </select>
          </label>
          <div className="flex gap-1">
            <button type="button" className="el-btn el-btn-sm" disabled={!selected}
              onClick={() => { if (selected) setEditing(selected); }}>{t("planEditor.manage")}</button>
            <button type="button" className="el-btn el-btn-sm" onClick={() => {
              setEditing({ id: "", name: t("planEditor.untitled"), builtin: false,
                passes: [{ rate: null, volume: null, pause: "default", textView: "default" }] });
            }}>{t("planEditor.new")}</button>
          </div>
          {loadFailed && <span role="alert">{t("planEditor.failed")}</span>}
          {editing && <PlanEditor plan={editing} onClose={() => { setEditing(null); }}
            onSave={async (plan) => {
              const snap = await commands.saveRepeatPlan(plan);
              setPlans((list) => [...list.filter((item) => item.id !== snap.planId),
                { ...plan, id: snap.planId }]);
              onChange(snap);
            }}
            onDelete={async (id) => {
              const snap = await commands.deleteRepeatPlan(id);
              setPlans((list) => list.filter((item) => item.id !== id));
              onChange(snap);
            }} />}
          <label className="flex items-center gap-2">
            {t("player.rounds")}
            <select className="h-8 px-2" value={playback.loopCount ?? ""}
              onChange={(e) => { update(commands.setRepeatLoops(e.target.value === "" ? null : Number(e.target.value))); }}>
              <option value="">{t("player.forever")}</option>
              {counts.map((n) => <option key={n} value={n}>{n}</option>)}
            </select>
          </label>
          <span className="tabular-nums text-sky-300">
            {looping ? t("player.progress", {
              pass: playback.passIndex + 1, passes: playback.passCount,
              round: Math.min(playback.loopIndex + 1, playback.loopCount ?? Infinity),
              rounds: playback.loopCount ?? "∞",
            }) : t("player.rangeHint")}
          </span>
          {waiting && <span role="timer" className="tabular-nums text-amber-300">
            {t("player.wait", { seconds: (Math.ceil(playback.waitMs / 100) / 10).toFixed(1) })}
          </span>}
        </>
      )}
    </div>
  );
}
