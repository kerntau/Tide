import type { DateParts, Messages } from "./messages.js";

const MONTHS = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];

/** Full month name, as chrono's `%B`. */
const month = (d: DateParts) => MONTHS[d.month - 1];
/** "Nov 24", as chrono's `%b %-d`. */
const shortDay = (d: DateParts) => `${month(d).slice(0, 3)} ${d.day}`;

export const en = {
  common: {
    free: "Free",
    unpriced: "Unpriced",
    partialCost: (known) => "≥" + known,
  },

  time: {
    dayLabel: (d) => `${month(d)} ${d.day}, ${d.year}`,
    spanLabel: (start, end) => {
      if (start.year !== end.year) return `${shortDay(start)}, ${start.year} \u2013 ${shortDay(end)}, ${end.year}`;
      if (start.month !== end.month) return `${shortDay(start)} \u2013 ${shortDay(end)}, ${end.year}`;
      return `${shortDay(start)} \u2013 ${end.day}, ${end.year}`;
    },
    monthLabel: (d) => `${month(d)} ${d.year}`,
    yearLabel: (year) => `${year}`,
    rangeLabel: (start, end) => `${shortDay(start)}, ${start.year} \u2013 ${shortDay(end)}, ${end.year}`,
  },

  popover: {
    tabLast5h: "Last 5h",
    tabToday: "Today",
    tabWeekToDate: "This week",
    tabMonthToDate: "This month",
    tabYearToDate: "This year",
    previousPeriodAria: "Previous period",
    currentPeriodAria: "Return to current period",
    nextPeriodAria: "Next period",
  },

  metrics: {
    models: (n) => (n === 1 ? "model" : "models"),
    perMillion: "per 1M",
    projected: "projected",
    perHour: "/h",
    cache: "cache",
    burnRateTitle: "Current burn rate",
    projectedTitle: "Cost of this 5-hour block if the current rate holds",
    modelsTitle: "Models used in this period",
    perMillionTitle: "Average cost per million tokens",
    inputTokensTitle: (n) => `Input tokens: ${n}`,
    outputTokensTitle: (n) => `Output tokens: ${n}`,
    cacheTokensTitle: (n) => `Cache reads and writes: ${n}`,
  },

  breakdown: {
    projects: "Projects",
    noProject: "No project",
    noWorkingDirectory: "Sessions with no working directory",
    subagentShare: (pct) => `${pct}% subagents`,
    models: "Models",
  },

  chart: {
    aria: "Usage chart",
    nounModel: "model",
    nounProject: "project",
    showCost: "Show cost",
    showTokens: "Show tokens",
    byModel: "By model",
    byProject: "By project",
    showBar: "Show bar chart",
    showLine: "Show line chart",
    showPie: "Show pie chart",
    total: "Total",
    showTotalLine: "Show the total line",
    hideTotalLine: "Hide the total line",
    noData: "No data",
    otherProjects: "Other projects",
    bucketLabel: (label, _sortKey) => label,
    shareAria: (byTokens, noun) => `${byTokens ? "Token" : "Cost"} share by ${noun}`,
  },
} satisfies Messages;
