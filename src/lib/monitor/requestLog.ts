// 由 CC Switch 的 requestLogColumns.ts 适配。列顺序、固定列与个人偏好共用一个定义。
import { type RequestRow, type Usage, activityLabels, totalTokens, fmtInt } from "./types";

export const REQUEST_LOG_COLUMNS = [
  { id: "time", label: "时间", defaultVisible: true, locked: true },
  { id: "app", label: "Agent", defaultVisible: true },
  { id: "model", label: "模型", defaultVisible: true },
  { id: "requested", label: "请求模型", defaultVisible: false },
  { id: "sent", label: "发送模型", defaultVisible: false },
  { id: "actual", label: "实际模型", defaultVisible: false },
  { id: "provider", label: "供应商 · 协议", defaultVisible: true, minWidth: 1130 },
  { id: "effort", label: "推理强度", defaultVisible: true, minWidth: 1330 },
  { id: "total", label: "总 Token", defaultVisible: true },
  { id: "input", label: "输入", defaultVisible: true },
  { id: "output", label: "输出", defaultVisible: true },
  { id: "cache_write", label: "缓存写入", defaultVisible: true, minWidth: 1230 },
  { id: "cache_read", label: "缓存读取", defaultVisible: true, minWidth: 930 },
  { id: "hitRate", label: "命中率", defaultVisible: true },
  { id: "cost", label: "费用", defaultVisible: true },
  { id: "first_ms", label: "首字耗时", defaultVisible: true, minWidth: 1020 },
  { id: "duration_ms", label: "耗时", defaultVisible: true },
  { id: "speed", label: "速度", defaultVisible: true, minWidth: 850 },
  { id: "status", label: "状态", defaultVisible: true },
] as const;

export type RequestLogColumnId = (typeof REQUEST_LOG_COLUMNS)[number]["id"];

const isLocked = (column: (typeof REQUEST_LOG_COLUMNS)[number]) =>
  "locked" in column && column.locked;

const PINNABLE_LEADING: ReadonlySet<RequestLogColumnId> = new Set([
  "time",
  "app",
]);

/**
 * 横向滚动时固定在左侧的列：前两列里是时间或应用的那几列，从第一列起连续地算
 * （时间、应用都在前两位就两列都固定；应用被关掉时只固定时间）。
 */
export function requestLogPinnedStart(
  columns: RequestLogColumnId[],
): RequestLogColumnId[] {
  const pinned: RequestLogColumnId[] = [];
  for (const id of columns.slice(0, 2)) {
    if (!PINNABLE_LEADING.has(id)) break;
    pinned.push(id);
  }
  return pinned;
}

/** 菜单里能开关的列（不含时间列） */
export const TOGGLEABLE_REQUEST_LOG_COLUMNS = REQUEST_LOG_COLUMNS.filter(
  (column) => !isLocked(column),
);

function defaultVisible(column: (typeof REQUEST_LOG_COLUMNS)[number], width: number) {
  return column.defaultVisible && (!("minWidth" in column) || width >= column.minWidth);
}

/** 用户手选的列优先；其他列随表格宽度自动调整。 */
export function resolveRequestLogColumns(
  overrides: Record<string, boolean> | undefined,
  width = Infinity,
): RequestLogColumnId[] {
  return REQUEST_LOG_COLUMNS.filter((column) => {
    if (isLocked(column)) return true;
    const override = overrides?.[column.id];
    return typeof override === "boolean" ? override : defaultVisible(column, width);
  }).map((column) => column.id);
}

/** 改一列：和默认值相同就把这条覆盖删掉，设置里只留真正改过的 */
export function setRequestLogColumn(
  overrides: Record<string, boolean> | undefined,
  id: RequestLogColumnId,
  visible: boolean,
  width = Infinity,
): Record<string, boolean> {
  const column = REQUEST_LOG_COLUMNS.find((c) => c.id === id);
  const next = { ...overrides };
  if (!column || isLocked(column)) return next;
  if (visible === defaultVisible(column, width)) {
    delete next[id];
  } else {
    next[id] = visible;
  }
  return next;
}

