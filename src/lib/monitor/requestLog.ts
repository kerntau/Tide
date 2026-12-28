import { isEnglish } from "../i18n/language.js";
import { localModelLabel, msg } from "../i18n/desktop.js";
// 由 CC Switch 的 requestLogColumns.ts 适配。列顺序、固定列与个人偏好共用一个定义。
import { formatRatio } from "../utils/tokenCount.js";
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

export { formatChineseNumber, formatCompact } from "../utils/tokenCount.js";

/** CC Switch 的命中率口径，缓存写入也属于可缓存输入。 */
export function hitRatio(usage: Pick<Usage, "input" | "cache_read" | "cache_write">) {
  const { input, cache_read, cache_write } = usage;
  const cacheable = input + cache_read + cache_write;
  return cacheable ? cache_read / cacheable : null;
}

/** 百分比保留两位小数，部分命中时避免舍入为全命中。 */
export function hitRate(usage: Pick<Usage, "input" | "cache_read" | "cache_write">) {
  return formatRatio(hitRatio(usage), 2);
}

/** 优先使用采样器归一化的计费型号，原始请求和响应名称仍可在详情查看。 */
export function requestModel(row: RequestRow): string {
  return row.model || row.actual || row.sent || row.requested || "";
}

const tiers = { standard: "标准", long: "长上下文", peak: "高峰时段", off_peak: "空闲时段" } as const;
const services = { standard: "", fast: "快速", priority: "优先", ultrafast: "超快速", batch: "批量", flex: "弹性" } as const;

const effortLabels: Record<string, Parameters<typeof msg>[0]> = {
  persistent: "持续推理", minimal: "极低", low: "低", medium: "中", high: "高",
  xhigh: "极高", max: "最高", adaptive: "自适应",
};

/** 只格式化日志记录的推理设置。Persistent 是推理模式，Ultra 不等于 Ultrafast。 */
export function effortLabel(value: string | null | undefined): string {
  const level = value?.trim();
  if (!level) return "—";
  const key = level.toLowerCase();
  return Object.hasOwn(effortLabels, key) ? msg(effortLabels[key]) : level.charAt(0).toUpperCase() + level.slice(1);
}

/** 保留本机模型的原始字段，避免把推理模式误认为按量计费套餐。 */
export function effortHint(value: string | null | undefined): string {
  if (!value) return msg("会话未记录");
  const mode = value.toLowerCase() === "persistent" ? msg("推理模式") : msg("推理强度");
  const label = effortLabel(value);
  return [mode, label, label.toLowerCase() !== value.toLowerCase() && value].filter(Boolean).join(" · ");
}

/** 仅当客户端括号内容与已知强度相符时拆分，保留型号和其他版本后缀。 */
export function modelWithoutEffort(name: string, effort: string | null | undefined): string {
  const suffix = name.match(/\s+\(([^()]+)\)$/);
  return suffix && suffix[1].trim().toLowerCase() === effort?.trim().toLowerCase()
    ? name.slice(0, suffix.index) : name;
}

/** 使用后端已经匹配的档位，界面不再按模型名推算费率。 */
export function priceBand(rate: RequestRow["rate"] | null) {
  if (!rate?.tier || !rate.service) return msg("未计价");
  if (rate.reference) {
    const labels = { alias: "同名参考", family: "同类参考", agent: "常用参考", baseline: "基准参考", standard: "标准参考", short: "短档参考" } as const;
    return msg(labels[rate.reference]);
  }
  const service = services[rate.service];
  const tier = rate.tier === "standard" && rate.threshold ? "短上下文" : tiers[rate.tier];
  if (!service) return msg(tier);
  return tier === "标准" ? msg(service) : msg(tier) + " · " + msg(service);
}

/** 只解释本次实际采用的参考单价，不用参考型号覆盖原始响应。 */
export function referenceNote(rate: RequestRow["rate"], model?: string) {
  const name = modelName(model ?? null);
  switch (rate?.reference) {
    case "alias": return msg("同一别名多次返回相同型号，按 {0} 的单价估算。", name);
    case "family": return msg("日志未注明具体版本，按 {0} 的单价估算。", name);
    case "agent": return msg("未确认型号，按此 Agent 常用的 {0} 单价估算。", name);
    case "baseline": return msg("缺少可核对的型号，按默认基准 {0} 的单价估算。", name);
    case "standard": return msg("服务档位未匹配，采用该模型的标准服务单价。");
    case "short": return msg("只有整轮用量，按短上下文单价估算。");
    default: return "";
  }
}

