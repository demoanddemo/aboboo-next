import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type StudyStatsViewDto } from "../../bindings.js";

const elapsed = (ms: number) =>
  `${String(Math.floor(ms / 60_000))}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

// LIB-050/051. Calendar dates already account for the local 04:00 cutoff.
export function StudyProgress({ data, pending, onCheck }: {
  data: StudyStatsViewDto;
  pending: boolean;
  onCheck: () => void;
}) {
  const { t } = useTranslation();
  const remaining = Math.max(0, data.goalMs - data.todayMs);
  return <>
    <div className="flex items-end justify-between gap-2">
      <div>
        <span className="text-xs text-zinc-400">{t("study.today")}</span>
        <div className="flex items-baseline gap-2 tabular-nums">
          <strong className="text-3xl text-zinc-100">{elapsed(data.todayMs)}</strong>
          <span className="text-sm text-zinc-400">/ {elapsed(data.goalMs)}</span>
        </div>
      </div>
      <button type="button" disabled={pending || remaining > 0 || data.checkedInToday}
        onClick={onCheck} className="el-btn el-btn-accent-soft disabled:cursor-default">
        {data.checkedInToday ? t("library.checkedIn") : remaining > 0
          ? t("study.remaining", { time: elapsed(Math.ceil(remaining / 1000) * 1000) })
          : t("library.checkin")}
      </button>
    </div>
    <progress value={Math.min(data.goalMs, data.todayMs)} max={data.goalMs}
      aria-label={t("study.today")} className="h-2 w-full accent-emerald-400" />
    <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-zinc-300">
      <span>{t("study.week", { time: elapsed(data.weekMs) })}</span>
      <span>{t("library.totalStudy", { mins: Math.floor(Number(data.totalActiveMs) / 60_000), days: data.checkinDays })}</span>
      <strong className="text-emerald-300">{t("study.streak", { days: data.streak })}</strong>
    </div>
    <div className="grid grid-cols-7 gap-1">
      {data.days.map(([date, done]) => (
        <time key={date} dateTime={date} title={date}
          aria-label={date + " " + t(done ? "study.done" : "study.missed")}
          className={`rounded-md border py-1 text-center text-xs tabular-nums ${done
            ? "border-emerald-700 bg-emerald-950/40 text-emerald-300"
            : "border-zinc-800 bg-zinc-950/40 text-zinc-400"}`}>
          {date.slice(5).replace("-", "/")}<br />{done ? "✓" : "·"}
        </time>
      ))}
    </div>
    <div className="flex flex-wrap gap-2 text-xs text-zinc-300">
      {data.activities.map(([key, ms]) => <span key={key} className="rounded bg-zinc-800 px-2 py-1">
        {t(`study.${key}`, { defaultValue: key })} {elapsed(ms)}
      </span>)}
    </div>
  </>;
}

export function StudyCard({ onOpen }: { onOpen: (path: string) => void }) {
  const { t } = useTranslation();
  const [data, setData] = useState<StudyStatsViewDto | null>(null);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const seq = useRef(0);
  const load = useCallback(async (minutes: number | null = null, check = false) => {
    const id = ++seq.current;
    if (minutes !== null || check) setPending(true);
    try {
      const next = await commands.getStudyStats(minutes, check);
      if (id === seq.current) {
        setData(next);
        setFailed(false);
      }
    } catch {
      if (id === seq.current) setFailed(true);
    } finally {
      if (id === seq.current) setPending(false);
    }
  }, []);
  useEffect(() => {
    void load();
    const timer = window.setInterval(() => { void load(); }, 3000);
    return () => { window.clearInterval(timer); };
  }, [load]);
  return <section className="flex flex-col gap-3 rounded-lg border border-zinc-800 bg-zinc-900/70 p-4">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h2 className="text-sm font-semibold text-zinc-200">{t("library.studyStats")}</h2>
      {data && <form key={data.goalMs} className="flex items-center gap-2 text-xs" onSubmit={event => {
        event.preventDefault();
        void load(Number(new FormData(event.currentTarget).get("minutes")));
      }}>
        <label>{t("study.goal")} <input type="number" name="minutes" required min={1} max={1440}
          defaultValue={data.goalMs / 60_000} className="w-16 rounded border border-zinc-700 bg-zinc-950 p-1" /></label>
        <button disabled={pending} className="el-btn el-btn-sm" type="submit">{t("study.apply")}</button>
      </form>}
    </div>
    {failed && <p role="alert" className="text-xs text-rose-300">{t("study.error")}</p>}
    {data && <StudyProgress data={data} pending={pending} onCheck={() => { void load(null, true); }} />}
    <p className="text-xs text-zinc-400">{t("study.rule")}</p>
    {data && data.recent.length > 0 && <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-400">
      {t("study.resume")}
      {data.recent.map(path => <button type="button" key={path} title={path}
        onClick={() => { onOpen(path); }} className="max-w-36 truncate text-sky-300 hover:underline">
        {path.split(/[\\/]/).pop()}
      </button>)}
    </div>}
  </section>;
}
