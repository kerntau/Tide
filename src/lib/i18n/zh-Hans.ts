import type { Messages } from "./messages.js";

/** Chart bucket times: "15时", "12月1日", "12月". */
function zhBucketLabel(label: string, sortKey: string | undefined): string {
  // Device buckets carry the device name in both fields.
  if (!sortKey || sortKey === label) return label;
  const hour = /^(?:\d{4}-\d{2}-\d{2}T)?(\d{2})(?::|$)/.exec(sortKey);
  if (hour) return `${Number(hour[1])}时`;
  const date = /^\d{4}-(\d{2})(?:-(\d{2}))?$/.exec(sortKey);
  if (!date) return label;
  return `${Number(date[1])}月${date[2] ? `${Number(date[2])}日` : ""}`;
}

export const zhHans = {
  common: {
    free: "免费",
    unpriced: "未计价",
    partialCost: (known) => "≥" + known,
  },

  time: {
    dayLabel: (d) => `${d.year}年${d.month}月${d.day}日`,
    spanLabel: (start, end) => {
      const from = `${start.year}年${start.month}月${start.day}日`;
      if (start.year !== end.year) return `${from} \u2013 ${end.year}年${end.month}月${end.day}日`;
      if (start.month !== end.month) return `${from} \u2013 ${end.month}月${end.day}日`;
      return `${from} \u2013 ${end.day}日`;
    },
    monthLabel: (d) => `${d.year}年${d.month}月`,
    yearLabel: (year) => `${year}年`,
    rangeLabel: (start, end) =>
      `${start.year}年${start.month}月${start.day}日 \u2013 ${end.year}年${end.month}月${end.day}日`,
  },

  popover: {
    tabLast5h: "近 5 小时",
    tabToday: "今日",
    tabWeekToDate: "本周至今",
    tabMonthToDate: "本月至今",
    tabYearToDate: "今年至今",
    previousPeriodAria: "上一周期",
    currentPeriodAria: "回到当前周期",
    nextPeriodAria: "下一周期",
  },

  metrics: {
    models: (_n) => "个模型",
    perMillion: "每百万",
    projected: "预计",
    perHour: "/小时",
    cache: "缓存",
    burnRateTitle: "当前消耗速度",
    projectedTitle: "按当前速度，这个5小时窗口的预计费用",
    modelsTitle: "本时段用过的模型",
    perMillionTitle: "每百万 Token 的平均费用",
    inputTokensTitle: (n) => `输入 Token：${n}`,
    outputTokensTitle: (n) => `输出 Token：${n}`,
    cacheTokensTitle: (n) => `缓存读写：${n}`,
  },

  breakdown: {
    projects: "项目",
    noProject: "无项目",
    noWorkingDirectory: "没有工作目录的会话",
    subagentShare: (pct) => `子代理占 ${pct}%`,
    models: "模型",
  },

  chart: {
    aria: "用量图表",
    nounModel: "模型",
    nounProject: "项目",
    showCost: "显示费用",
    showTokens: "显示 Token",
    byModel: "按模型",
    byProject: "按项目",
    showBar: "显示柱状图",
    showLine: "显示折线图",
    showPie: "显示饼图",
    total: "合计",
    showTotalLine: "显示合计线",
    hideTotalLine: "隐藏合计线",
    noData: "暂无数据",
    otherProjects: "其他项目",
    bucketLabel: (label, sortKey) => zhBucketLabel(label, sortKey),
    shareAria: (byTokens, noun) => `按${noun}的${byTokens ? " Token " : "费用"}占比`,
  },
} satisfies Messages;
