<script lang="ts">
  import { activeOffset, activePeriod, activeProvider, chartSegmentMode } from "../stores/usage.js";
  import { invoke } from "@tauri-apps/api/core";
  import { onDestroy, untrack } from "svelte";
  import { tr } from "../i18n/index.js";
  import { fmtCompact, fmtInt, fmtPercent } from "../monitor/types";
  import type { Snapshot, Currency, RequestWindow } from "../monitor/types";
  import type { UsagePayload, UsagePeriod, ModelSummary } from "../types/index.js";
  import { formatPeriodLabel } from "../utils/format.js";
  import Breakdown from "./Breakdown.svelte";
  import Chart from "./Chart.svelte";
  import { chartRequestWindow } from "./chartBuckets.js";
  import DateNav from "./DateNav.svelte";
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

  let brand = $derived($activeProvider.startsWith("claude-") ? "claude" : $activeProvider);
  let error = $state("");
  let rangeKey = $derived([$activeProvider, $activePeriod, $activeOffset].join(":"));
  let includeProjects = $derived($chartSegmentMode === "project");
  let selection = $derived([rangeKey, splitProviders, includeProjects].join(":"));
  let result = $state.raw<{ key: string; range: string; data: UsagePayload } | null>(null);
  // 仅切换分组时保留当前图表，收到新数据后一次替换，避免看板闪空。
  let data = $derived(result?.range === rangeKey && !error ? result.data : null);
  // 用同一周期的四项互斥用量计算占比，推理用量已包含在输出中。
  let distribution = $derived(data ? [
    { label: "新输入", value: data.input_tokens, color: "var(--input)" },
    { label: "输出", value: data.output_tokens, color: "var(--output)" },
    { label: "缓存读取", value: data.cache_read_tokens, color: "var(--read)" },
    { label: "缓存写入", value: data.cache_write_5m_tokens + data.cache_write_1h_tokens, color: "var(--write)" },
  ] : []);
  let sum = $derived(distribution.reduce((total, item) => total + item.value, 0));
  let loading = $state(false);
  let highlightedKey = $state("");
  let reportHeight = $state(0);
  // 仅在表格和四行构成都能完整显示时并排布局，展开项目会话不改变图表位置。
  let byProject = $derived(includeProjects && !!data?.project_chart_buckets);
  let byAgent = $derived($chartSegmentMode === "agent" && !!data?.agent_chart_buckets?.length);
  let summaries = $derived.by(() => {
    if (!data || byProject) return [];
    if (!byAgent) return data.model_breakdown;
    const groups = new Map<string, ModelSummary>();
    for (const bucket of data.agent_chart_buckets ?? []) {
      for (const segment of bucket.segments) {
        const id = segment.model_key;
        const row = groups.get(id) ?? {
          model_key: id, display_name: segment.model, tokens: 0, cost: 0, pricing_available: true, change_stats: null,
        };
        row.cost += segment.cost;
        row.tokens += segment.tokens;
        if (segment.pricing_available === false) row.pricing_available = false;
        groups.set(id, row);
      }
    }
    return [...groups.values()];
  });
  let rowCount = $derived(byProject ? data?.project_stats?.length ?? 0 : summaries.length);
  let rowHeight = $derived(!byAgent && !byProject && splitProviders ? 54 : 44);

  function openGroup(row: ModelSummary) {
    if (!data?.request_window) return;
    const [since, until] = data.request_window;
    const agent = byAgent ? row.model_key : $activeProvider === "all" ? "" : $activeProvider;
    const raw = row.model_key.split("\x1f")[0];
    openWindow({
      since, until, agent, label: "看板所选时段",
      model: byAgent ? "" : row.provider ? raw + " · " + row.provider : raw,
    });
  }
  function inspectBucket(key: string, label: string) {
    const bounds = data?.request_window && chartRequestWindow(key, data.request_window);
    if (!bounds) return;
    const [since, until] = bounds;
    const day = new Date(since * 1000);
    const caption = key.includes("T") ? (day.getMonth() + 1) + "月" + day.getDate() + "日 " + label
      : key.length === 7 ? key.slice(0, 4) + "年" + label : label;
    openWindow({ since, until, agent: $activeProvider === "all" ? "" : $activeProvider, label: caption });
  }

  let docked = $derived(rowCount > 0 && reportHeight >= 318 + rowHeight * rowCount);
  let queued = false;
  let stopped = false;

  // 日历周期按小时推进，滚动五小时还需在旧请求移出时刷新。
  let refreshKey = $derived([
    selection, snapshot.history_count, snapshot.backfill.done,
    Math.floor(snapshot.now / ($activePeriod === "5h" ? 60 : 3600)),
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
        });
        if (key === selection && !stopped) result = { key, range: rangeKey, data: payload };
      } catch (cause) {
        if (key === selection && !stopped) error = String(cause);
      }
    }
    loading = false;
  }

  function changePeriod(period: UsagePeriod) {
    $activePeriod = period;
    $activeOffset = 0;
  }
