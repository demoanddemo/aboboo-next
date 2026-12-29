// Vite-only manual fixture. No IPC, user files or audio device required.
import { useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { adjustView, WaveformCanvas, type WaveformRegion } from "@echoloop/waveform";

const samples = Int16Array.from({ length: 3750 }, (_, i) =>
  Math.round((i % 2 ? 1 : -1) * (14000 + 11000 * Math.sin(i / 83))));
const fetchResource = window.fetch.bind(window);
window.fetch = (input, init) => typeof input === "string" && input.startsWith("el://peaks/demo/")
  ? Promise.resolve(new Response(samples.buffer)) : fetchResource(input, init);

const full = { startMs: 0, endMs: 10000 };
const segments = [
  { id: "1", startMs: 0, endMs: 3000, selected: true },
  { id: "2", startMs: 3500, endMs: 7000, selected: true, highlighted: true },
  { id: "3", startMs: 7200, endMs: 10000, selected: false },
];

function Playground() {
  const playhead = useRef(4000);
  const [view, setView] = useState(full);
  const [region, setRegion] = useState<WaveformRegion | null>(null);
  const [boundary, setBoundary] = useState("");
  return (
    <>
      <h1>EchoLoop · Waveform</h1>
      <WaveformCanvas mediaHash="demo" sampleRate={48000} durationMs={10000}
        viewStartMs={view.startMs} viewEndMs={view.endMs} heightPx={180}
        playheadMsRef={playhead} segments={segments} activeRegion={region}
        onSegmentClick={event => { playhead.current = event.atMs; }}
        onRegionDrag={setRegion}
        onBoundaryDrag={event => { setBoundary(event.phase + " " + String(event.toMs)); }}
        onNavigate={(factor, anchor, pan) => {
          setView(prev => adjustView(prev, 10000, factor, anchor, pan));
        }} />
      <p><output>{view.startMs} – {view.endMs}</output> ms · {boundary} · {region && JSON.stringify(region)}</p>
      <button onClick={() => { setRegion(null); setView(full); setBoundary(""); }}>Reset</button>
    </>
  );
}

const root = document.querySelector("main");
if (root) createRoot(root).render(<Playground />);
