export type Scope =
  | "global"
  | "study"
  | "listen"
  | "segmentEdit"
  | "dictWord"
  | "dictSentence"
  | "dictFree"
  | "speak"
  | "build"
  | "videoFullscreen"
  | "dictionary"
  | "vocab"
  | "editorTable";

export interface KeyStroke {
  /** Physical `KeyboardEvent.code` (KEY-001). */
  code: string;
  /** `Ctrl` on Windows/Linux, `Cmd` (`Meta`) on macOS (KEY-002). */
  mod: boolean;
  alt: boolean;
  shift: boolean;
}

export interface KeyBinding {
  id: string;
  scope: Scope;
  keys: KeyStroke[];
  inInput: boolean;
}

export interface KeyEventLike {
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  isComposing?: boolean;
  targetIsInput?: boolean;
}

export interface Conflict {
  bindingId: string;
  scope: Scope;
  stroke: KeyStroke;
}

export interface RawDefaultEntry {
  id: string;
  keys: string[];
  inInput: boolean;
}
