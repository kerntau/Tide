/** 金额、用量与时间的显示格式。 */
import type { DateParts, Messages } from "../i18n/messages.js";
import type { UsagePayload } from "../types/index.js";
import { en } from "../i18n/en.js";
import { formatPriceAmount } from "./tokenCount.js";

const CURRENCY_SYMBOLS: Record<string, string> = {
  USD: "$",
  EUR: "€",
  GBP: "£",
  JPY: "¥",
  CNY: "¥",
};

const DEFAULT_RATES: Record<string, number> = {
  EUR: 0.92,
  GBP: 0.79,
  JPY: 149.5,
  CNY: 7.24,
};

let exchangeRates: Record<string, number> = { ...DEFAULT_RATES };
let activeCurrency = "USD";

export function setCurrency(currency: string) {
  activeCurrency = currency;
}

export function setRates(rates: Record<string, number>) {
  exchangeRates = { ...DEFAULT_RATES, ...rates };
}

export function currencySymbol(): string {
  return CURRENCY_SYMBOLS[activeCurrency] ?? "$";
}

function rateFor(currency: string): number {
  if (currency === "USD") return 1;
  return exchangeRates[currency] ?? 1;
}

export function convertCost(value: number): number {
  return value * rateFor(activeCurrency);
}

/** 按当前显示币种和汇率格式化看板金额。 */
export function formatCost(value: number): string {
  const symbol = currencySymbol();
  const converted = convertCost(value);
  if (activeCurrency === "JPY") {
    return `${symbol}${Math.round(converted)}`;
  }
  if (converted > 0 && converted < 0.005) return "<" + symbol + "0.01";
  return symbol + formatPriceAmount(converted);
}

export function formatModelCost(
  value: number,
  pricingAvailable: boolean | undefined,
  modelKey?: string,
  t: Messages = en,
): string {
  // The generic Cursor label reports only its known amount.
  if (modelKey === "default" && value > 0) return formatCost(value);
  // A merged model can have both priced usage and an unpriced speed variant.
  if (pricingAvailable === false) return value > 0 ? t.common.partialCost(formatCost(value)) : t.common.unpriced;
  if (value === 0) return t.common.free;
  return formatCost(value);
}

export { formatTokens, formatCompact as formatAxisTokens } from "./tokenCount.js";

/** `YYYY-MM-DD` as parts, or null unless it names a real calendar date. */
function dateParts(iso: string): DateParts | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return null;
  const [year, month, day] = [Number(m[1]), Number(m[2]), Number(m[3])];
  // Round-trip through UTC so month 13 or Feb 30 is rejected, not rolled over.
  const check = new Date(Date.UTC(year, month - 1, day));
  if (check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) return null;
  return { year, month, day };
}

/**
 * Date bar text for a payload, worded from `period_range`. Falls back to the
 * English `period_label` when the range is missing (a payload cached by an
 * older build); the next refresh brings the range.
 */
export function formatPeriodLabel(
  payload: Pick<UsagePayload, "period_label" | "period_range">,
  t: Messages,
): string {
  const range = payload.period_range;
  const start = range ? dateParts(range.start) : null;
  const end = range ? dateParts(range.end) : null;
  if (!range || !start || !end) return payload.period_label;
  switch (range.kind) {
    case "day":
      return t.time.dayLabel(start);
    case "span":
      return t.time.spanLabel(start, end);
    case "month":
      return t.time.monthLabel(start);
    case "year":
      return t.time.yearLabel(start.year);
    case "range":
      return t.time.rangeLabel(start, end);
    default:
      return payload.period_label;
  }
}

function hashString(value: string): number {
  let hash = 0;
  for (let i = 0; i < value.length; i += 1) {
    hash = (hash * 31 + value.charCodeAt(i)) >>> 0;
  }
  return hash;
}

const PROJECT_COLORS = [
  "#6366f1", // indigo
  "#f59e0b", // amber
  "#10b981", // emerald
  "#ef4444", // red
  "#8b5cf6", // violet
  "#06b6d4", // cyan
  "#f97316", // orange
  "#ec4899", // pink
  "#14b8a6", // teal
  "#a855f7", // purple
];

/** 图表和明细共用项目配色，未归属项目用中性色。 */
export function projectColor(key: string): string {
  return key === "project:none" ? "#9a9a9a" : PROJECT_COLORS[hashString(key) % PROJECT_COLORS.length];
}

// ── Model colors ──
// One hue per vendor family (mirrors `detect_model_family` in
// src-tauri/src/models.rs); every model of that vendor lands somewhere inside
// that hue band. The exact spot is a deterministic hash of the key spread over
// 30 slots (5 hue nudges × 6 lightness steps), so new models never leave their
// family's colour range and need no table entry.
// ponytail: hash → slot can collide for two same-vendor models; assign slots
// in first-seen order if that ever shows up in a real chart.
const MODEL_SLOTS_PER_FAMILY = 30;
const FAMILY_HUES: readonly { readonly test: RegExp; readonly hue: number }[] = [
  { test: /claude|fable|mythos|opus|sonnet|haiku/, hue: 22 }, // warm orange
  { test: /^gpt|^o\d|codex/, hue: 207 }, // blue
  { test: /^gemini/, hue: 262 }, // indigo
  // Bare K-series ("k3", "k3-instruct") is how the Kimi Code CLI logs Moonshot
  // models (mirrors `looks_like_moonshot_k_series` in src-tauri/src/models.rs).
  { test: /^kimi|moonshot|^k\d+([. ]|$)/, hue: 318 }, // magenta
  { test: /^qwen/, hue: 345 }, // rose
  { test: /^glm/, hue: 145 }, // green
  { test: /^deepseek/, hue: 235 }, // cobalt
  { test: /^composer/, hue: 290 }, // violet
  { test: /^grok|xai/, hue: 100 }, // lime
];
// Hues ≥20° away from every family band, so an unknown vendor never reads as a
// known one. Picked per key by hash, then nudged/lightened like family models.
const UNCLAIMED_HUES = [50, 72, 122, 170, 185];

export function modelColor(key: string): string {
  // Cursor slugs look like "cursor-claude-4.5-sonnet": drop the "cursor"
  // prefix and dashes so the vendor name leads and the ^ anchors match.
  const normalized = key
    .trim()
    .toLowerCase()
    .replace(/-/g, " ")
    .replace(/^cursor\s+/, "")
    .replace(/\s+/g, " ");
  const family = FAMILY_HUES.find((f) => f.test.test(normalized));
  const hash = hashString(normalized);
  const slot = hash % MODEL_SLOTS_PER_FAMILY;
  const base = family?.hue ?? UNCLAIMED_HUES[Math.floor(hash / MODEL_SLOTS_PER_FAMILY) % UNCLAIMED_HUES.length];
  const hue = base + ((slot % 5) - 2) * 5; // −10…+10°
  const light = 42 + Math.floor(slot / 5) * 5; // 42…67 %
  return `hsl(${hue} 58% ${light}%)`;
}
