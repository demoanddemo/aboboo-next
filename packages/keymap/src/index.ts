import defaultsJson from "../defaults.json" with { type: "json" };
import { parseKeyCombo } from "./parser.js";
import type { KeyBinding, RawDefaultEntry, Scope } from "./types.js";

export * from "./types.js";
export * from "./parser.js";
export * from "./resolver.js";

/** Returns the default keybindings loaded from `defaults.json` (`SPEC-KEY §2`). */
export function getDefaultBindings(): KeyBinding[] {
  const raw = defaultsJson as Record<string, RawDefaultEntry[]>;
  const bindings: KeyBinding[] = [];

  for (const [scopeKey, entries] of Object.entries(raw)) {
    const scope = scopeKey as Scope;
    for (const entry of entries) {
      bindings.push({
        id: entry.id,
        scope,
        keys: entry.keys.map(parseKeyCombo),
        inInput: entry.inInput,
      });
    }
  }

  return bindings;
}
