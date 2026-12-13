import type { KeyStroke } from "./types.js";

const TOKEN_TO_CODE: Record<string, string> = {
  esc: "Escape",
  escape: "Escape",
  "`": "Backquote",
  backquote: "Backquote",
  tab: "Tab",
  enter: "Enter",
  space: "Space",
  home: "Home",
  end: "End",
  pgup: "PageUp",
  pageup: "PageUp",
  pgdn: "PageDown",
  pagedown: "PageDown",
  arrowleft: "ArrowLeft",
  "←": "ArrowLeft",
  arrowright: "ArrowRight",
  "→": "ArrowRight",
  arrowup: "ArrowUp",
  "↑": "ArrowUp",
  arrowdown: "ArrowDown",
  "↓": "ArrowDown",
  "-": "Minus",
  minus: "Minus",
  "=": "Equal",
  equal: "Equal",
  "[": "BracketLeft",
  bracketleft: "BracketLeft",
  "]": "BracketRight",
  bracketright: "BracketRight",
  ";": "Semicolon",
  semicolon: "Semicolon",
  "'": "Quote",
  quote: "Quote",
};

function tokenToCode(token: string): string {
  const lower = token.toLowerCase();
  const mapped = TOKEN_TO_CODE[lower];
  if (mapped !== undefined) {
    return mapped;
  }
  if (/^[a-z]$/.test(lower)) {
    return `Key${lower.toUpperCase()}`;
  }
  if (/^[0-9]$/.test(lower)) {
    return `Digit${lower}`;
  }
  if (/^f([1-9]|1[0-2])$/.test(lower)) {
    return lower.toUpperCase();
  }
  return token;
}

/** Parses a human-readable combo (e.g. `"Mod+Shift+Z"` or ``"`"``) into a physical `KeyStroke` (KEY-001/002). */
export function parseKeyCombo(combo: string): KeyStroke {
  const parts = combo
    .split("+")
    .map((p) => p.trim())
    .filter((p) => p.length > 0);

  let mod = false;
  let alt = false;
  let shift = false;
  let keyToken = "";

  for (const part of parts) {
    const lower = part.toLowerCase();
    if (lower === "mod" || lower === "ctrl" || lower === "cmd") {
      mod = true;
    } else if (lower === "alt" || lower === "option") {
      alt = true;
    } else if (lower === "shift") {
      shift = true;
    } else {
      keyToken = part;
    }
  }

  if (keyToken.length === 0) {
    throw new Error(`Invalid key combo: "${combo}"`);
  }

  return {
    code: tokenToCode(keyToken),
    mod,
    alt,
    shift,
  };
}

export function strokesEqual(a: KeyStroke, b: KeyStroke): boolean {
  return a.code === b.code && a.mod === b.mod && a.alt === b.alt && a.shift === b.shift;
}

export function formatKeyStroke(stroke: KeyStroke, isMac: boolean): string {
  const parts: string[] = [];
  if (stroke.mod) parts.push(isMac ? "Cmd" : "Ctrl");
  if (stroke.alt) parts.push(isMac ? "Option" : "Alt");
  if (stroke.shift) parts.push("Shift");
  parts.push(stroke.code);
  return parts.join("+");
}

/** Rejects OS-reserved combinations (KEY-006). */
export function isReservedSystemCombo(stroke: KeyStroke, isMac: boolean): boolean {
  if (!isMac && stroke.alt && !stroke.mod && !stroke.shift && stroke.code === "F4") {
    return true;
  }
  if (isMac && stroke.mod && !stroke.alt && !stroke.shift) {
    return stroke.code === "KeyQ" || stroke.code === "Tab" || stroke.code === "KeyH";
  }
  return false;
}
