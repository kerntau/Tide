import { isEnglish } from "../i18n/language.js";
import { formatPriceAmount } from "../utils/tokenCount.js";

import CNY_RATE from "../../../src-tauri/src/monitor/cnyRate.json";

export type Usage = {
  input: number;
  output: number;
  cache_read: number;
  cache_write: number;
  reasoning: number;
  messages: number;
  cost: number | null;
};

export type ModelUsage = {
  model: string;
  provider?: string | null;
  agents: string[];
  hour: Usage;
  today: Usage;
  all: Usage;
  cache_hit_rate: number | null;
};

export type ProcessInfo = {
  pid: number;
  parent_pid: number | null;
  child_count: number;
  started_at: number;
  cpu_percent: number | null;
  memory_bytes: number;
  tcp_connections: number | null;
};

export type Timing = { samples: number; estimated?: number; mean_ms: number | null; };

export type PerformanceRow = {
  agent: string;
  model: string;
  provider: string | null;
  throughput: number;
  cost_per_minute: number | null;
  latency: Timing;
  first_token: Timing;
  turn: Timing;
  successes: number;
  prior_cost_per_minute: number | null;
  cost_spike: boolean;
  outcomes: number;
  success_rate: number | null;
  errors: number;
  slow: number;
  retries: number;
  limited: number;
  timeouts: number;
};

export const activityLabels = {
  active: "有活动", working: "处理中", tool: "工具调用", waiting: "等待确认",
  completed: "本轮完成", interrupted: "已中断", retry: "重试中", limited: "已限流",
  timeout: "超时", error: "出错", quiet: "长时间无更新", idle: "空闲",
} as const;

/** 从计费分组追溯时沿用原始计费字段，不能把显示名当搜索词。 */
export type BandFilter = {
  effort: string | null;
  rate: NonNullable<RequestRow["rate"]> | null;
  issue: RequestRow["price_issue"] | null;
};

/** 时间区间以本地日志的计入时间为准，起始秒包含在内，截止秒不包含。 */
export type RequestWindow = {
  band?: BandFilter;
  bucket?: string;
  since: number;
  until: number;
  agent: string;
  session?: string;
  model?: string;
  issue?: string;
};

export type UsageSample = {
  stream?: number;
  ts: number;
  output: number;
  input_total: number;
  cache_read: number;
};

/** 只传报警事实，切换语言不需要重新采样。 */
export type AgentAlert =
  | { kind: "no_activity" }
  | ({ kind: "performance" } & Pick<PerformanceRow,
      "model" | "provider" | "errors" | "retries" | "limited" | "timeouts" | "cost_spike">);

export type AgentSnapshot = {
  minute: Usage;
  samples: UsageSample[];
  process_details: ProcessInfo[];
  trend?: TrendBucket[];
  id: string;
  name: string;
  /** 是否有 token 用量解析器；false 表示目前只有进程识别。 */
  parser: boolean;
  running: boolean;
  processes: number;
  sessions: number;
  throughput: number;
  last_activity: number | null;
  today: Usage;
  hour: Usage;
  all: Usage;
  models: ModelUsage[];
  alerts: AgentAlert[];
};

export type SessionSnapshot = {
  stream?: number;
  response_ms?: number;
  minute: Usage;
  last_request?: RequestRow | null;
  context?: { used: number; limit: number; } | null;
  has_requests?: boolean;
  activity: keyof typeof activityLabels;
  first_activity: number;
  pid: number | null;
  provider: string | null;
  throughput: number;
  latency_ms: number | null;
  first_token_ms: number | null;
  turn_ms: number | null;
  id: string;
  agent: string;
  model: string | null;
  project: string | null;
  last_activity: number;
  today: Usage;
};

export type TrendBucket = {
  minute: number;
  output_tokens: number;
  throughput: number;
  sessions: number;
};

/** 本地会话中的单次模型响应。 */
export type RequestRow = {
  index: number;
  model?: string;
  long_write?: number;
  rate?: {
    input: number;
    output: number;
    read: number;
    write: number;
    long_write: number;
    cny: boolean;
    service: "standard" | "fast" | "priority" | "ultrafast" | "batch" | "flex";
    reference?: "alias" | "agent" | "baseline" | "family" | "standard" | "short";
    threshold: number | null;
    tier: "standard" | "long" | "peak" | "off_peak";
  };
  reference_model?: string;
  price_issue?: "unknown_model" | "turn_length" | "service";
  day: string;
  turn_summary?: boolean;
  time_ms: number;
  recorded_at?: number;
  protocol: string | null;
  agent: string;
  session: string;
  project: string | null;
  requested: string | null;
  sent: string | null;
  actual: string | null;
  display_model?: string | null;
  context?: SessionSnapshot["context"];
  provider: string | null;
  effort: string | null;
  usage: Usage;
  first_ms: number | null;
  duration_ms: number | null;
  estimated: boolean;
  speed: number | null;
  status: number | null;
  activity: keyof typeof activityLabels;
};

/** 与 Rust 端的筛选范围一致，时间边界按用量写入秒数计算。 */
export type HistoryQuery = {
  band?: BandFilter;
  end: number; recent: boolean; since: number; until: number; day: string;
  agent: string; model: string; session: string; issue: string; split: boolean;
  search: string; sort: string; descending: boolean;
};

/** 明细仅传输当前页、聚合结果和至多 48 个会话分段。 */
export type HistoryPage = {
  count: number;
  page: number;
  rows: RequestRow[];
  agents: string[];
  models: string[];
  issues: Record<"failed" | "retry" | "timeout" | "limited" | "slow" | "unpriced" | "reference", number>;
  trace: { time: number; count: number; index: number; tokens: number; errors: number; slow: number }[];
  totals: {
    total: number; input: number; read: number; output: number;
    cost: number | null; speed: number | null; burn: number | null;
    priced: number; billable: number; first: number | null; last: number | null;
    top: [string, number][]; byTier: [NonNullable<RequestRow["rate"]>, number, number][];
  };
};

