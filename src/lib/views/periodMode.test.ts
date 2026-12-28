import { describe, expect, it } from "vitest";
import { CATALOG } from "../i18n/index.js";
import { periodTabs } from "./periodMode.js";

const EN = CATALOG.en;
const ZH = CATALOG["zh-Hans"];

describe("用量看板时间范围", () => {
  it("中英文切换保留时间范围及顺序", () => {
    const ids = ["5h", "day", "week", "month", "year"];
    for (const messages of [EN, ZH]) {
      expect(periodTabs(messages).map(tab => tab.value)).toEqual(ids);
    }
    expect(periodTabs(EN).map(tab => tab.label)).toEqual(["Last 5h", "Today", "This week", "This month", "This year"]);
    expect(periodTabs(ZH).map(tab => tab.label)).toEqual(["近 5 小时", "今日", "本周至今", "本月至今", "今年至今"]);
  });
});
