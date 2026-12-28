import { agentName, totalTokens, type DailyUsage, type RequestWindow } from "../monitor/types";
import type { ModelRateSummary, ModelSummary, ProjectUsage } from "../types/index.js";

export type BreakdownMetric = "cost" | "tokens";

/** 空时段下按本地日历归并最近三天的实际用量，日期差按整日计算，避开夏令时。 */
export function recentUsageDays(rows: DailyUsage[], provider: string, today: string) {
  const days = new Map<string, number>();
  for (const { agent, day, usage } of rows) {
    if ((provider !== "all" && agent !== provider) || day > today) continue;
    const tokens = totalTokens(usage);
    if (tokens > 0) days.set(day, (days.get(day) ?? 0) + tokens);
  }
  const anchor = Date.parse(today);
  return [...days.keys()].sort().slice(-3).reverse().map((day) => ({
    day, tokens: days.get(day)!, offset: (Date.parse(day) - anchor) / 86_400_000,
  }));
}

/** 显示名称只用于阅读，追溯需要原始型号和供应商。 */
export type UsageVariant = ModelRateSummary & {
  model: string;
  name: string;
  provider?: string;
};

export type UsageGroup = ModelSummary & { variants: UsageVariant[] };

/** 来源与模型视图复用同一组逐笔计价结果，不从时间桶猜测强度或单价。 */
export function usageGroups(models: ModelSummary[], byAgent: boolean, metric: BreakdownMetric): UsageGroup[] {
  const rows = new Map<string, UsageGroup>();
  for (const model of models) {
    const id = model.model_key.split("\x1f", 1)[0];
    if (!byAgent) rows.set(model.model_key, { ...model, variants: [] });
    for (const rate of model.rates ?? []) {
      const key = byAgent ? rate.agent : model.model_key;
      let row = rows.get(key);
      if (!row) {
        row = {
          model_key: key, display_name: agentName(key), tokens: 0, cost: 0,
          pricing_available: true, variants: [],
        };
        rows.set(key, row);
      }
      if (byAgent) {
        row.cost += rate.cost;
        row.tokens += rate.tokens;
        if (!rate.rate) row.pricing_available = false;
      }
      row.variants.push({ ...rate, model: id, name: model.display_name, provider: model.provider });
    }
  }
  // 主行展示实际存在的最高用量组合，避免把不同模型的强度和单价拼在一起。
  type Amount = Pick<UsageVariant, "tokens" | "cost">;
  const compare = (a: Amount, b: Amount) => b[metric] - a[metric] || b.tokens - a.tokens;
  for (const row of rows.values()) row.variants.sort(compare);
  return [...rows.values()].sort(compare);
}

/** 保留未记录字段的空值，区分“未记录强度”和“所有强度”。 */
export function variantScope(variant: UsageVariant): Pick<RequestWindow, "agent" | "model" | "band"> {
  const { model, provider, agent, effort, rate, issue } = variant;
  return {
    agent,
    model: provider ? model + " · " + provider : model,
    band: { effort, rate: rate ?? null, issue: issue ?? null },
  };
}

export function projectKey(p: Pick<ProjectUsage, "path">): string {
  return p.path ?? "";
}

export function sharePercent(value: number, total: number): number | null {
  return total > 0 ? (value / total) * 100 : null;
}

/** 圆环和表格保留微小占比，避免把有其他来源的用量标为全占。 */
export function shareLabel(percent: number | null): string {
  if (percent == null) return "—";
  if (percent > 0 && percent < 0.1) return "<0.1%";
  if (percent > 99.9 && percent < 100) return ">99.9%";
  return Number(percent.toFixed(1)) + "%";
}

/** 项目和项目内会话复用排序规则，费用模式保留后端顺序。 */
export function sortProjects<T extends Pick<ProjectUsage, "cost" | "tokens">>(projects: readonly T[], metric: BreakdownMetric): T[] {
  if (metric === "cost") return [...projects];
  return [...projects].sort((a, b) => (b.tokens - a.tokens) || (b.cost - a.cost));
}

/** 仅在第一个冒号处分离来源，避免带命名空间的会话定位到其他记录。 */
export function sessionTarget(key: string): { agent: string; id: string } {
  const split = key.indexOf(":");
  return { agent: split > 0 ? key.slice(0, split) : "", id: key.slice(split + 1) };
}

export function isKeyInProjects(key: string | null, visible: readonly Pick<ProjectUsage, "path">[]): boolean {
  return key !== null && visible.some((p) => projectKey(p) === key);
}
