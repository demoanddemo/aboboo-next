import { describe, expect, it } from "vitest";
import en from "../i18n/en.json";
import zhCN from "../i18n/zh-CN.json";

describe("i18n resources", () => {
  it("provides PLY-007 output recovery guidance in both languages", () => {
    for (const resource of [en, zhCN]) {
      expect(resource.player.outputUnavailable).toBeTruthy();
      expect(resource.player.outputDetails).toBeTruthy();
    }
  });

  it("keeps zh-CN and en keys aligned", () => {
    expect(Object.keys(zhCN.app).sort()).toEqual(Object.keys(en.app).sort());
  });
});