/** 按中文单位显示大额用量，保留跨单位舍入。 */
export function formatChineseNumber(
  value: number,
  { decimals = 1 }: { decimals?: number; } = {},
) {
  const n = Number(String(value));
  if (!Number.isFinite(n)) return "-";
  const sign = n < 0 ? "-" : "";
  const abs = Math.abs(n);
  const safeDecimals = Math.max(0, Math.min(6, Math.floor(decimals)));

  if (abs < 10000) return `${sign}${String(abs)}`;

  const formatWithSuffix = (val: number, suffix: string) => {
    const fixed = val.toFixed(safeDecimals);
    const normalized = Number(fixed).toString();
    return `${sign}${normalized}${suffix}`;
  };

  if (abs >= 1e12) {
    return formatWithSuffix(abs / 1e12, "万亿");
  }

  if (abs >= 1e8) {
    const yiValue = abs / 1e8;
    const roundedYi = Number(yiValue.toFixed(safeDecimals));
    if (roundedYi >= 10000) {
      return formatWithSuffix(roundedYi / 10000, "万亿");
    }
    return `${sign}${roundedYi.toString()}亿`;
  }

  const wanValue = abs / 10000;
  const roundedWan = Number(wanValue.toFixed(safeDecimals));
  if (roundedWan >= 10000) {
    return formatWithSuffix(roundedWan / 10000, "亿");
  }
  return formatWithSuffix(roundedWan, "万");
}

/** CC Switch 的命中率口径，缓存写入也属于可缓存输入。 */
export function hitRatio(usage: Pick<Usage, "input" | "cache_read" | "cache_write">) {
  const { input, cache_read, cache_write } = usage;
  const cacheable = input + cache_read + cache_write;
  return cacheable ? cache_read / cacheable : null;
}

/** 百分比保留两位小数，部分命中时避免舍入为全命中。 */
export function hitRate(usage: Pick<Usage, "input" | "cache_read" | "cache_write">) {
  const ratio = hitRatio(usage);
  if (ratio == null) return "—";
  const percent = ratio * 100;
  return (percent < 100 ? Math.min(99.99, percent) : 100).toFixed(2) + "%";
}

/** 优先使用采样器归一化的计费型号，原始请求和响应名称仍可在详情查看。 */
export function requestModel(row: RequestRow): string {
  return row.model || row.actual || row.sent || row.requested || "";
}

const tiers = { standard: "标准", long: "长上下文", peak: "高峰时段", off_peak: "空闲时段" };
const services = { standard: "", fast: "快速", ultrafast: "超快速", batch: "批量", flex: "弹性" };

/** 使用后端已经匹配的档位，界面不再按模型名推算费率。 */
export function priceBand(rate: RequestRow["rate"]) {
  if (!rate) return "未计价";
  const service = services[rate.service];
  const tier = rate.tier === "standard" && rate.threshold ? "短上下文" : tiers[rate.tier];
  return service ? (tier === "标准" ? service : tier + " · " + service) : tier;
}

/** 说明当前档位采用的输入总量或时间规则。 */
export function priceRule(rate: RequestRow["rate"], input: number, turn: boolean) {
  if (rate?.threshold) {
    const sign = rate.tier === "long" ? ">" : "≤";
    return (turn ? "整轮输入" : "本次输入") + "（含缓存）" + fmtInt(input) + " " + sign + " " + fmtInt(rate.threshold) + " Token";
  }
  if (rate?.tier === "peak" || rate?.tier === "off_peak") {
    return "按记录时间计价。北京时间周一至周五 09:00–12:00、14:00–18:00 为高峰，法定节假日除外。";
  }
  return "";
}

/** 区分缺少单价与缺少确定档位所需的逐笔记录。 */
export function priceIssue(issue: RequestRow["price_issue"]) {
  if (issue === "turn_length") return "仅有整轮输入合计，无法判断每次请求是否超过长上下文阈值。";
  if (issue === "service") return "该模型的服务档位暂无对应的官方单价。";
  return "未匹配到官方单价，仅统计用量。";
}

/** 按原币列出互斥的计费项，长时写入是总写入的子集，推理已计入输出。 */
export function feeLines(row: RequestRow) {
  if (!row.rate) return [];
  const { usage, rate } = row;
  const long = Math.min(row.long_write ?? 0, usage.cache_write);
  const openai = requestModel(row).startsWith("gpt-");
  const shortName = rate.write === rate.long_write ? "缓存写入" : openai ? "写入 30 分钟" : "写入 5 分钟";
  return [
    { name: "新输入", count: usage.input, price: rate.input },
    { name: "缓存读取", count: usage.cache_read, price: rate.read },
    { name: shortName, count: usage.cache_write - long, price: rate.write },
    { name: openai ? "写入 12 小时" : "写入 1 小时", count: long, price: rate.long_write },
    { name: "输出", count: usage.output, price: rate.output },
  ].filter((line) => line.count > 0);
}

