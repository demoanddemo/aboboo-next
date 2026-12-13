import { strokesEqual } from "./parser.js";
import type { Conflict, KeyBinding, KeyEventLike, KeyStroke, Scope } from "./types.js";

const SCOPE_PARENT: Partial<Record<Scope, Scope>> = {
  study: "global",
  listen: "study",
  segmentEdit: "study",
  dictWord: "study",
  dictSentence: "study",
  dictFree: "study",
  speak: "study",
  build: "study",
};

/** Expands an active scope stack with inherited parent scopes, preserving priority order (KEY-003). */
export function expandScopeChain(activeScopes: readonly Scope[]): Scope[] {
  const result: Scope[] = [];
  const seen = new Set<Scope>();

  const pushWithParents = (start: Scope): void => {
    let cur: Scope | undefined = start;
    while (cur !== undefined) {
      if (!seen.has(cur)) {
        seen.add(cur);
        result.push(cur);
      }
      cur = SCOPE_PARENT[cur];
    }
  };

  for (let i = activeScopes.length - 1; i >= 0; i -= 1) {
    const scope = activeScopes[i];
    if (scope !== undefined) {
      pushWithParents(scope);
    }
  }

  return result;
}

export function eventToKeyStroke(event: KeyEventLike, isMac: boolean): KeyStroke {
  return {
    code: event.code,
    mod: isMac ? event.metaKey : event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
  };
}

/** Resolves a keyboard event against the active scope stack (KEY-001..KEY-004). */
export function resolveKeyEvent(
  event: KeyEventLike,
  activeScopes: readonly Scope[],
  bindings: readonly KeyBinding[],
  isMac: boolean,
): KeyBinding | null {
  if (event.isComposing === true) {
    return null;
  }

  const stroke = eventToKeyStroke(event, isMac);
  const chain = expandScopeChain(activeScopes);

  for (const scope of chain) {
    for (const binding of bindings) {
      if (binding.scope !== scope) {
        continue;
      }
      if (event.targetIsInput === true && !binding.inInput) {
        continue;
      }
      if (binding.keys.some((k) => strokesEqual(k, stroke))) {
        return binding;
      }
    }
  }

  return null;
}

/** Detects conflicts within `scope` and its ancestor/child scopes along the inheritance chain (KEY-006). */
export function detectConflicts(
  targetScope: Scope,
  stroke: KeyStroke,
  bindings: readonly KeyBinding[],
  ignoreBindingId?: string,
): Conflict[] {
  const relatedScopes = new Set<Scope>(expandScopeChain([targetScope]));
  for (const [child, parent] of Object.entries(SCOPE_PARENT) as [Scope, Scope][]) {
    if (parent === targetScope || relatedScopes.has(child)) {
      const childChain = expandScopeChain([child]);
      if (childChain.includes(targetScope)) {
        relatedScopes.add(child);
      }
    }
  }

  const conflicts: Conflict[] = [];
  for (const binding of bindings) {
    if (binding.id === ignoreBindingId) {
      continue;
    }
    if (!relatedScopes.has(binding.scope)) {
      continue;
    }
    if (binding.keys.some((k) => strokesEqual(k, stroke))) {
      conflicts.push({
        bindingId: binding.id,
        scope: binding.scope,
        stroke,
      });
    }
  }
  return conflicts;
}
