import type { ChartBucket, UsagePeriod } from "../types/index.js";

const HOUR_KEY_RE = /^\d{2}$/;
const DATE_KEY_RE = /^(\d{4})-(\d{2})-(\d{2})$/;
const MONTH_KEY_RE = /^(\d{4})-(\d{2})$/;

function dayStamp(date: Date): number {
  return date.getFullYear() * 10_000 + (date.getMonth() + 1) * 100 + date.getDate();
}

function monthStamp(date: Date): number {
  return date.getFullYear() * 100 + (date.getMonth() + 1);
}

function parseHourKey(sortKey: string): number | null {
  if (!HOUR_KEY_RE.test(sortKey)) return null;

  const hour = Number.parseInt(sortKey, 10);
  return hour >= 0 && hour <= 23 ? hour : null;
}

function parseDayKey(sortKey: string): number | null {
  const match = DATE_KEY_RE.exec(sortKey);
  if (!match) return null;

  const [, yearText, monthText, dayText] = match;
  const year = Number.parseInt(yearText, 10);
  const month = Number.parseInt(monthText, 10);
  const day = Number.parseInt(dayText, 10);

  if (month < 1 || month > 12 || day < 1 || day > 31) return null;

  return year * 10_000 + month * 100 + day;
}

function parseMonthKey(sortKey: string): number | null {
  const match = MONTH_KEY_RE.exec(sortKey);
  if (!match) return null;

  const [, yearText, monthText] = match;
  const year = Number.parseInt(yearText, 10);
  const month = Number.parseInt(monthText, 10);

  if (month < 1 || month > 12) return null;

  return year * 100 + month;
}

function parseDateTimeKey(sortKey: string): number | null {
  // 原生日志和各平台 WebView 对无冒号的时区偏移支持不同，先统一为 ISO 格式。
  const timestamp = Date.parse(sortKey.replace(/([+-]\d{2})(\d{2})$/, "$1:$2"));
  return Number.isNaN(timestamp) ? null : timestamp;
}

/** 返回请求计入时间的左闭右开区间。滚动窗口两端和今天最后一格由后端实际查询边界裁切。 */
export function chartRequestWindow(key: string | undefined, range: [number, number], minutes?: number | null): [number, number] | null {
  if (!key) return null;
  let start: number;
  let end: number;
  if (key.includes("T")) {
    const time = parseDateTimeKey(key);
    if (time == null) return null;
    start = time / 1000;
    end = start + (minutes ?? 60) * 60;
  } else {
    const date = DATE_KEY_RE.exec(key) ?? MONTH_KEY_RE.exec(key);
    if (!date) return null;
    const year = Number(date[1]);
    const month = Number(date[2]) - 1;
    const day = Number(date[3] ?? 1);
    // 从本地日历取下一天，覆盖跨夏令时时长为 23 或 25 小时的日期。
    const local = new Date(year, month, day);
    if (local.getMonth() !== month || local.getDate() !== day) return null;
    start = local.getTime() / 1000;
    end = (date[3] ? new Date(year, month, day + 1) : new Date(year, month + 1, 1)).getTime() / 1000;
  }
  const since = Math.max(start, range[0]);
  const until = Math.min(end, range[1]);
  return since < until ? [since, until] : null;
}

export function shouldHideFutureBucket(
  sortKey: string | undefined,
  period: UsagePeriod,
  offset: number,
  now: Date = new Date(),
): boolean {
  if (!sortKey || offset !== 0) return false;

  switch (period) {
    case "5h": {
      const bucketTime = parseDateTimeKey(sortKey);
      return bucketTime != null ? bucketTime > now.getTime() : false;
    }
    case "day": {
      if (sortKey.includes("T")) {
        const time = parseDateTimeKey(sortKey);
        return time != null && time > now.getTime();
      }
      const bucketHour = parseHourKey(sortKey);
      return bucketHour != null ? bucketHour > now.getHours() : false;
    }
    case "week":
    case "month": {
      const bucketDay = parseDayKey(sortKey);
      return bucketDay != null ? bucketDay > dayStamp(now) : false;
    }
    case "year": {
      const bucketMonth = parseMonthKey(sortKey);
      return bucketMonth != null ? bucketMonth > monthStamp(now) : false;
    }
  }
}

export function filterVisibleChartBuckets(
  buckets: ChartBucket[],
  period: UsagePeriod,
  offset: number,
  now: Date = new Date(),
): ChartBucket[] {
  return buckets.filter((bucket) => !shouldHideFutureBucket(bucket.sort_key, period, offset, now));
}

/** 柱图取等宽区间的中心，折线图两端对齐绘图区，单点始终居中。 */
export function bucketCenter(index: number, count: number, line: boolean): number {
  if (count <= 1) return 0.5;
  return line ? index / (count - 1) : (index + 0.5) / count;
}

/** 按可用宽度均匀取刻度。窄窗也保留实际时段的起止标签。 */
export function getXAxisTicks(buckets: Pick<ChartBucket, "label">[], width: number, line: boolean) {
  const count = buckets.length;
  const visible = Math.min(count, Math.max(2, Math.floor(width / 70)));
  return Array.from({ length: visible }, (_, tick) => {
    const index = Math.round(tick * (count - 1) / Math.max(1, visible - 1));
    return { label: buckets[index].label, position: bucketCenter(index, count, line) };
  });
}
