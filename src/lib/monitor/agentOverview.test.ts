import { expect, it } from "vitest";
import { liveSeries, throughputStacks } from "./agentOverview";

it("用分钟匹配不同长度的趋势，堆叠总高度保持原值，缺少分项时回退到总量", () => {
  const bucket = (minute: number, output: number) => ({
    minute, output_tokens: output, throughput: output / 60, sessions: 1,
  });
  const agents = [
    { id: "codex", trend: [bucket(0, 60), bucket(60, 180), bucket(120, 5)] },
    { id: "antigravity", trend: [bucket(60, 120)] },
    { id: "pi", trend: [bucket(0, 0)] },
  ];
  const totals = [bucket(0, 60), bucket(60, 300), bucket(120, 80)];
  const result = throughputStacks(totals, agents);
  expect(result.sources).toEqual(["antigravity", "codex"]);
  expect(result.series).toEqual([
    [{ id: "codex", speed: 1, offset: 0 }],
    [{ id: "antigravity", speed: 2, offset: 0 }, { id: "codex", speed: 3, offset: 2 }],
    [],
  ]);
  expect(throughputStacks(totals, agents.reverse())).toEqual(result);
});

it("同秒并发时按会话固定输出与命中率，近一分钟排除恰好过期的那一秒", () => {
  const samples = [
    { ts: 60, stream: 0, output: 50, input_total: 1, cache_read: 0 },
    { ts: 120, stream: 0, output: 20, input_total: 10, cache_read: 8 },
    { ts: 120, stream: 1, output: 5, input_total: 40, cache_read: 10 },
  ];
  const first = liveSeries(samples, 120, 1, 0);
  expect(first.reduce((sum, item) => sum + item.output, 0)).toBe(20);
  expect(first.at(-1)).toMatchObject({ speed: 4, hit: .8 });
  expect(liveSeries(samples, 120, 1, 1).at(-1)).toMatchObject({ speed: 1, hit: .25 });
  expect(liveSeries(samples, 120, 1).at(-1)).toMatchObject({ speed: 5, hit: .36 });
});
