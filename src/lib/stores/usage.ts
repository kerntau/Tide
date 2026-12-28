import type { TimeWindow } from "../components/timeWindow.js";
import { writable } from "svelte/store";
import type { UsagePeriod, UsageProvider } from "../types/index.js";

// 只记住展示偏好。每次启动回到当前周期，避免把过期的日期或会话带回首屏。
function remember<T extends string>(key: string, options: readonly T[], fallback: T) {
  const storage = typeof localStorage === "undefined" ? null : localStorage;
  const saved = storage?.getItem(key);
  const store = writable<T>(options.find((v) => v === saved) ?? fallback);
  let previous = saved ?? fallback;
  store.subscribe((value) => {
    if (value === previous) return;
    storage?.setItem(key, value);
    previous = value;
  });
  return store;
}

export const activeProvider = writable<UsageProvider>("all");
export const activePeriod = remember<UsagePeriod>("tide-period", ["5h", "day", "week", "month", "year"], "day");
export const customWindow = writable<TimeWindow | null>(null);
export const activeOffset = writable<number>(0);
export const chartMode = remember("tide-chart", ["bar", "line", "pie"] as const, "bar");
export const chartSegmentMode = remember("tide-group", ["model", "agent", "project"] as const, "model");
export const chartMetric = remember("tide-metric", ["cost", "tokens"] as const, "tokens");
/** 折线图是否绘制各时段合计。 */
export const chartShowTotal = writable(true);
