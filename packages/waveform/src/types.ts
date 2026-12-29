export interface WaveformSegment {
  id: string;
  startMs: number;
  endMs: number;
  selected: boolean;
  highlighted?: boolean;
  review?: "short" | "long" | undefined;
}

export interface WaveformRegion {
  fromMs: number;
  toMs: number;
}

export interface SegmentClickEvent {
  segmentId: string | null;
  atMs: number;
  button: "left" | "right";
  highlighted: boolean;
}

export interface BoundaryDragEvent {
  segmentId: string;
  edge: "start" | "end";
  toMs: number;
  phase: "move" | "commit";
}

export interface RegionDragEvent {
  fromMs: number;
  toMs: number;
}

export type WaveformStyle = "envelope" | "line" | "bars";

export interface WaveformProps {
  mediaHash: string;
  sampleRate: number;
  durationMs: number;
  viewStartMs: number;
  viewEndMs: number;
  segments: readonly WaveformSegment[];
  activeRegion?: WaveformRegion | null;
  playheadMsRef: { readonly current: number };
  isPlaying?: boolean;
  playbackRate?: number;
  heightPx?: number;
  waveStyle?: WaveformStyle;
  showSegmentBounds?: boolean;
  pauses?: readonly number[];
  onEditMenu?: (ms: number, x: number, y: number) => void;
  onNavigate?: (factor: number, anchor: number, pan: number) => void;
  onSegmentClick?: (event: SegmentClickEvent) => void;
  detail?: boolean;
  isMac?: boolean;
  onMarkerEdit?: (action: "mergePrev" | "mergeNext" | "delete", segmentId: string) => void;
  onAudition?: (atMs: number) => void;
  onSplitRequest?: (atMs: number) => void;
  onBoundaryDrag?: (event: BoundaryDragEvent) => void;
  onRegionDrag?: (event: RegionDragEvent) => void;
}
