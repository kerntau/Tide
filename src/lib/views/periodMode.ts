import type { Messages } from "../i18n/messages.js";
import type { UsagePeriod } from "../types/index.js";

/** 时间筛选与本地统计的五个时间范围一一对应。 */
export function periodTabs(t: Messages): Array<{ value: UsagePeriod; label: string }> {
  const p = t.popover;
  return [
    { value: "5h", label: p.tabLast5h },
    { value: "day", label: p.tabToday },
    { value: "week", label: p.tabWeekToDate },
    { value: "month", label: p.tabMonthToDate },
    { value: "year", label: p.tabYearToDate },
  ];
}