export type DailyUsage = {
  day: string;
  records: number;
  agent: string;
  sessions: number;
  usage: Usage;
};

export type Snapshot = {
  model_hints?: Record<string, string>;
  history_count: number;
  history_revision: number;
  daily: DailyUsage[];
  requests: RequestRow[];
  now: number;
  totals: {
    running_agents: number;
    processes: number;
    sessions: number;
    throughput: number;
    today: Usage;
    hour: Usage;
    all: Usage;
    cache_hit_rate: number | null;
  };
  agents: AgentSnapshot[];
  models: ModelUsage[];
  active_sessions: SessionSnapshot[];
  inactive_sessions: SessionSnapshot[];
  performance: PerformanceRow[];
  trend: TrendBucket[];
  warnings: string[];
  backfill: { done: boolean; total: number; remaining: number; };
};

export const AGENT_NAMES: Record<string, string> = {
  "claude-code": "Claude Code",
  "claude-desktop": "Claude Desktop",
  codex: "Codex",
  kimi: "Kimi Code",
  gemini: "Gemini CLI",
  cursor: "Cursor",
  pi: "Pi",
  "pi-desktop": "Pi Desktop",
  minimax: "MiniMax Code",
  dsh: "DeepSeek Harness",
  antigravity: "Antigravity",
  copilot: "GitHub Copilot",
  "qoder-cn": "Qoder CN",
  t3: "T3 Code",
  mimocode: "Xiaomi MiMo",
};

/** 读取本机来源的展示名，兼容新加入的 Agent。 */
export function agentName(id: string): string {
  return AGENT_NAMES[id] ?? id;
}

/** 输入、输出和缓存读写按互斥项相加，推理已计入输出。 */
export function totalTokens(usage: Usage): number {
  return usage.input + usage.output + usage.cache_read + usage.cache_write;
}

export { formatTokens as fmtCompact } from "../utils/tokenCount.js";

const integerFormat = new Intl.NumberFormat("zh-CN");

/** 按中文地区规则添加千分位。 */
export function fmtInt(n: number): string {
  return integerFormat.format(Math.round(n));
}

export { CNY_RATE };

export type Currency = "USD" | "CNY";

/** 按同一参考汇率展示各视图的美元费用。 */
export function fmtCost(cost: number | null, currency: Currency): string {
  if (cost == null) return "—";
  const amount = currency === "CNY" ? cost * CNY_RATE : cost;
  const symbol = currency === "CNY" ? "¥" : "$";
  if (amount > 0 && amount < 0.000005) return "<" + symbol + "0.00001";
  return symbol + formatPriceAmount(amount, amount > 0 && amount < 0.001 ? 5 : amount > 0 && amount < 1 ? 3 : 2);
}

/** 将 0 至 1 的比例换算为百分比。 */
export { formatRatio as fmtPercent } from "../utils/tokenCount.js";

/** 以采样时间为基准展示距离上次活动的时长。 */
export function fmtAgo(ts: number, now: number): string {
  const seconds = Math.max(0, now - ts);
  if (seconds < 1) return isEnglish() ? "Just now" : "刚刚";
  if (isEnglish()) {
    if (seconds < 60) return seconds + "s ago";
    if (seconds < 3600) return Math.floor(seconds / 60) + "m ago";
    if (seconds < 86400) return Math.floor(seconds / 3600) + "h ago";
    return Math.floor(seconds / 86400) + "d ago";
  }
  if (seconds < 60) return `${seconds} 秒前`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)} 分钟前`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} 小时前`;
  return `${Math.floor(seconds / 86400)} 天前`;
}

const localClock = new Intl.DateTimeFormat("zh-CN", {
  hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23",
});

/** 按本地时区显示以秒为单位的 Unix 时间戳。 */
export function fmtTime(ts: number): string {
  return localClock.format(ts * 1000);
}

/** 耗时满一分钟时改用分秒或时分，紧凑模式用于请求表格。 */
export function fmtLatency(ms: number | null, compact = false): string {
  if (ms == null) return "—";
  if (ms < 1000) return Math.round(ms) + " ms";
  if (ms >= 60_000) {
    const value = fmtDuration(Math.round(ms / 1000));
    return compact ? value.replaceAll(" ", "") : value;
  }
  const seconds = Number((ms / 1000).toFixed(compact && ms < 10_000 ? 1 : compact ? 0 : 2));
  return seconds + (isEnglish() ? " s" : " 秒");
}

/** 将运行时长按秒、分或小时显示。 */
export function fmtDuration(seconds: number): string {
  if (isEnglish()) {
    if (seconds < 60) return Math.max(0, seconds) + "s";
    if (seconds < 3600) return Math.floor(seconds / 60) + "m " + seconds % 60 + "s";
    return Math.floor(seconds / 3600) + "h " + Math.floor(seconds % 3600 / 60) + "m";
  }
  if (seconds < 60) return Math.max(0, seconds) + " 秒";
  if (seconds < 3600) return Math.floor(seconds / 60) + " 分 " + seconds % 60 + " 秒";
  return Math.floor(seconds / 3600) + " 小时 " + Math.floor(seconds % 3600 / 60) + " 分";
}

/** 按二进制单位显示进程常驻内存。 */
export function fmtMemory(bytes: number): string {
  const mib = bytes / 1048576;
  return mib < 1024 ? mib.toFixed(1) + " MiB" : (mib / 1024).toFixed(2) + " GiB";
}
