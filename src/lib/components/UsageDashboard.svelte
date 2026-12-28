<script lang="ts">
  import { localNotice, msg } from "../i18n/desktop.js";
  import { activeOffset, activePeriod, activeProvider, customWindow, chartMetric, chartSegmentMode } from "../stores/usage.js";
  import { invoke } from "@tauri-apps/api/core";
  import { onDestroy, untrack } from "svelte";
  import { tr } from "../i18n/index.js";
  import { agentName, fmtCompact, fmtInt, fmtPercent } from "../monitor/types";
  import type { Snapshot, Currency, RequestWindow } from "../monitor/types";
  import type { UsagePayload, UsagePeriod } from "../types/index.js";
  import { formatPeriodLabel } from "../utils/format.js";
  import { recentUsageDays, usageGroups, variantScope, type UsageVariant, type UsageGroup } from "./breakdownMetric.js";
  import Breakdown from "./Breakdown.svelte";
  import Chart from "./Chart.svelte";
  import { chartRequestWindow } from "./chartBuckets.js";
  import DateNav from "./DateNav.svelte";
  import Icon from "../monitor/Icon.svelte";
  import Mark from "../monitor/Mark.svelte";
  import { intlLocale } from "../i18n/language.js";
  import MetricsRow from "./MetricsRow.svelte";
  import TimeTabs from "./TimeTabs.svelte";

  let { snapshot, currency, custom, splitProviders, openSession, openWindow, onReady }: {
    snapshot: Snapshot;
    currency: Currency;
    splitProviders: boolean;
    custom: boolean;
    openSession: (id: string, agent: string) => void;
    openWindow: (scope: RequestWindow) => void;
    onReady?: () => void;
  } = $props();

  untrack(() => {
    if (custom && snapshot.agents.length === 1) $activeProvider = snapshot.agents[0].id;
  });

  let error = $state("");
  let rangeKey = $derived([$activeProvider, $activePeriod, $activeOffset, $customWindow].join(":"));
  let includeProjects = $derived($chartSegmentMode === "project");
  let selection = $derived([rangeKey, splitProviders, includeProjects].join(":"));
  let result = $state.raw<{ key: string; range: string; data: UsagePayload } | null>(null);
  // 仅切换分组时保留当前图表，收到新数据后一次替换，避免看板闪空。
  let data = $derived(result?.range === rangeKey && !error ? result.data : null);
  // 用同一周期的四项互斥用量计算占比，推理用量已包含在输出中。
  let distribution = $derived(data ? [
    { label: msg("新输入"), value: data.input_tokens, color: "var(--tide-input)" },
    { label: msg("输出"), value: data.output_tokens, color: "var(--tide-output)" },
    { label: msg("缓存读取"), value: data.cache_read_tokens, color: "var(--tide-cache-read)" },
    { label: msg("缓存写入"), value: data.cache_write_5m_tokens + data.cache_write_1h_tokens, color: "var(--tide-cache-write)" },
  ] : []);
  let sum = $derived(distribution.reduce((total, item) => total + item.value, 0));
  let loading = $state(false);
  let highlightedKey = $state("");
  let reportHeight = $state(0);
  let reportWidth = $state(0);
  const today = $derived(new Date(snapshot.now * 1000).toLocaleDateString("sv-SE"));
  const recent = $derived(recentUsageDays(snapshot.daily, $activeProvider, today));
  const dayLabel = $derived(new Intl.DateTimeFormat(intlLocale(), { dateStyle: "medium", timeZone: "UTC" }));
  // 仅在表格和四行构成都能完整显示时并排布局，展开项目会话不改变图表位置。
  let byProject = $derived(includeProjects && !!data?.project_chart_buckets);
  let byAgent = $derived($chartSegmentMode === "agent" && !!data?.agent_chart_buckets?.length);
  let summaries = $derived(!data || byProject ? [] : usageGroups(data.model_breakdown, byAgent, $chartMetric));
  const windowFormat = $derived(new Intl.DateTimeFormat(intlLocale(), {
    month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23",
  }));

  let rowCount = $derived(byProject ? data?.project_stats?.length ?? 0 : summaries.length);

  function openGroup(row: UsageGroup, variant?: UsageVariant) {
    if (!data?.request_window) return;
    const [since, until] = data.request_window;
    const agent = byAgent ? row.model_key : $activeProvider === "all" ? "" : $activeProvider;
    const raw = row.model_key.split("\x1f")[0];
    const scope = variant ? variantScope(variant) : {
      agent, model: byAgent ? "" : row.provider ? raw + " · " + row.provider : raw,
    };
    openWindow({ since, until, bucket: "period", ...scope });
  }

  function inspectBucket(key: string) {
    const bounds = data?.request_window && chartRequestWindow(key, data.request_window, data.bucket_minutes);
    if (!bounds) return;
    const [since, until] = bounds;
    openWindow({ since, until, agent: $activeProvider === "all" ? "" : $activeProvider, bucket: key });
  }

  let expandFirst = $derived(!byProject && rowCount <= 3 && reportWidth > 760 && reportHeight >= 390);
  // 自动展开后给档位明细预留高度，空间不足就把 Token 构成固定在整张图的下方。
  let detailHeight = $derived(expandFirst ? 91 + (summaries[0]?.variants.length ?? 0) * 59 : 0);
  let docked = $derived(reportWidth > 760 && rowCount > 0 && reportHeight >= 345 + 53 * rowCount + detailHeight);
  let queued = false;
  let stopped = false;

  // 日历周期按小时推进，滚动五小时还需在旧请求移出时刷新。
  let refreshKey = $derived([
    selection, snapshot.history_count, snapshot.backfill.done,
    Math.floor(snapshot.now / ($customWindow || $activePeriod === "5h" ? 60 : 3600)),
  ].join(":"));

  $effect(() => {
    void refreshKey;
    untrack(() => void refresh());
  });
  $effect(() => {
    if (!onReady || (!data && !error)) return;
    // 等首屏组件完成布局后再开始淡出，不等待后续历史补录。
    const frame = requestAnimationFrame(onReady);
    return () => cancelAnimationFrame(frame);
  });
  onDestroy(() => { stopped = true; });

  // 合并快速切换期间的查询，旧响应只允许更新其对应的时段。
  async function refresh() {
    queued = true;
    if (loading) return;
    loading = true;
    while (queued && !stopped) {
      queued = false;
      error = "";
      const key = selection;
      try {
        const payload = await invoke<UsagePayload>("desktop_usage", {
          provider: $activeProvider,
          includeProjects,
          splitProviders,
          period: $activePeriod,
          offset: $activeOffset,
          timeWindow: $customWindow,
        });
        if (key === selection && !stopped) result = { key, range: rangeKey, data: payload };
      } catch (cause) {
        if (key === selection && !stopped) error = String(cause);
      }
    }
    loading = false;
  }

  function changePeriod(period: UsagePeriod, offset = 0) {
    $customWindow = null;
    $activePeriod = period;
    $activeOffset = offset;
  }
