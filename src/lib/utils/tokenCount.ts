import { isEnglish } from "../i18n/language.js";

/** 用万、亿、万亿表示用量，先舍入再判断进位，避免显示成 10000 万。 */
export function formatChineseNumber(value: number, { decimals = 1 } = {}): string {
  if (!Number.isFinite(value)) return "—";
  const precision = Math.min(6, Math.max(0, Math.floor(decimals)));
  const magnitude = Math.abs(value);
  if (magnitude < 10_000) return String(Number(value.toFixed(precision)));
  const unit = magnitude >= 1e12 ? 1e12 : magnitude >= 1e8 ? 1e8 : 1e4;
  const rounded = Number((magnitude / unit).toFixed(precision));
  const sign = value < 0 ? "-" : "";
  if (unit === 1e12) return sign + rounded + "万亿";
  if (rounded >= 10_000) return sign + (unit === 1e8 ? "1万亿" : "1亿");
  return sign + rounded + (unit === 1e8 ? "亿" : "万");
}

const suffixes = ["", "K", "M", "B", "T"];

/** 本地化紧凑数量。英文按千进位，四舍五入跨级时同步提升单位。 */
export function formatCompact(value: number, { decimals = 1 } = {}): string {
  if (!isEnglish()) return formatChineseNumber(value, { decimals });
  if (!Number.isFinite(value)) return "—";
  const digits = Math.min(6, Math.max(0, Math.floor(decimals)));
  let unit = 0;
  let scaled = value;
  while (unit < suffixes.length - 1 && Math.abs(Number(scaled.toFixed(digits))) >= 1000) {
    scaled /= 1000;
    unit++;
  }
  return Number(scaled.toFixed(digits)) + suffixes[unit];
}

/** 看板、趋势和明细共享两位精度，按需省略末尾的零。 */
export function formatTokens(count: number): string {
  return formatCompact(count, { decimals: 2 });
}

/** 两种语言的美元和人民币均按千分位分组。低额请求保留调用方指定的精度。 */
export function formatPriceAmount(amount: number, decimals = 2): string {
  const fixed = amount.toFixed(decimals);
  return fixed.length > decimals + 4 ? fixed.replace(/\B(?=(\d{3})+\.)/g, ",") : fixed;
}

/** 不把非零占比舍入成零，也不把部分命中标成全中。 */
export function formatRatio(rate: number | null | undefined, digits: 1 | 2 = 1): string {
  if (rate == null || !Number.isFinite(rate)) return "—";
  const percent = (rate * 100).toFixed(digits);
  if (rate > 0 && Number(percent) === 0) return digits === 1 ? "<0.1%" : "<0.01%";
  if (rate < 1 && Number(percent) === 100) return digits === 1 ? ">99.9%" : ">99.99%";
  return percent + "%";
}
