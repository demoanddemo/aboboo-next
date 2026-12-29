import { describe, expect, it } from "vitest";
import {
  detectConflicts,
  expandScopeChain,
  getDefaultBindings,
  isReservedSystemCombo,
  parseKeyCombo,
  resolveKeyEvent,
} from "./index.js";

describe("@echoloop/keymap", () => {
  it("cycles modes with Alt+F and keeps Esc pointing left (ADR-0001)", () => {
    const event = { code: "KeyF", ctrlKey: false, metaKey: false, altKey: true, shiftKey: false };
    const bindings = getDefaultBindings();
    expect(resolveKeyEvent(event, ["listen"], bindings, true)?.id).toBe("repeat.cycleMode");
    expect(resolveKeyEvent({ ...event, code: "Escape", altKey: false }, ["listen"], bindings, false)?.id).toBe("repeat.key1");
  });

  it("binds by physical KeyboardEvent.code for Backquote (KEY-001)", () => {
    const bindings = getDefaultBindings();
    const hit = resolveKeyEvent(
      {
        code: "Backquote",
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
      },
      ["listen"],
      bindings,
      false,
    );
    expect(hit?.id).toBe("repeat.key2");
  });

  it("maps Mod to Ctrl on Windows/Linux and Meta on macOS (KEY-002)", () => {
    const bindings = getDefaultBindings();
    const winHit = resolveKeyEvent(
      { code: "KeyP", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false },
      ["listen"],
      bindings,
      false,
    );
    expect(winHit?.id).toBe("transport.toggle");

    const macMiss = resolveKeyEvent(
      { code: "KeyP", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false },
      ["listen"],
      bindings,
      true,
    );
    expect(macMiss).toBeNull();

    const macHit = resolveKeyEvent(
      { code: "KeyP", ctrlKey: false, metaKey: true, altKey: false, shiftKey: false },
      ["listen"],
      bindings,
      true,
    );
    expect(macHit?.id).toBe("transport.toggle");
  });

  it("respects scope inheritance and independent scopes (KEY-003)", () => {
    expect(expandScopeChain(["listen"])).toEqual(["listen", "study", "global"]);
    expect(expandScopeChain(["videoFullscreen"])).toEqual(["videoFullscreen"]);
  });

  it("filters non-inInput bindings when an input element has focus (KEY-004)", () => {
    const bindings = getDefaultBindings();
    const escInInput = resolveKeyEvent(
      {
        code: "Escape",
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        targetIsInput: true,
      },
      ["listen"],
      bindings,
      false,
    );
    expect(escInInput).toBeNull();

    const tabInInput = resolveKeyEvent(
      {
        code: "Tab",
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        targetIsInput: true,
      },
      ["listen"],
      bindings,
      false,
    );
    expect(tabInInput?.id).toBe("transport.toggle");
  });

  it("detects conflicts across parent scopes and rejects OS reserved combos (KEY-006)", () => {
    const bindings = getDefaultBindings();
    const conflicts = detectConflicts("listen", parseKeyCombo("Tab"), bindings);
    expect(conflicts.some((c) => c.bindingId === "transport.toggle" && c.scope === "study")).toBe(
      true,
    );

    expect(isReservedSystemCombo(parseKeyCombo("Alt+F4"), false)).toBe(true);
    expect(isReservedSystemCombo(parseKeyCombo("Mod+Q"), true)).toBe(true);
  });
});

it("SEG-020 / SEG-025 resolves edit shortcuts outside text fields", () => {
  const bindings = getDefaultBindings();
  const base = { ctrlKey: false, metaKey: false, altKey: false, shiftKey: false };
  for (const [code, mods, id] of [
    ["F5", {}, "segment.splitAtPlayhead"],
    ["F10", {}, "segment.mergePrev"],
    ["F11", {}, "segment.mergeNext"],
    ["KeyZ", {metaKey: true}, "edit.undo"],
    ["KeyZ", {metaKey: true, shiftKey: true}, "edit.redo"],
    ["KeyY", {metaKey: true}, "edit.redo"],
    ["ArrowLeft", {altKey: true}, "segment.nudgeStartBack"],
    ["ArrowRight", {altKey: true, shiftKey: true}, "segment.nudgeEndForward"],
  ] as const) {
    const event = {...base, ...mods, code};
    expect(resolveKeyEvent(event, ["segmentEdit"], bindings, true)?.id).toBe(id);
    expect(resolveKeyEvent({...event, targetIsInput:true}, ["segmentEdit"], bindings, true)).toBeNull();
  }
});

it("CWE-011 and KEY-006 find subtitles but leave Cmd+H to macOS", () => {
  const mac = {code: "KeyF", metaKey: true, ctrlKey: false, shiftKey: false, altKey: false};
  expect(resolveKeyEvent(mac, ["segmentEdit"], getDefaultBindings(true), true)?.id).toBe("subtitle.find");
  expect(resolveKeyEvent({...mac, code:"KeyH"}, ["segmentEdit"], getDefaultBindings(true), true)).toBeNull();
  expect(resolveKeyEvent({...mac, code:"KeyH", metaKey:false, ctrlKey:true}, ["segmentEdit"],
    getDefaultBindings(false), false)?.id).toBe("subtitle.replace");
});