</script>

{#snippet composition()}
  {#if sum}
    <section class="composition" class:docked aria-label={msg("Token 构成")}>
      <h2>{msg("Token 构成")}</h2>
      <div class="composition-bar" aria-hidden="true">
        {#each distribution as item}
          {#if item.value}<i style:background={item.color} style:flex-grow={item.value}></i>{/if}
        {/each}
      </div>
      <dl>
        {#each distribution as item}
          <div style:--color={item.color} style:--fraction={item.value / sum}>
            <dt><i></i>{item.label}</dt>
            <dd title={fmtInt(item.value) + msg(" Token")}>{fmtCompact(item.value)}</dd>
            <dd>{fmtPercent(item.value / sum)}</dd>
          </div>
        {/each}
      </dl>
    </section>
  {/if}
{/snippet}

<section class="usage-dashboard" data-agent={$activeProvider} aria-label={msg("用量看板")}>
  <div class="period" aria-busy={loading}>
    <TimeTabs active={$customWindow ? null : $activePeriod} onChange={changePeriod} />
    {#if data}
      {@const range = $activePeriod === "5h" ? data.request_window : null}
      <DateNav
        periodLabel={range ? windowFormat.formatRange(range[0] * 1000, range[1] * 1000) : formatPeriodLabel(data, $tr)}
        hasEarlierData={data.has_earlier_data}
        preset={data.period_range}
        agent={$activeProvider}
        {today}
        daily={snapshot.daily}
      />
    {/if}
  </div>

  {#if error}
    <div class="error" role="alert">
      <span>{msg("用量读取失败，")}{localNotice(error)}</span>
      <button onclick={refresh}>{msg("重试")}</button>
    </div>
  {/if}
  {#if data}
    {#key currency}
      {#if data.total_tokens || data.total_cost}
        <MetricsRow {data} inspectCost={issue => {
          if (!data?.request_window) return;
          const [since, until] = data.request_window;
          openWindow({ since, until, agent: $activeProvider === "all" ? "" : $activeProvider, issue, bucket: "period" });
        }} />
        <section class="reports" bind:clientHeight={reportHeight} bind:clientWidth={reportWidth} aria-label={msg("用量分析")} aria-busy={loading}>
          <div class="plot">
            <Chart
              bind:highlightedKey
              {inspectBucket}
              buckets={data.chart_buckets}
              minutes={data.bucket_minutes}
              dataKey={result?.key ?? selection}
              projectBuckets={data.project_chart_buckets}
              projectAvailable={data.project_available}
              agentBuckets={data.agent_chart_buckets}
            >
              {#snippet legend()}
                <div class="legend" class:docked>
                  <Breakdown
                    bind:highlightedKey
                    models={summaries}
                    {byAgent} {openGroup}
                    {expandFirst}
                    modelHints={snapshot.model_hints}
                    {currency}
                    {openSession}
                    projectStats={byProject ? data.project_stats : null}
                    projectBuckets={data.project_chart_buckets}
                  />
                  {#if docked}{@render composition()}{/if}
                </div>
              {/snippet}
            </Chart>
          </div>
          {#if !docked}{@render composition()}{/if}
        </section>
      {:else}
        <section class="empty">
          <div class="no-usage">
            {#if $activeProvider !== "all"}
              <Mark id={$activeProvider} size={28} />
              <h2>{agentName($activeProvider)}</h2>
            {:else}
              <Icon name="activity" size={26} />
            {/if}
            <p role="status">{snapshot.backfill.done ? msg("该时段暂无用量记录") : msg("正在读取本地会话…")}</p>
            {#if recent.length}
              <h3>{msg("最近有用量的日期")}</h3>
              {#each recent as record (record.day)}
                <button onclick={() => changePeriod("day", record.offset)}
                  title={msg("查看当天用量")}>
                  <time datetime={record.day}>{dayLabel.format(Date.parse(record.day))}</time>
                  <span>{fmtCompact(record.tokens)}{msg(" Token")}</span>
                  <Icon name="right" size={14} />
                </button>
              {/each}
            {:else if snapshot.backfill.done}
              <small>{msg("等待本地会话写入用量记录")}</small>
            {/if}
          </div>
        </section>
      {/if}
    {/key}
  {:else if !error}
    <div class="empty pending" role="status"><span>{msg("正在统计用量…")}</span></div>
  {/if}
</section>

<style>
  .usage-dashboard {
    --dashboard-gap: clamp(8px, 1.25vh, 14px);
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--dashboard-gap);
    min-height: 100%;
    width: 100%;
    color: var(--t1);
    font: 400 var(--fs-body)/1.5 var(--font-ui);
  }
  .usage-dashboard :global(button:focus-visible) {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }
  .period { min-height: 32px; }
  @container (max-width: 775px) {
    .period { gap: 5px; }
    .period :global(.tabs) { width: auto; flex: 1 1 336px; }
    .period :global(.tabs button) { font-size: 12px; padding: 0 3px; }
    .period :global(.date-nav) { max-width: 100%; margin-left: auto; }
  }
  .period, .error {
    display: flex;
    align-items: center;
    gap: 6px 16px;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .reports {
    display: flex;
    flex: 1 0 auto;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--tide-radius);
    box-shadow: var(--tide-shadow);
    overflow: clip;
    --inset: clamp(13px, 1.35cqi, 22px);
  }
  .plot {
    display: grid;
    flex: 1 0 auto;
    grid-template-columns: minmax(0, 1fr);
  }
  .composition {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 12px 18px;
    padding: 14px var(--inset) 16px;
    border-top: 1px solid var(--border);
    font-variant-numeric: tabular-nums;
  }
  .composition h2 { margin: 0; font-size: 13px; font-weight: 600; }
  .composition-bar { display: flex; height: 6px; gap: 2px; border-radius: 3px; overflow: hidden; }
  .composition-bar i { min-width: 1px; }
  dl {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    grid-column: 1 / -1;
    margin: 0;
    font-size: 12px;
  }
  dl div, dt { display: flex; align-items: baseline; gap: 7px; }
  dl div { padding-inline: var(--inset); }
  dl div + div { border-left: 1px solid var(--border); }
  dl div:first-child { padding-left: 0; }
  dl div:last-child { padding-right: 0; }
  dt { color: var(--t2); align-items: center; margin-right: auto; }
  dt i { width: 7px; height: 7px; border-radius: 2px; background: var(--color); }
  dd { margin: 0; font-weight: 550; color: var(--t1); }
  dd:last-child { min-width: 39px; text-align: right; font-weight: 400; color: var(--t3); }
  @container (max-width: 1050px) {
    .composition { gap: 6px 14px; padding-block: 9px 11px; }
    dl div { display: grid; grid-template-columns: 1fr auto; row-gap: 2px; }
    dt { grid-column: 1 / -1; }
  }
  .legend.docked { display: flex; flex-direction: column; min-height: 100%; --row-size: 52px; }
  .legend.docked :global(.bd) { flex: 1 0 auto; }
  .composition.docked {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto auto;
    flex: 0 0 auto;
    padding: 14px var(--inset);
    gap: 8px;
  }
  .docked .composition-bar { display: none; }
  .docked dl { grid-template-columns: 1fr; align-self: start; align-items: center; row-gap: 11px; }
  .docked dl div {
    display: grid;
    grid-template-columns: 1fr auto auto;
    padding: 0;
    border: 0;
    gap: 8px 12px;
  }
  .docked dt { grid-column: auto; }
  .docked dt i { display: none; }
  .docked dd:last-child { min-width: 48px; }
  .docked dl div::before, .docked dl div::after {
    content: "";
    grid-area: 2 / 1 / 3 / -1;
    height: 5px;
    border-radius: 4px;
    background: var(--surface-2);
  }
  .docked dl div::after {
    background: var(--color);
    transform-origin: left;
    transform: scaleX(var(--fraction));
  }
  @container share-details (min-width: 856px) {
    .legend.docked {
      display: grid;
      grid-template-columns: minmax(0, 1fr) clamp(268px, 30%, 396px);
      height: 100%;
    }
    .legend.docked :global(.bd) { min-width: 0; overflow: auto; scrollbar-width: thin; }
    .composition.docked { border-top: 0; border-left: 1px solid var(--border); align-content: start; gap: 20px; }
    .docked dl { row-gap: clamp(14px, 4cqh, 24px); }
  }
  .empty {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--tide-radius);
    display: grid;
    place-items: center;
    color: var(--t2);
    flex: 1;
    min-height: 180px;
  }
  .no-usage {
    width: min(320px, 82vw);
    padding-block: 22px;
    text-align: center;
  }
  .no-usage h2 { font-size: 16px; margin-top: 6px; color: var(--t1); }
  .no-usage p { margin-block: 4px; }
  .no-usage small { color: var(--t3); font-size: 12px; }
  .no-usage h3 {
    margin-top: 20px;
    padding: 14px 10px 5px;
    border-top: 1px solid var(--border);
    text-align: left;
    color: var(--t3);
    font-size: 12px;
    font-weight: 500;
  }
  .no-usage button {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    width: 100%;
    color: var(--t2);
    background: none;
    border: none;
    font: inherit;
    font-variant-numeric: tabular-nums;
    border-radius: var(--tide-control);
    cursor: var(--cursor-action);
    transition: background-color var(--t-fast);
  }
  .no-usage button:hover { background: var(--surface-hover); color: var(--tide); }
  .no-usage time { color: var(--t1); font-weight: 500; margin-right: auto; }
  .pending span { animation: fadeIn var(--t-normal) var(--ease-out) 120ms backwards; }
  @keyframes fadeIn { from { opacity: 0; } }
  .error { color: var(--tide-danger); }
  .error button {
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--t1);
    font: inherit;
    border-radius: 6px;
    padding: 4px 12px;
    cursor: var(--cursor-action);
  }
  @media (max-height: 640px) {
    .usage-dashboard { --dashboard-gap: 6px; }
  }
  @media (max-height: 730px) {
    .composition { padding-block: 8px; gap: 6px 12px; }
  }
  @container (min-width: 600px) and (max-width: 760px) {
    .legend:not(.docked) :global(.model-row) { min-height: 35px; padding-block: 6px; }
    .composition { padding: 8px 12px; gap: 4px 12px; }
    .composition h2 { font-size: 12px; }
    .composition dl { font-size: 11px; }
    .composition:not(.docked) dl div { padding-inline: 8px; column-gap: 3px; }
    .composition:not(.docked) dl div:first-child { padding-left: 0; }
    .composition:not(.docked) dl div:last-child { padding-right: 0; }
    .composition:not(.docked) dd:last-child { min-width: auto; }
  }
  @container (max-width: 599px) {
    dl { grid-template-columns: repeat(2, minmax(0, 1fr)); row-gap: 8px; }
    dl div:nth-child(odd) { border: 0; padding-left: 0; }
    dl div:nth-child(even) { padding-right: 0; }
  }
</style>