/** 说明当前档位采用的输入总量或时间规则。 */
export function priceRule(rate: RequestRow["rate"], input: number, turn: boolean) {
  if (rate?.threshold) {
    const sign = rate.tier === "long" ? ">" : "≤";
    return (turn ? msg("整轮输入（含缓存）") : msg("本次输入（含缓存）")) + fmtInt(input) + " " + sign + " " + fmtInt(rate.threshold) + msg(" Token");
  }
  if (rate?.tier === "peak" || rate?.tier === "off_peak") {
    return msg("按记录时间计价。北京时间周一至周五 09:00–12:00、14:00–18:00 为高峰，法定节假日除外。");
  }
  return "";
}

/** 区分缺少单价与缺少确定档位所需的逐笔记录。 */
export function priceIssue(issue: RequestRow["price_issue"]) {
  if (issue === "turn_length") return msg("仅有整轮输入合计，无法判断每次请求是否超过长上下文阈值。");
  if (issue === "service") return msg("该模型的服务档位暂无对应的官方单价。");
  return msg("未匹配到官方单价，仅统计用量。");
}

/** 按原币列出互斥的计费项，长时写入是总写入的子集，推理已计入输出。 */
export function feeLines(row: RequestRow) {
  if (!row.rate) return [];
  const { usage, rate } = row;
  const long = Math.min(row.long_write ?? 0, usage.cache_write);
  const openai = (row.reference_model ?? requestModel(row)).startsWith("gpt-");
  const shortName = rate.write === rate.long_write ? msg("缓存写入") : openai ? msg("写入 30 分钟") : msg("写入 5 分钟");
  return [
    { name: msg("新输入"), count: usage.input, price: rate.input },
    { name: msg("缓存读取"), count: usage.cache_read, price: rate.read },
    { name: shortName, count: usage.cache_write - long, price: rate.write },
    { name: openai ? msg("写入 12 小时") : msg("写入 1 小时"), count: long, price: rate.long_write },
    { name: msg("输出"), count: usage.output, price: rate.output },
  ].filter((line) => line.count > 0);
}

/** 明细优先显示客户端记录的型号与档位，计费和汇总仍按规范型号分组。 */
export function displayModel(row: RequestRow) {
  const actual = row.agent === "antigravity" ? row.actual : null;
  return row.display_model || modelName(actual || requestModel(row));
}

/** 显示反重力记录的 API 供应商，保留原始标识用于筛选。 */
export function providerName(id: string | null) {
  if (id === "未知供应商") return msg(id);
  if (id === "google-gemini") return "Google Gemini";
  if (id === "anthropic-vertex") return "Anthropic · Vertex AI";
  return id;
}

/** 同名模型只列一次，保留请求、转发和实际返回的差异。 */
export function modelRoute(row: RequestRow) {
  const labels = new Map<string, string[]>();
  const en = isEnglish();
  for (const [stage, value] of [
    [en ? "Requested" : "请求", row.requested],
    [en ? "Sent" : "发送", row.sent],
    [en ? "Actual" : "实际", row.actual],
  ]) {
    if (!stage || !value) continue;
    const stages = labels.get(value) ?? [];
    stages.push(stage);
    labels.set(value, stages);
  }
  if (!labels.size && row.model) labels.set(row.model, []);
  return Array.from(labels, ([model, stages]) => ({
    model,
    label: stages.length === 3 || !stages.length ? msg("模型") : en ? stages.join(" / ") + " model" : stages.join("、") + "模型",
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
  if (row.turn_summary) return failed(row) ? msg("轮次异常") : msg("轮次汇总");
  if (row.status != null) return String(row.status);
  return failed(row) ? msg(activityLabels[row.activity]) : msg("已记录");
}

/** 保留原始名称作为搜索和悬停依据。 */
export function modelName(model: string | null) {
  if (!model) return "—";
  return localModelLabel(model)
    .replace(/^([^/]+\/)?gpt[ -]([0-9.]+)[ -](astra|sol|terra|luna)(?=$| · )/i,
      (_, _source, version, family) => "GPT-" + version + " " + family[0].toUpperCase() + family.slice(1))
    .replace(/^Gemini (\d+(?:\.\d+)?) (carbon|neon|hydrogen|helium)\b/i,
      (_, version, family) => "Gemini " + version + " " + family[0].toUpperCase() + family.slice(1))
    .replace(/^DeepSeek v([\d.]+) (flash|pro)\b/i,
      (_, version, family) => "DeepSeek V" + version + " " + family[0].toUpperCase() + family.slice(1));
}