/** 明细优先显示客户端记录的型号与档位，计费和汇总仍按规范型号分组。 */
export function displayModel(row: RequestRow) {
  const actual = row.agent === "antigravity" ? row.actual : null;
  return row.display_model || modelName(actual || requestModel(row));
}

/** 显示反重力记录的 API 供应商，保留原始标识用于筛选。 */
export function providerName(id: string | null) {
  if (id === "google-gemini") return "Google Gemini";
  if (id === "anthropic-vertex") return "Anthropic · Vertex AI";
  return id;
}

/** 同名模型只列一次，保留请求、转发和实际返回的差异。 */
export function modelRoute(row: RequestRow) {
  const labels = new Map<string, string[]>();
  for (const [stage, value] of [["请求", row.requested], ["发送", row.sent], ["实际", row.actual]]) {
    if (!stage || !value) continue;
    const stages = labels.get(value) ?? [];
    stages.push(stage);
    labels.set(value, stages);
  }
  if (!labels.size && row.model) labels.set(row.model, []);
  return Array.from(labels, ([model, stages]) => ({
    model,
    label: stages.length === 3 || !stages.length ? "模型" : stages.join("、") + "模型",
  }));
}

/** 模型筛选和费用排名共用同一展示维度。 */
export function modelGroup(row: RequestRow, splitProviders: boolean): string {
  const model = requestModel(row) || "未知模型";
  return splitProviders ? model + " · " + (row.provider || "未知供应商") : model;
}

/** 仅有计时的记录参与速度与消耗率。计价覆盖率不计未产生用量的错误事件。 */
export function requestTotals(rows: RequestRow[], splitProviders = false) {
  let ms = 0;
  let timedTokens = 0;
  let output = 0;
  let generationSeconds = 0;
  let total = 0;
  let cost = 0;
  let priced = 0;
  let billable = 0;
  const spend = new Map<string, number>();
  const bands = new Map<string, { count: number; cost: number }>();
  for (const row of rows) {
    const tokens = totalTokens(row.usage);
    total += tokens;
    if (row.duration_ms && row.usage.messages) {
      ms += row.duration_ms;
      timedTokens += tokens;
    }
    // 用明细已有速度还原各次生成用时，避免将等待首字的时间重复计入。
    if (row.speed != null && row.speed > 0 && row.usage.messages) {
      output += row.usage.output;
      generationSeconds += row.usage.output / row.speed;
    }
    if (!row.usage.messages) continue;
    billable++;
    if (row.usage.cost == null) continue;
    if (row.rate) {
      const band = priceBand(row.rate);
      const bucket = bands.get(band) ?? { count: 0, cost: 0 };
      bucket.count++;
      bucket.cost += row.usage.cost;
      bands.set(band, bucket);
    }
    const name = modelGroup(row, splitProviders);
    spend.set(name, (spend.get(name) ?? 0) + row.usage.cost);
    cost += row.usage.cost;
    priced++;
  }
  // CodeBurn spend-flow 的费用排序和长尾合并，按本次筛选的模型展示。
  const sorted = [...spend.entries()].sort(([a, x], [b, y]) => y - x || a.localeCompare(b));
  const top = sorted.slice(0, 8);
  const rest = sorted.slice(8).reduce((sum, [, value]) => sum + value, 0);
  if (rest > 0) top.push(["其他", rest]);
  const byTier = [...bands.entries()].sort(([, a], [, b]) => b.cost - a.cost);
  return { total, cost: priced ? cost : null, priced, billable, top, byTier, speed: generationSeconds ? output / generationSeconds : null,
    burn: ms ? timedTokens * 60000 / ms : null };
}

/** 根据会话明确的异常事件或 HTTP 状态判断，保留未返回状态码的用量记录。 */
export function failed(row: RequestRow) {
  return (row.status ?? 0) >= 400 || ["limited", "error", "timeout", "retry", "interrupted"].includes(row.activity);
}

/** 区分本地用量记录与服务返回的状态码。 */
export function statusText(row: RequestRow) {
  if (row.turn_summary) return failed(row) ? "轮次异常" : "轮次汇总";
  if (row.status != null) return String(row.status);
  return failed(row) ? activityLabels[row.activity] : "已记录";
}

/** 保留原始名称作为搜索和悬停依据。 */
export function modelName(model: string | null) {
  if (!model) return "—";
  return model.replace(/^([^/]+\/)?gpt-([0-9.]+)-(astra|sol|terra|luna)(?=$| · )/i,
    (_, _source, version, family) => "GPT-" + version + " " + family[0].toUpperCase() + family.slice(1));
}