</script>

{#snippet composition()}
  {#if sum}
    <section class="composition" class:docked aria-label="Token 构成">
      <h2>Token 构成</h2>
      <div class="composition-bar" aria-hidden="true">
        {#each distribution as item}
          {#if item.value}<i style:background={item.color} style:flex-grow={item.value}></i>{/if}
        {/each}
      </div>
      <dl>
        {#each distribution as item}
          <div style:--color={item.color} style:--fraction={item.value / sum}>
            <dt><i></i>{item.label}</dt>
            <dd title={fmtInt(item.value) + " Token"}>{fmtCompact(item.value)}</dd>
            <dd>{fmtPercent(item.value / sum)}</dd>
          </div>
        {/each}
      </dl>
    </section>
  {/if}
{/snippet}

<section class="usage-dashboard" data-provider={brand} aria-label="用量看板">
  <div class="period" aria-busy={loading}>
    <TimeTabs active={$activePeriod} onChange={changePeriod} />
    {#if $activePeriod !== "5h" && data}
      <DateNav
        periodLabel={formatPeriodLabel(data, $tr)}
        hasEarlierData={data.has_earlier_data}
        isAtPresent={$activeOffset === 0}
        onBack={() => $activeOffset--}
        onForward={() => $activeOffset++}
        onReset={() => { $activeOffset = 0; }}
      />
    {/if}
  </div>

  {#if error}
    <div class="error" role="alert">
      <span>用量读取失败，{error}</span>
      <button onclick={refresh}>重试</button>
    </div>
  {/if}
  {#if data}
    {#key currency}
      <MetricsRow {data} />
      {#if data.total_tokens || data.total_cost}
        <section class="reports" bind:clientHeight={reportHeight} aria-label="用量分析" aria-busy={loading}>
          <div class="plot">
            <Chart
              desktop
              bind:highlightedKey
              {inspectBucket}
              buckets={data.chart_buckets}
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
                    modelHints={snapshot.model_hints}
                    totalTokens={data.total_tokens}
                    {openSession}
                    projectStats={byProject ? data.project_stats : null}
                    projectBuckets={data.project_chart_buckets}
                    subagentStats={data.subagent_stats}
                  />
                  {#if docked}{@render composition()}{/if}
                </div>
              {/snippet}
            </Chart>
          </div>
          {#if !docked}{@render composition()}{/if}
        </section>
      {:else}
        <div class="empty" role="status">
          {snapshot.backfill.done ? "该时段暂无用量记录" : "正在读取本地会话…"}
        </div>
      {/if}
    {/key}
  {:else if !error}
    <div class="empty pending" role="status"><span>正在统计用量…</span></div>
  {/if}
</section>

<style>
  .usage-dashboard {
    --tabbar-thumb: var(--accent-soft);
    --fs-fine: calc(10px * var(--text-scale));
    --fs-small: calc(10.5px * var(--text-scale));
    --fs-label: calc(11.5px * var(--text-scale));
    --fs-body: calc(11.5px * var(--text-scale));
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
  .usage-dashboard[data-provider="all"] { --accent: var(--tide); }
  .usage-dashboard :global(button:focus-visible) {
    outline: var(--focus-ring);
    outline-offset: -2px;
  }
  .period { min-height: 32px; }
  .period :global(.tabs) {
    --tabbar-track: color-mix(in srgb, var(--tide-muted) 11%, transparent);
    --tabbar-thumb: var(--surface);
    --tabbar-radius: 7px;
    --tabbar-inset: 2px;
    border-color: transparent;
  }
  .period :global(.tabs .tabbar-thumb) { box-shadow: 0 1px 4px #051b3920; }
  .period :global(.tabs > button) { padding-block: 7px; }
  .period :global(.tabs > button.on) { color: var(--tide); }
  .plot :global(.desktop .ch-t) { font-size: 13px; font-weight: 600; }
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
    --input: light-dark(#4484c9, #79afe9);
    --output: light-dark(#e39659, #efb67d);
    --read: light-dark(#7888b2, #93a5d0);
    --write: light-dark(#5caaa5, #6dc6ba);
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
  .legend.docked { display: flex; flex-direction: column; min-height: 100%; }
  .legend.docked :global(.model-row), .legend.docked :global(.agent-row) {
    min-height: clamp(44px, 5.5vh, 54px);
  }
  .composition.docked {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto 1fr;
    flex: 1 0 auto;
    padding: 14px var(--inset);
    gap: 8px;
  }
  .docked .composition-bar { display: none; }
  .docked dl { grid-template-columns: 1fr; align-self: stretch; align-items: center; row-gap: 10px; }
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
    .legend.docked :global(.model-row) { min-height: clamp(46px, 7vh, 64px); }
    .composition.docked { border-top: 0; border-left: 1px solid var(--border); }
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
  .pending span { animation: fadeIn var(--t-normal) var(--ease-out) 120ms backwards; }
  @keyframes fadeIn { from { opacity: 0; } }
  .error { color: var(--ch-minus); }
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
