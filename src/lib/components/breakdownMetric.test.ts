import { describe, expect, it } from "vitest";

import type { DeviceSummary, ProfileUsage, ProjectUsage } from "../types/index.js";
import {
  isKeyInProjects,
  projectKey,
  recentUsageDays,
  scopePercent,
  sessionTarget,
  sharePercent,
  usageGroups,
  variantScope,
  sortDevices,
  sortProfiles,
  sortProjects,
} from "./breakdownMetric.js";

function project(name: string, path: string | null, cost: number, tokens: number): ProjectUsage {
  return { name, path, cost, tokens, session_count: 1, sessions: [] };
}

function profile(kind: ProfileUsage["kind"], name: string | null, cost: number, tokens: number): ProfileUsage {
  return { kind, name, paths: [name ?? kind], cost, tokens, session_count: 1 };
}

function device(name: string, is_local: boolean, total_cost: number, total_tokens: number): DeviceSummary {
  return {
    device: name,
    total_cost,
    total_tokens,
    model_breakdown: [],
    is_local,
    status: "online",
    last_synced: null,
    error_message: null,
    cost_percentage: 0,
    include_in_stats: true,
    remote_tz: null,
  };
}

describe("breakdownMetric", () => {
  it("computes sharePercent and returns null when total is zero", () => {
    expect(sharePercent(25, 100)).toBe(25);
    expect(sharePercent(10, 0)).toBeNull();
  });

  it("computes Agents scopePercent using pct_of_total_cost in cost mode and totalTokens in token mode", () => {
    const scope = { tokens: 250, pct_of_total_cost: 42.5 };
    expect(scopePercent(scope, "cost", 1000, 500)).toBe(42.5);
    expect(scopePercent({ tokens: 250, pct_of_total_cost: null }, "cost", 1000, 500)).toBeNull();
    expect(scopePercent(scope, "tokens", 1000, 500)).toBe(25);
    expect(scopePercent(scope, "tokens", undefined, 500)).toBe(50);
    expect(scopePercent(scope, "tokens")).toBeNull();
    expect(scopePercent(scope, "tokens", 0, 500)).toBeNull();
  });

  it("按用量显示高 Token 未计价会话，并保留多段会话标识", () => {
    const sessions = [
      { key: "codex:a", cost: 5, tokens: 20 },
      { key: "claude-desktop:root:child", cost: 0, tokens: 2000 },
    ];
    const first = sortProjects(sessions, "tokens")[0];
    expect(sessionTarget(first.key)).toEqual({ agent: "claude-desktop", id: "root:child" });
    expect(sortProjects(sessions, "cost")[0].key).toBe("codex:a");
  });

  it("maps null project paths to an empty key", () => {
    expect(projectKey({ path: null })).toBe("");
    expect(projectKey({ path: "/p/app" })).toBe("/p/app");
  });

  it("sorts projects by tokens in token mode with cost tiebreaker and tracks openProject visibility", () => {
    const list = [
      project("Expensive", "/p/expensive", 10, 100),
      project("TieLowCost", "/p/tie-low", 2, 500),
      project("TieHighCost", "/p/tie-high", 5, 500),
      project("HugeTokens", "/p/huge", 1, 2000),
      project("Mid1", "/p/mid1", 4, 400),
      project("Mid2", "/p/mid2", 3, 300),
      project("Mid3", "/p/mid3", 2, 200),
    ];

    expect(sortProjects(list, "cost").map((p) => p.name)).toEqual([
      "Expensive", "TieLowCost", "TieHighCost", "HugeTokens", "Mid1", "Mid2", "Mid3",
    ]);

    const byTokens = sortProjects(list, "tokens");
    expect(byTokens.map((p) => p.name)).toEqual([
      "HugeTokens", "TieHighCost", "TieLowCost", "Mid1", "Mid2", "Mid3", "Expensive",
    ]);

    const top6Cost = sortProjects(list, "cost").slice(0, 6);
    const top6Tokens = byTokens.slice(0, 6);
    expect(isKeyInProjects("/p/expensive", top6Cost)).toBe(true);
    expect(isKeyInProjects("/p/expensive", top6Tokens)).toBe(false);
    expect(isKeyInProjects(null, top6Tokens)).toBe(false);
  });

  it("sorts profiles by tokens while keeping the headless row last", () => {
    const list = [
      profile("default", null, 10, 100),
      profile("root", "Work", 5, 800),
      profile("root", "Side", 2, 800),
      profile("headless", null, 1, 99_999),
    ];

    expect(sortProfiles(list, "cost").map((p) => p.name ?? p.kind)).toEqual([
      "default", "Work", "Side", "headless",
    ]);
    expect(sortProfiles(list, "tokens").map((p) => p.name ?? p.kind)).toEqual([
      "Work", "Side", "default", "headless",
    ]);
  });

  it("sorts devices by metric while always keeping the local device first", () => {
    const list = [
      device("remote-expensive", false, 50, 100),
      device("local-box", true, 1, 10),
      device("remote-token-heavy", false, 5, 9_000),
      device("remote-tie-high-cost", false, 20, 9_000),
    ];

    expect(sortDevices(list, "cost").map((d) => d.device)).toEqual([
      "local-box", "remote-expensive", "remote-tie-high-cost", "remote-token-heavy",
    ]);
    expect(sortDevices(list, "tokens").map((d) => d.device)).toEqual([
      "local-box", "remote-tie-high-cost", "remote-token-heavy", "remote-expensive",
    ]);
  });
});


it("按来源汇总保留同一请求的计费与推理组合，追溯保留供应商和空值", () => {
  const common = { agent: "codex", confirmed: 0, issue: null, count: 1 };
  const rate = { input: 8, output: 40, read: .4, write: 10, long_write: 20, cny: false,
    service: "standard", tier: "standard", threshold: 272000 } as const;
  const models = [{
    display_name: "GPT-6.3 Astra", model_key: "gpt-6.3-astra\x1fone", provider: "one",
    tokens: 105, cost: 3, change_stats: null,
    rates: [
      { ...common, rate, effort: "persistent", tokens: 100, cost: 1 },
      { ...common, rate, effort: null, tokens: 5, cost: 2 },
    ],
  }];
  const [source] = usageGroups(models, true, "tokens");
  expect([source.tokens, source.cost, source.variants[0].effort]).toEqual([105, 3, "persistent"]);
  const [model] = usageGroups(models, false, "cost");
  expect(variantScope(model.variants[0])).toEqual({
    model: "gpt-6.3-astra · one", agent: "codex",
    band: { effort: null, rate, issue: null },
  });
});

it("空时段只推荐当前来源实际有用量的日期，按天合计并计算跨年偏移", () => {
  const usage = { input: 3, output: 2, cache_read: 4, cache_write: 1, reasoning: 1, messages: 1, cost: null };
  const one = { agent: "codex", sessions: 1, day: "2025-12-31", usage };
  const rows = [one, { ...one, agent: "pi" }, { ...one, day: "2026-01-02" }, { ...one, day: "2025-12-30" }];
  expect(recentUsageDays(rows, "all", "2026-01-01")).toEqual([
    { day: "2025-12-31", tokens: 20, offset: -1 },
    { day: "2025-12-30", tokens: 10, offset: -2 },
  ]);
  expect(recentUsageDays(rows, "pi", "2026-01-01")).toEqual([{ day: "2025-12-31", tokens: 10, offset: -1 }]);
  expect(recentUsageDays(rows, "claude-code", "2026-01-01")).toEqual([]);
});
