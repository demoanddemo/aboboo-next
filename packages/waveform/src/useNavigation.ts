import { useEffect } from "react";
import type { RefObject } from "react";
import type { WaveformProps } from "./types.js";

export function useNavigation(canvasRef: RefObject<HTMLCanvasElement | null>,
  drag: RefObject<unknown>, navigate: WaveformProps["onNavigate"]) {
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !navigate) return;
    let scale = 1;
    const anchor = (x: number) => {
      const rect = canvas.getBoundingClientRect();
      return Math.max(0, Math.min(1, (x - rect.left) / Math.max(1, rect.width)));
    };
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      if (drag.current || !canvas.clientWidth) return;
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientWidth : 1;
      if (!event.ctrlKey && (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY))) {
        navigate(1, 0, (event.deltaX || event.deltaY) * unit / canvas.clientWidth);
      } else {
        const delta = event.deltaY * unit * (event.ctrlKey ? 0.01 : 0.002);
        navigate(Math.exp(Math.max(-1, Math.min(1, delta))), anchor(event.clientX), 0);
      }
    };
    // WKWebView emits cumulative gesture scales instead of Ctrl+wheel.
    const gesture = (event: Event) => {
      event.preventDefault();
      const e = event as MouseEvent & { scale: number };
      if (!(e.scale > 0)) return;
      if (event.type === "gesturechange" && !drag.current) {
        navigate(scale / e.scale, anchor(e.clientX), 0);
      }
      scale = e.scale;
    };
    canvas.addEventListener("wheel", wheel, { passive: false });
    canvas.addEventListener("gesturestart", gesture, { passive: false });
    canvas.addEventListener("gesturechange", gesture, { passive: false });
    return () => {
      canvas.removeEventListener("wheel", wheel);
      canvas.removeEventListener("gesturestart", gesture);
      canvas.removeEventListener("gesturechange", gesture);
    };
  }, [canvasRef, drag, navigate]);
}
