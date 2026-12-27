import type { DeviceSummary, ProfileUsage, ProjectUsage, ScopeUsageSummary } from "../types/index.js";

export type BreakdownMetric = "cost" | "tokens";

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

/**
 * Share shown on an Agents outer row. Cost mode uses Rust's `pct_of_total_cost`
 * (denominator = `payload.total_cost`); token mode mirrors that with
 * `totalTokens`, falling back to `fallbackTotalTokens` if not passed.
 */
export function scopePercent(
  scope: Pick<ScopeUsageSummary, "tokens" | "pct_of_total_cost">,
  metric: BreakdownMetric,
  totalTokens?: number,
  fallbackTotalTokens = 0,
): number | null {
  if (metric === "cost") return scope.pct_of_total_cost;
  const denom = totalTokens ?? fallbackTotalTokens;
  return sharePercent(scope.tokens, denom);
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

/** Sort Claude profiles for the chosen metric, keeping the headless ledger last. */
export function sortProfiles(profiles: readonly ProfileUsage[], metric: BreakdownMetric): ProfileUsage[] {
  if (metric === "cost") return [...profiles];
  return [...profiles].sort((a, b) => {
    const aHeadless = a.kind === "headless" ? 1 : 0;
    const bHeadless = b.kind === "headless" ? 1 : 0;
    if (aHeadless !== bHeadless) return aHeadless - bHeadless;
    return (b.tokens - a.tokens) || (b.cost - a.cost);
  });
}

/** Sort devices: local device always first, then descending by the chosen metric. */
export function sortDevices(devices: readonly DeviceSummary[], metric: BreakdownMetric): DeviceSummary[] {
  return [...devices].sort((a, b) => {
    if (a.is_local && !b.is_local) return -1;
    if (!a.is_local && b.is_local) return 1;
    if (metric === "tokens") {
      return (b.total_tokens - a.total_tokens) || (b.total_cost - a.total_cost);
    }
    return b.total_cost - a.total_cost;
  });
}
