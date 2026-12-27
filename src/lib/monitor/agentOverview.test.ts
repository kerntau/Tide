import { expect, it } from "vitest";
import { throughputStacks } from "./agentOverview";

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
