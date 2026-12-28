import { intlLocale } from "../i18n/language.js";

/** 与本地采集器一致，开始秒计入，结束秒不计入。 */
export type TimeWindow = [number, number];

/** 日期运算使用日历天，不能给本地午夜直接加 24 小时。 */
export function shiftDay(day: string, delta: number) {
  const date = new Date(day);
  date.setUTCDate(date.getUTCDate() + delta);
  return date.toISOString().slice(0, 10);
}

/** 选择器按本地墙上时间输入。拒绝非法日期和夏令时跳过的分钟。 */
export function localWindow(first: string, last: string, from = "00:00", to = "23:59"): TimeWindow | null {
  function local(day: string, time: string) {
    const date = new Date(day + "T" + time);
    if (!Number.isFinite(date.getTime()) || date.toLocaleDateString("sv-SE") !== day ||
        date.toTimeString().slice(0, 5) !== time) return NaN;
    return date.getTime() / 1000;
  }
  const start = local(first, from);
  // 截止分钟包含整分钟。全天取次日零点，跨夏令时时仍按自然日计。
  const end = to === "23:59" && last && Number.isFinite(Date.parse(last))
    ? new Date(shiftDay(last, 1) + "T00:00").getTime() / 1000
    : local(last, to) + 60;
  return start >= 0 && start < end ? [start, end] : null;
}

/** 把查询边界还原成日期选择器里的首尾两分钟。 */
export function windowFields([start, end]: TimeWindow) {
  const a = new Date(start * 1000);
  const b = new Date((end - 1) * 1000);
  return {
    first: a.toLocaleDateString("sv-SE"), last: b.toLocaleDateString("sv-SE"),
    from: a.toTimeString().slice(0, 5), to: b.toTimeString().slice(0, 5),
  };
}

/** 在紧凑空间保留跨年信息和精确到分钟的边界。 */
export function windowLabel(window: TimeWindow) {
  const { first, last, from, to } = windowFields(window);
  const full = from === "00:00" && to === "23:59";
  const dates = new Intl.DateTimeFormat(intlLocale(), {
    year: full || first.slice(0, 4) !== last.slice(0, 4) ? "numeric" : undefined,
    month: "short", day: "numeric", ...(!full && first !== last
      ? { hour: "2-digit", minute: "2-digit", hourCycle: "h23" } as const : {}),
  });
  const text = dates.formatRange(window[0] * 1000, (window[1] - 1) * 1000);
  return full || first !== last ? text : text + " · " + (from === to ? from : from + "–" + to);
}
