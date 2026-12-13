import { describe, expect, it } from "vitest";
import en from "../i18n/en.json";
import zhCN from "../i18n/zh-CN.json";

describe("i18n resources", () => {
  it("keeps zh-CN and en keys aligned", () => {
    expect(Object.keys(zhCN.app).sort()).toEqual(Object.keys(en.app).sort());
  });
});
