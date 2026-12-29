import defaultsJson from "../defaults.json" with { type: "json" };
import { isReservedSystemCombo, parseKeyCombo } from "./parser.js";
import type { KeyBinding, RawDefaultEntry, Scope } from "./types.js";

export * from "./types.js";
export * from "./parser.js";
export * from "./resolver.js";

/** Returns the default keybindings loaded from `defaults.json` (`SPEC-KEY §2`). */
export function getDefaultBindings(isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.userAgent)): KeyBinding[] {
  const raw = defaultsJson as Record<string, RawDefaultEntry[]>;
  const bindings: KeyBinding[] = [];

  for (const [scopeKey, entries] of Object.entries(raw)) {
    const scope = scopeKey as Scope;
    for (const entry of entries) {
      bindings.push({
        id: entry.id,
        scope,
        keys: entry.keys.map(parseKeyCombo).filter(key => !isReservedSystemCombo(key, isMac)),
        inInput: entry.inInput,
      });
    }
  }

  return bindings;
}
