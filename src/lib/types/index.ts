export type UsageProvider = string;
export type UsagePeriod = "5h" | "day" | "week" | "month" | "year";

export interface UsagePayload {
  unpriced_tokens?: number;
  reference_tokens?: number;
  reference_cost?: number;
  total_cost: number;
  total_tokens: number;
  session_count: number;
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  cache_write_5m_tokens: number;
  cache_write_1h_tokens: number;
  chart_buckets: ChartBucket[];
  agent_chart_buckets?: ChartBucket[];
  project_available?: boolean;
  request_window?: [number, number] | null;
  bucket_minutes?: number | null;
  model_breakdown: ModelSummary[];
  active_block: ActiveBlock | null;
  /** English date bar text; `period_range` carries the dates for other languages. */
  period_label: string;
  /** Absent for the 5h view and for payloads cached by older builds. */
  period_range?: PeriodRange | null;
  has_earlier_data: boolean;
  project_stats?: ProjectUsage[] | null;
  /** chart_buckets split by project (`project:<root>`, `project:none`, `project:other`). */
  project_chart_buckets?: ChartBucket[] | null;
}

/** How a period's dates are written; mirrors `PeriodRangeKind` in `models.rs`. */
export type PeriodRangeKind = "day" | "span" | "month" | "year" | "range";

/** Inclusive local dates (`YYYY-MM-DD`) behind `UsagePayload.period_label`. */
export interface PeriodRange {
  kind: PeriodRangeKind;
  start: string;
  end: string;
}

export interface ChartBucket {
  label: string;
  sort_key?: string;
  total: number;
  segments: ChartSegment[];
}

export interface ChartSegment {
  model: string;
  model_key: string;
  cost: number;
  tokens: number;
  pricing_available?: boolean;
}

/** 仅汇总相同来源、型号、推理强度、服务档和上下文档的请求。 */
export interface ModelRateSummary {
  agent: string;
  effort: string | null;
  confirmed: number;
  reference_model?: string;
  rate: import("../monitor/types").RequestRow["rate"] | null;
  issue: import("../monitor/types").RequestRow["price_issue"] | null;
  count: number;
  tokens: number;
  cost: number;
}

export interface ModelSummary {
  rates?: ModelRateSummary[];
  provider?: string;
  display_name: string;
  model_key: string;
  cost: number;
  tokens: number;
  pricing_available?: boolean;
}

export interface ActiveBlock {
  cost: number;
  burn_rate_per_hour: number;
  projected_cost: number;
  is_active: boolean;
}

/** One conversation; subagent work is folded in (`subagent_cost`). */
export interface SessionUsage {
  key: string;
  title: string | null;
  cost: number;
  tokens: number;
  subagent_cost: number;
  last_active: string;
}

/** Claude/Codex cost by git repository; `path` null = no working directory. */
export interface ProjectUsage {
  path: string | null;
  name: string;
  cost: number;
  tokens: number;
  session_count: number;
  /** 按费用降序返回全部会话，展开项目时按当前指标排列并分页。 */
  sessions: SessionUsage[];
}

export type FloatBallExpandDirection = "left" | "right";
