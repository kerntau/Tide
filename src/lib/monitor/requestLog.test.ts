import { describe, expect, it } from "vitest";
import { effortLabel, modelWithoutEffort, hitRate, displayModel, providerName, modelGroup, modelRoute, requestTotals, feeLines, priceBand, priceRule } from "./requestLog";
import { fmtLatency, fmtPercent, type RequestRow } from "./types";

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

  it("反重力显示客户端档位和供应商，同时保留原始响应与计费分组", () => {
    const row = {
      ...response("google-gemini", 1), agent: "antigravity", model: "gemini-4-neon",
      display_model: "Gemini Neon (Medium)", actual: "gemini-4-neon-h",
    };
    expect(displayModel(row)).toBe("Gemini Neon (Medium)");
    expect(modelWithoutEffort(displayModel(row), "medium")).toBe("Gemini Neon");
    expect(modelWithoutEffort("Gemini Neon (Preview)", "high")).toBe("Gemini Neon (Preview)");
    expect(effortLabel("persistent")).toBe("持续推理");
    expect(effortLabel(null)).toBe("—");
    expect(providerName(row.provider)).toBe("Google Gemini");
    expect(modelRoute(row).at(-1)?.model).toBe("gemini-4-neon-h");
    expect(modelGroup(row, false)).toBe("gemini-4-neon");
  });

  it("平均生成速度按生成时长加权，忽略缺失速度的响应", () => {
    const row = response(null, null);
    const first = { ...row, speed: 100, first_ms: 300 };
    expect(requestTotals([row, first]).speed).toBeCloseTo(100);
    expect(requestTotals([first, { ...row, speed: 50, first_ms: 100 }]).speed).toBeCloseTo(40 / 0.6);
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

it("命中按输入总量加权，区分未采样、近似边界与完全命中", () => {
  expect(hitRate({ input: 25, cache_read: 50, cache_write: 5 })).toBe("62.50%");
  expect(hitRate({ input: 0, cache_read: 0, cache_write: 0 })).toBe("—");
  expect(hitRate({ input: 1, cache_read: 50000, cache_write: 0 })).toBe(">99.99%");
  expect(fmtPercent(0.9999)).toBe(">99.9%");
  expect(fmtPercent(0.0001)).toBe("<0.1%");
  expect(fmtPercent(1)).toBe("100.0%");
  expect(fmtPercent(0)).toBe("0.0%");
});

it("按显示空间格式化耗时，长请求保留分秒或时分，缺失值不当成零", () => {
  expect(fmtLatency(null)).toBe("—");
  expect(fmtLatency(760)).toBe("760 ms");
  expect(fmtLatency(5080)).toBe("5.08 秒");
  expect(fmtLatency(85000, true)).toBe("1分25秒");
  expect(fmtLatency(4006070)).toBe("1 小时 6 分");
});
