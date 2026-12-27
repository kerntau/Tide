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

/** 看板、趋势和明细共享两位精度，按需省略末尾的零。 */
export function formatTokens(count: number): string {
  return formatChineseNumber(count, { decimals: 2 });
}

/** 不把非零占比舍入成零，也不把部分命中标成全中。 */
export function formatRatio(rate: number | null | undefined, digits: 1 | 2 = 1): string {
  if (rate == null || !Number.isFinite(rate)) return "—";
  const percent = (rate * 100).toFixed(digits);
  if (rate > 0 && Number(percent) === 0) return digits === 1 ? "<0.1%" : "<0.01%";
  if (rate < 1 && Number(percent) === 100) return digits === 1 ? ">99.9%" : ">99.99%";
  return percent + "%";
}
