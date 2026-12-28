/** 月份从 1 开始的本地日历日期。 */
export interface DateParts {
  year: number;
  month: number;
  day: number;
}

/** 两种语言共用的看板字段和格式化函数。 */
export interface Messages {
  common: {
    free: string;
    unpriced: string;
    partialCost: (known: string) => string;
  };

  time: {
    dayLabel: (date: DateParts) => string;
    spanLabel: (start: DateParts, end: DateParts) => string;
    monthLabel: (date: DateParts) => string;
    yearLabel: (year: number) => string;
    rangeLabel: (start: DateParts, end: DateParts) => string;
  };

  popover: {
    tabLast5h: string;
    tabToday: string;
    tabWeekToDate: string;
    tabMonthToDate: string;
    tabYearToDate: string;
    previousPeriodAria: string;
    currentPeriodAria: string;
    nextPeriodAria: string;
  };

  metrics: {
    models: (n: number) => string;
    perMillion: string;
    projected: string;
    perHour: string;
    cache: string;
    burnRateTitle: string;
    projectedTitle: string;
    modelsTitle: string;
    perMillionTitle: string;
    inputTokensTitle: (n: string) => string;
    outputTokensTitle: (n: string) => string;
    cacheTokensTitle: (n: string) => string;
  };

  breakdown: {
    projects: string;
    noProject: string;
    noWorkingDirectory: string;
    subagentShare: (pct: string) => string;
    models: string;
  };

  chart: {
    aria: string;
    nounModel: string;
    nounProject: string;
    showCost: string;
    showTokens: string;
    byModel: string;
    byProject: string;
    showBar: string;
    showLine: string;
    showPie: string;
    total: string;
    showTotalLine: string;
    hideTotalLine: string;
    noData: string;
    otherProjects: string;
    bucketLabel: (label: string, sortKey: string | undefined) => string;
    shareAria: (byTokens: boolean, noun: string) => string;
  };
}
