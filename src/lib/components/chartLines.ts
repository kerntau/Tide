import type { ChartBucket } from "../types/index.js";

type Segment = ChartBucket["segments"][number];

/**
 * Each series' own value per bucket, one row per key. The line chart overlaps
 * its lines rather than stacking them, so a line's height is that model's
 * spend alone. Segments sharing a key (one model on local and remote devices)
 * are summed.
 */
export function lineSeriesValues(
  buckets: ChartBucket[],
  keys: string[],
  value: (s: Segment) => number,
): number[][] {
  return keys.map((key) =>
    buckets.map((b) =>
      b.segments.reduce((sum, s) => (s.model_key === key ? sum + value(s) : sum), 0),
    ),
  );
}

/**
 * The tallest value the line chart draws, which its y-axis has to reach: the
 * busiest bucket's total while the total line shows, else the busiest model.
 */
export function lineChartPeak(series: number[][], totals: number[], showTotal: boolean): number {
  const drawn = showTotal ? totals : series.flat();
  return drawn.reduce((peak, v) => Math.max(peak, v), 0);
}

/** 生成简明的纵轴刻度上限，Token 轴最少保留四个整数刻度。 */
export function chartScaleMax(v: number, byTokens: boolean): number {
  if (!(v > 0)) return 1;
  const peak = byTokens ? Math.max(4, v) : v;
  const magnitude = 10 ** Math.floor(Math.log10(peak));
  const rounded = [1, 1.2, 1.6, 2, 2.4, 3, 4, 5, 6, 8, 10].find((step) => step * magnitude >= peak);
  return (rounded ?? 10) * magnitude;
}

/** 控制点位于相邻采样点之间，保证曲线不会越过实际峰值。 */
export function smoothPath(pts: Array<{x: number; y: number}>): string {
  if (pts.length === 0) return "";
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let i = 1; i < pts.length; i++) {
    const prev = pts[i - 1];
    const curr = pts[i];
    const cpx = (prev.x + curr.x) / 2;
    d += ` C${cpx},${prev.y} ${cpx},${curr.y} ${curr.x},${curr.y}`;
  }
  return d;
}

/** 沿图表零基线闭合折线，用于绘制下方的渐变面积。 */
export function areaPath(pts: Array<{x: number; y: number}>, chartHeight: number): string {
  if (pts.length === 0) return "";
  const line = smoothPath(pts);
  const last = pts[pts.length - 1];
  const first = pts[0];
  return `${line} L${last.x},${chartHeight} L${first.x},${chartHeight} Z`;
}
