import { describe, expect, it } from "vitest";
import { modelGroup, modelRoute, requestTotals, feeLines, priceBand, priceRule } from "./requestLog";
import type { RequestRow } from "./types";

function response(provider: string | null, cost: number | null): RequestRow {
  return {
    index: 0, day: "2026-12-25", time_ms: 0, protocol: null, agent: "codex",
    session: "s", project: null, provider, model: "gpt-6.3-astra", effort: null,
    requested: "alias", sent: "alias", actual: "gpt-6.3-astra",
    usage: { input: 25, output: 20, cache_read: 50, cache_write: 5, reasoning: 10, messages: 1, cost },
    first_ms: null, duration_ms: 500, estimated: false, speed: null, status: 200, activity: "completed",
  };
}

describe("请求明细的模型分组", () => {
  it("供应商只改变分组，不改变筛选结果的合计与速度", () => {
    const rows = [response("one", 3), response("two", 1), response(null, 2), response("one", 1)];
    const { top, ...merged } = requestTotals(rows);
    const { top: split, ...grouped } = requestTotals(rows, true);
    expect(merged).toEqual(grouped);
    expect(top).toEqual([["gpt-6.3-astra", 7]]);
    expect(split).toEqual([
      ["gpt-6.3-astra · one", 4], ["gpt-6.3-astra · 未知供应商", 2], ["gpt-6.3-astra · two", 1],
    ]);
    expect(split[1][0]).toBe(modelGroup(rows[2], true));
  });

  it("保留无价用量，计价覆盖率排除没有用量的错误事件", () => {
    const error = response(null, null);
    error.usage = { ...error.usage, input: 0, output: 0, cache_read: 0, cache_write: 0, reasoning: 0, messages: 0 };
    expect(requestTotals([error, response("one", null)])).toMatchObject({
      total: 100, billable: 1, priced: 0, cost: null, top: [],
    });
  });

  it("分档汇总沿用逐笔价格，明细不重复计入缓存或推理", () => {
    const row = response("one", 0.9);
    row.rate = { input: 16, output: 60, read: 0.8, write: 20, long_write: 40, threshold: 272000, tier: "long", service: "standard", cny: false };
    row.long_write = 3;
    const lines = feeLines(row);
    expect(lines.map((line) => line.count)).toEqual([25, 50, 2, 3, 20]);
    const short: RequestRow = { ...row, rate: { ...row.rate, tier: "standard", service: "fast" } };
    expect(priceBand(short.rate)).toBe("短上下文 · 快速");
    expect(priceRule(row.rate, 300000, false)).toContain("300,000 > 272,000");
    expect(requestTotals([row, row, short, response("two", null)]).byTier).toEqual([
      ["长上下文", { count: 2, cost: 1.8 }], ["短上下文 · 快速", { count: 1, cost: 0.9 }],
    ]);
  });

  it("详情合并重复的路由名称，保留实际返回的不同型号", () => {
    const row = response(null, 1);
    expect(modelRoute(row)).toEqual([
      { label: "请求、发送模型", model: "alias" }, { label: "实际模型", model: row.model },
    ]);
    expect(modelRoute({ ...row, actual: "alias" })).toEqual([{ label: "模型", model: "alias" }]);
  });
});
