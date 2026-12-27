import { writable } from "svelte/store";
import type { UsagePeriod, UsageProvider } from "../types/index.js";

export const activeProvider = writable<UsageProvider>("all");
export const activePeriod = writable<UsagePeriod>("day");
export const activeOffset = writable<number>(0);
export const chartMode = writable<"bar" | "line" | "pie">("bar");
export const chartSegmentMode = writable<"model" | "device" | "agent" | "project">("model");
export const chartMetric = writable<"cost" | "tokens">("tokens");
/** 折线图是否绘制各时段合计。 */
export const chartShowTotal = writable(true);
