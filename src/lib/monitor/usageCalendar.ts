import { totalTokens, type DailyUsage, type RequestWindow } from "./types";

const dayMs = 86_400_000;
const weekMs = 7 * dayMs;
type Day = {
  tokens: number; records: number; sessions: number;
  cost: number | null; lead: string; max: number; sources: number;
};
const blank: Day = { tokens: 0, records: 0, sessions: 0, cost: null, lead: "", max: 0, sources: 0 };

type Week = { start: string; end: string; tokens: number; records: number; active: number };

/** 只处理本地日期键，用整日运算跨过夏令时和跨年的首尾周。 */
export function usageCalendar(rows: DailyUsage[], selected: string, period: string, today: string, custom?: { first: string; last: string } | null) {
  const count = custom ? 0 : period === "recent" ? 13 : period === "half" ? 26 : 0;
  const last = custom ? Date.parse(custom.last) : count ? Date.parse(today) : Date.UTC(Number(period), 11, 31);
  const first = custom ? Date.parse(custom.first) : count ? last - (count - 1) * weekMs : Date.UTC(Number(period), 0, 1);
  const start = first - ((new Date(first).getUTCDay() + 6) % 7) * dayMs;
  const end = Math.min(last, Date.parse(today));
  const columns = Math.floor((last - start) / weekMs) + 1;
  const days = new Map<string, Day>();
  for (const row of rows) {
    if (selected && selected !== row.agent) continue;
    const day = days.get(row.day) ?? { ...blank };
    const tokens = totalTokens(row.usage);
    day.tokens += tokens;
    day.sources++;
    if (tokens > day.max) {
      day.lead = row.agent;
      day.max = tokens;
    }
    if (row.usage.cost != null) day.cost = (day.cost ?? 0) + row.usage.cost;
    day.records += row.records;
    day.sessions += row.sessions;
    days.set(row.day, day);
  }

  const months: { column: number; stamp: number }[] = [];
  const cells = [];
  const weeks: Week[] = [];
  const sorted: number[] = [];
  let total = 0;
  let peak = 0;
  let peakDay = "";
  for (let i = 0; i < columns * 7; i++) {
    const stamp = start + i * dayMs;
    const day = new Date(stamp).toISOString().slice(0, 10);
    const column = Math.floor(i / 7);
    const outside = (!count && stamp < first) || stamp > end;
    if (!i || (custom && stamp === first) || day.endsWith("-01")) {
      if ((count || stamp >= first) && column < columns - 1) {
        if (column - (months.at(-1)?.column ?? -2) < 2) months.pop();
        months.push({ column, stamp });
      }
    }
    if (i % 7 === 0) weeks.push({ start: "", end: "", tokens: 0, records: 0, active: 0 });
    const stats = outside ? blank : days.get(day) ?? blank;
    cells.push({ day, column, outside, stats, level: 0 });
    if (outside) continue;
    const week = weeks[column];
    week.start ||= day;
    week.end = day;
    week.records += stats.records;
    if (!stats.tokens) continue;
    week.active++;
    week.tokens += stats.tokens;
    total += stats.tokens;
    sorted.push(stats.tokens);
    if (stats.tokens > peak) {
      peak = stats.tokens;
      peakDay = day;
    }
  }

  // 只用有用量的日期分档，避免单个高峰掩盖其余日期的变化。
  sorted.sort((a, b) => a - b);
  const thresholds = [1, 2, 3, 4].map(i => sorted[Math.floor(i * sorted.length / 5)]);
  for (const cell of cells) {
    const value = cell.stats.tokens;
    if (!value) continue;
    let level = 1;
    while (level < 5 && value > thresholds[level - 1]) level++;
    cell.level = value === peak ? 5 : level;
  }
  return { cells, months, weeks, total, active: sorted.length, peak, peakDay };
}

/** 请求查询使用本地时间的半开区间，最后一天包含到次日零点之前。 */
export function weekWindow(week: Week, agent: string): RequestWindow {
  const next = new Date(week.end + "T00:00:00");
  next.setDate(next.getDate() + 1);
  return {
    agent, bucket: "week",
    since: new Date(week.start + "T00:00:00").getTime() / 1000,
    until: next.getTime() / 1000,
  };
}
