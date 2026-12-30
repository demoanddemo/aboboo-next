import { useEffect } from "react";
import { commands } from "../../bindings.js";

// LIB-030: only send interaction categories. Rust samples playback and owns time.
export function useStudyClock(tab: string, loaded: boolean, loading: boolean) {
  useEffect(() => {
    if (loading) return;
    let last = -Infinity;
    const tick = (activity: string | null) => {
      void commands.studyTick(activity).catch(() => {
        // The next heartbeat retries after temporary IPC failures.
      });
    };
    const record = (event: Event) => {
      if (!event.isTrusted || !(event.target instanceof Element)) return;
      if (event.target.closest("header, nav, [data-study-ignore]")) return;
      if (event instanceof KeyboardEvent && (event.ctrlKey || event.metaKey || event.altKey)) return;
      const panel = event.target.closest<HTMLElement>("[data-study]")?.dataset.study;
      const activity = panel ?? (loaded && ["listen", "dictation", "speaking"].includes(tab) ? tab : null);
      if (activity === null || performance.now() - last < 500) return;
      last = performance.now();
      tick(activity);
    };
    const events = ["keydown", "input", "click"];
    for (const name of events) document.addEventListener(name, record, true);
    tick(null);
    const timer = window.setInterval(() => { tick(null); }, 2000);
    return () => {
      for (const name of events) document.removeEventListener(name, record, true);
      window.clearInterval(timer);
    };
  }, [tab, loaded, loading]);
}
