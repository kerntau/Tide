import { describe, expect, it } from "vitest";
import { usageCalendar, weekWindow } from "./usageCalendar";
import type { DailyUsage } from "./types";

function row(day: string, agent: string, input: number): DailyUsage {
  return { day, agent, sessions: 1, records: 1, usage: {
    input, output: 10, cache_read: 20, cache_write: 5, reasoning: 3, messages: 1, cost: null,
  } };
}

describe("历史日历与周请求", () => {
  it("合并同日来源，日历与趋势只计一次缓存和推理，未来日期留空", () => {
    const day = "2026-12-28";
    const rows = [row(day, "codex", 150), row(day, "pi", 12), row("2026-12-29", "pi", 600)];
    const view = usageCalendar(rows, "", "recent", day);
    expect(view.cells).toHaveLength(91);
    expect(view).toMatchObject({ total: 232, active: 1, peakDay: day });
    expect(view.weeks.at(-1)).toMatchObject({ tokens: 232, start: day, end: day, records: 2 });
    expect(view.cells.slice(-6).every(cell => cell.outside)).toBe(true);
    expect(view.cells.at(-7)?.stats.lead).toBe("codex");
    expect(usageCalendar(rows, "pi", "half", day)).toMatchObject({ total: 47, active: 1 });
  });

  it("自选时段截断首尾周，按选中来源统计且不带入相邻天", () => {
    const rows = [row("2026-12-26", "pi", 10), row("2026-12-27", "pi", 20), row("2026-12-28", "codex", 30)];
    const view = usageCalendar(rows, "pi", "recent", "2026-12-28", { first: "2026-12-27", last: "2026-12-28" });
    expect(view.total).toBe(55);
    expect(view.weeks.map(w => [w.start, w.end, w.records])).toEqual([
      ["2026-12-27", "2026-12-27", 1], ["2026-12-28", "2026-12-28", 0],
    ]);
  });

  it("闰年首尾周按所选年份截断，跳转不含下一年的零点", () => {
    const view = usageCalendar([], "", "2012", "2026-01-01");
    expect(view.weeks).toHaveLength(54);
    expect(view.cells.filter(cell => !cell.outside)).toHaveLength(366);
    expect(view.weeks[0].start).toBe("2012-01-01");
    const bounds = weekWindow(view.weeks.at(-1)!, "codex");
    expect(bounds).toEqual({
      agent: "codex", bucket: "week",
      since: new Date(2012, 11, 31).getTime() / 1000,
      until: new Date(2013, 0, 1).getTime() / 1000,
    });
  });
});
