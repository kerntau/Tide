<script lang="ts">
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import { modelName as readableModel } from "../monitor/requestLog.js";
  import ChartTooltip from "./ChartTooltip.svelte";
  import { tr } from "../i18n/index.js";
  import { tick, untrack, type Snippet } from "svelte";
  import { Tween } from "svelte/motion";
  import { cubicOut } from "svelte/easing";
  import { fade } from "svelte/transition";
  import { modelColor, formatCost, formatModelCost, formatTokens, formatAxisTokens, currencySymbol, convertCost, projectColor } from "../utils/format.js";
  import { settings } from "../stores/settings.js";
  import { activeOffset, activePeriod, chartMetric, chartMode, chartSegmentMode, chartShowTotal } from "../stores/usage.js";
  import type { ChartBucket } from "../types/index.js";
  import { bucketCenter, filterVisibleChartBuckets, getXAxisTicks } from "./chartBuckets.js";
  import { lineChartPeak, lineSeriesValues } from "./chartLines.js";
  import { shareLabel } from "./breakdownMetric.js";
  import { pieHitSectorPaths } from "./pieHitAreas.js";
  interface Props {
    buckets: ChartBucket[];
    inspectBucket: (key: string) => void;
    highlightedKey?: string;
    legend: Snippet;
    dataKey: string;
    agentBuckets?: ChartBucket[];
    projectAvailable?: boolean;
    /** Null hides the "by project" option. */
    projectBuckets?: ChartBucket[] | null;
  }
  let { buckets, dataKey, agentBuckets, projectBuckets, projectAvailable, inspectBucket, legend, highlightedKey = $bindable("") }: Props = $props();

  // 由采集器注册的来源标识与速览、运行总览和热力图复用同一组颜色。
  function sourceColor(id: string) {
    return "var(--tide-agent-" + id + ", var(--tide))";
  }
  let canGroupProjects = $derived(projectAvailable ?? !!projectBuckets);

  // 单一来源或缺少项目信息时只临时显示模型，切回汇总后沿用用户所选分组。
  let segmentMode = $derived(
    ($chartSegmentMode === "agent" && !agentBuckets?.length) ||
    ($chartSegmentMode === "project" && !canGroupProjects) ? "model" : $chartSegmentMode
  );

  const hiddenModels = $derived($settings.hiddenModels);
  const segmentColorFn = $derived(
    segmentMode === "agent" ? sourceColor : segmentMode === "project" ? projectColor : modelColor,
  );
  const segmentNoun = $derived(
    segmentMode === "agent" ? "Agent" : segmentMode === "project" ? $tr.chart.nounProject : $tr.chart.nounModel,
  );

  // 项目聚合只返回有用量的时间桶，沿用模型横轴，保留没有活动的时段。
  let activeBuckets = $derived.by(() => {
    if (segmentMode === "agent" && agentBuckets?.length) return agentBuckets;
    if (segmentMode !== "project" || !projectBuckets) return buckets;
    const byTime = new Map(projectBuckets.map((bucket) => [bucket.sort_key, bucket]));
    return buckets.map((bucket) => byTime.get(bucket.sort_key) ?? { ...bucket, total: 0, segments: [] });
  });

  // The chart plots either cost or tokens; everything below reads `val`.
  let byTokens = $derived($chartMetric === "tokens");
  function val(s: { cost: number; tokens: number }): number {
    return byTokens ? s.tokens : s.cost;
  }
  function fmtVal(v: number): string {
    return byTokens ? formatTokens(v) : formatCost(v);
  }

  // Filter hidden models from buckets (only applies in model mode); `total`
  // is in the chosen metric.
  let filteredBuckets = $derived(
    activeBuckets.map((b) => {
      const segs = segmentMode === "model"
        ? b.segments.filter((s) => !hiddenModels.includes(s.model_key))
        : b.segments;
      return { ...b, label: $tr.chart.bucketLabel(b.label, b.sort_key), segments: segs, total: segs.reduce((sum, s) => sum + val(s), 0) };
    })
  );
  let visibleBuckets = $derived(filterVisibleChartBuckets(filteredBuckets, $activePeriod, $activeOffset));

  let plotWidth = $state(0);
  let plotHeight = $state(0);
  let chartHeight = $derived(plotHeight || 108);
  let chartWidth = $derived(plotWidth || 280);
  const chartTitle = $derived.by(() => {
    if ($chartMode === "pie") return byTokens ? msg("用量占比") : msg("费用占比");
    if ($activePeriod === "year") return byTokens ? msg("每月用量") : msg("每月费用");
    if ($activePeriod === "week" || $activePeriod === "month") return byTokens ? msg("每日用量") : msg("每日费用");
    return byTokens ? msg("每小时用量") : msg("每小时费用");
  });

  let axisTicks = $derived(getXAxisTicks(visibleBuckets, plotWidth, $chartMode === "line"));
  let hoveredIdx = $state(-1);
  let keyboard = $state(false);
  let pointed = $derived(visibleBuckets[hoveredIdx]);
  let tooltip = $state<ReturnType<typeof ChartTooltip>>();

  // 柱状图按格划分，折线图以相邻点的中线划分。只保留一个键盘焦点。
  function pointAt(event: MouseEvent) {
    const count = visibleBuckets.length;
    if (!count || !plotWidth) return;
    keyboard = false;
    const fraction = Math.max(0, Math.min(1, event.offsetX / plotWidth));
    const index = $chartMode === "line" ? Math.round(fraction * (count - 1)) : Math.floor(fraction * count);
    hoveredIdx = Math.min(count - 1, index);
  }

  function focusBucket(index: number) {
    const count = visibleBuckets.length;
    if (!count) return;
    keyboard = true;
    hoveredIdx = Math.max(0, Math.min(index, count - 1));
    tooltip?.aim(bucketCenter(hoveredIdx, count, $chartMode === "line"));
  }

  function moveBucket(event: KeyboardEvent) {
    const last = visibleBuckets.length - 1;
    if (event.key === "Escape") {
      onLeave();
      return;
    }
    const from = hoveredIdx < 0 ? last : hoveredIdx;
    const to = event.key === "ArrowLeft" ? from - 1 : event.key === "ArrowRight" ? from + 1
      : event.key === "Home" ? 0 : event.key === "End" ? last : null;
    if (to == null) return;
    event.preventDefault();
    focusBucket(to);
  }

  function drillDown(event: MouseEvent) {
    if (event.detail) pointAt(event);
    if (pointed?.sort_key && pointed.segments.length) inspectBucket(pointed.sort_key);
  }

  function prefersReducedMotion(): boolean {
    return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  function onLeave() {
    keyboard = false;
    hoveredIdx = -1;
  }

  $effect(() => {
    if (hoveredIdx >= visibleBuckets.length) onLeave();
  });

  function segDisplayName(modelKey: string, modelName: string): string {
    if (modelKey === "project:none") return $tr.breakdown.noProject;
    if (modelKey === "project:other") return $tr.chart.otherProjects;
    return segmentMode === "model" ? readableModel(modelName) : localModelLabel(modelName);
  }

  let legendModels = $derived(() => {
    const agg = new Map<string, { key: string; name: string; cost: number }>();
    for (const b of visibleBuckets) {
      for (const s of b.segments) {
        const existing = agg.get(s.model_key);
        if (existing) {
          existing.cost += val(s);
        } else {
          agg.set(s.model_key, { key: s.model_key, name: segDisplayName(s.model_key, s.model), cost: val(s) });
        }
      }
    }
    return Array.from(agg.values())
      .sort((a, b) => b.cost - a.cost)
      .map(({ key, name }) => ({ key, name }));
  });

  // Line chart series: each model's own value per bucket (the lines overlap,
  // they don't stack), plus a neutral total line once two models share it.
  let lineValues = $derived(lineSeriesValues(visibleBuckets, legendModels().map((m) => m.key), val));
  let bucketTotals = $derived(visibleBuckets.map((b) => b.total));
  let noCost = $derived(!byTokens && !bucketTotals.some((value) => value > 0));
  let hasTotalLine = $derived(lineValues.length > 1);
  let showTotal = $derived(hasTotalLine && $chartShowTotal);

  // Bars stack, so the busiest bucket's total sets their scale; the line chart
  // fits whatever it currently draws.
  let maxCost = $derived(Math.max(
    $chartMode === "line"
      ? lineChartPeak(lineValues, bucketTotals, showTotal)
      : Math.max(...bucketTotals),
    0.01,
  ));

  // Toggling the total line refits the axis. The plot's scale glides to the
  // new fit so the model lines ease to their heights rather than jump; data,
  // tab and metric changes still land at once.
  const SCALE_GLIDE_MS = 210;
  const TOTAL_FADE_MS = 140;
  const plotMax = new Tween(untrack(() => niceMax(maxCost)), { easing: cubicOut });
  let glideScale = false;
  $effect.pre(() => {
    const target = niceMax(maxCost);
    plotMax.set(target, { duration: glideScale && !prefersReducedMotion() ? SCALE_GLIDE_MS : 0 });
  });

  $effect(() => {
    void dataKey; void $chartMode; void $chartMetric; void segmentMode;
    highlightedKey = "";
    onLeave();
  });

  async function toggleTotal() {
    glideScale = true;
    chartShowTotal.update((on) => !on);
    await tick();
    glideScale = false;
  }

  function totalFadeMs(): number {
    return prefersReducedMotion() ? 0 : TOTAL_FADE_MS;
  }

  // Read from the plot's scale, so while it glides after a Total toggle the
  // labels count along with the lines; at any other time it equals the target.
  let yTicks = $derived(() => {
    const nice = plotMax.current;
    const divisions = chartHeight > 150 ? 4 : 2;
    return Array.from({ length: divisions + 1 }, (_, index) => ({
      val: nice * (divisions - index) / divisions,
      y: chartHeight * index / divisions,
    }));
  });

  function niceMax(v: number): number {
    if (!(v > 0)) return 1;
    const peak = byTokens ? Math.max(4, v) : v;
    const magnitude = 10 ** Math.floor(Math.log10(peak));
    const rounded = [1, 1.2, 1.6, 2, 2.4, 3, 4, 5, 6, 8, 10].find((step) => step * magnitude >= peak);
    return (rounded ?? 10) * magnitude;
  }

  function yLabel(v: number): string {
    if (byTokens) return formatAxisTokens(v);
    const sym = currencySymbol();
    const c = convertCost(v);
    if (c === 0) return `${sym}0`;
    if (c < 0.1) return sym + c.toFixed(3);
    if (c < 10) return sym + Number(c.toFixed(2));
    return `${sym}${Math.round(c)}`;
  }

  function sortedSegments(bucket: ChartBucket | null): ChartBucket["segments"] {
    if (!bucket) return [];
    // Merge segments with the same model_key (e.g. from local + remote devices).
    const merged = new Map<string, ChartBucket["segments"][0]>();
    for (const seg of bucket.segments) {
      const existing = merged.get(seg.model_key);
      if (existing) {
        existing.cost += seg.cost;
        existing.tokens += seg.tokens;
        existing.pricing_available = existing.pricing_available !== false && seg.pricing_available !== false;
      } else {
        merged.set(seg.model_key, { ...seg });
      }
    }
    return Array.from(merged.values()).sort((a, b) => val(b) - val(a));
  }


  // 占比与明细共用整个统计周期，趋势图的时间轴截断不改变合计。
  let pieSlices = $derived.by(() => {
    const merged = new Map<string, { key: string; name: string; cost: number; tokens: number }>();
    for (const b of filteredBuckets) {
      for (const s of b.segments) {
        const existing = merged.get(s.model_key);
        if (existing) {
          existing.cost += s.cost;
          existing.tokens += s.tokens;
        } else {
          merged.set(s.model_key, { key: s.model_key, name: segDisplayName(s.model_key, s.model), cost: s.cost, tokens: s.tokens });
        }
      }
    }
    return Array.from(merged.values()).filter((s) => val(s) > 0).sort((a, b) => val(b) - val(a));
  });
  let pieTotal = $derived(pieSlices.reduce((sum, s) => sum + val(s), 0));
  // 高度集中时把环图压成一行，优先展示可展开的完整明细。
  let panelWidth = $state(0);
  let compactPie = $derived($chartMode === "pie" &&
    (panelWidth <= 760 || (pieTotal > 0 && val(pieSlices[0]) >= pieTotal * .9)));
  let hoveredSlice = $derived(highlightedKey ? pieSlices.findIndex((slice) => slice.key === highlightedKey) : -1);

  // Donut geometry: square viewBox, laid out as a fixed square on the left of
  // a flex row with the breakdown panel filling the rest.
  const PIE_VB = 100;
  const PIE_CX = PIE_VB / 2;
  const PIE_CY = PIE_VB / 2;
  const PIE_R_OUTER = 44;
  const PIE_R_INNER = 34;
  const PIE_GAP_RAD = 0.018;
  /** The hit sectors reach a little past the ring so a pointer skimming its
   * outer edge stays on the slice. */
  const PIE_HIT_PAD = 2;

  /** `path` draws the ring segment; `hit` is its gapless sector for hover. */
  interface PieArc { key: string; name: string; value: number; path: string; hit: string; pct: number; }

  let pieArcs = $derived((): PieArc[] => {
    const slices = pieSlices;
    const total = pieTotal;
    if (total <= 0 || slices.length === 0) return [];
    const hits = pieHitSectorPaths(slices.map((s) => val(s)), PIE_CX, PIE_CY, PIE_R_OUTER + PIE_HIT_PAD);
    if (slices.length === 1) {
      return [{
        key: slices[0].key,
        name: slices[0].name,
        value: val(slices[0]),
        path: donutFullRing(),
        hit: hits[0],
        pct: 1,
      }];
    }
    let angle = -Math.PI / 2;
    return slices.map((s, i) => {
      const span = (val(s) / total) * Math.PI * 2;
      const gap = Math.min(PIE_GAP_RAD, span / 2);
      const a0 = angle + gap / 2;
      const a1 = angle + span - gap / 2;
      const arc: PieArc = {
        key: s.key,
        name: s.name,
        value: val(s),
        path: donutArc(a0, a1),
        hit: hits[i],
        pct: val(s) / total,
      };
      angle += span;
      return arc;
    });
  });

  function donutArc(a0: number, a1: number): string {
    const large = a1 - a0 > Math.PI ? 1 : 0;
    const x0o = PIE_CX + PIE_R_OUTER * Math.cos(a0);
    const y0o = PIE_CY + PIE_R_OUTER * Math.sin(a0);
    const x1o = PIE_CX + PIE_R_OUTER * Math.cos(a1);
    const y1o = PIE_CY + PIE_R_OUTER * Math.sin(a1);
    const x0i = PIE_CX + PIE_R_INNER * Math.cos(a1);
    const y0i = PIE_CY + PIE_R_INNER * Math.sin(a1);
    const x1i = PIE_CX + PIE_R_INNER * Math.cos(a0);
    const y1i = PIE_CY + PIE_R_INNER * Math.sin(a0);
    return `M ${x0o} ${y0o} A ${PIE_R_OUTER} ${PIE_R_OUTER} 0 ${large} 1 ${x1o} ${y1o} L ${x0i} ${y0i} A ${PIE_R_INNER} ${PIE_R_INNER} 0 ${large} 0 ${x1i} ${y1i} Z`;
  }

  function donutFullRing(): string {
    const ro = PIE_R_OUTER;
    const ri = PIE_R_INNER;
    return `M ${PIE_CX - ro} ${PIE_CY} a ${ro} ${ro} 0 1 0 ${ro * 2} 0 a ${ro} ${ro} 0 1 0 ${-ro * 2} 0 M ${PIE_CX - ri} ${PIE_CY} a ${ri} ${ri} 0 1 1 ${ri * 2} 0 a ${ri} ${ri} 0 1 1 ${-ri * 2} 0`;
  }

  function sliceAriaLabel(arc: PieArc): string {
    return `${arc.name}: ${fmtVal(arc.value)} (${(arc.pct * 100).toFixed(1)}%)`;
  }

  // 桌面按每个时间桶分配等宽命中区，少量数据时限制柱宽，避免单柱铺满。
  let slotWidth = $derived(chartWidth / Math.max(visibleBuckets.length, 1));
  let barWidth = $derived(Math.min(80, slotWidth * 0.76));

  function barX(i: number): number {
    return (i + 0.5) * slotWidth - barWidth / 2;
  }

  // Line chart: one overlapping (unstacked) line per model, on the gliding scale.
  let lineData = $derived(() =>
    legendModels().map((m, si) => ({ key: m.key, name: m.name, points: linePoints(lineValues[si], plotMax.current) })),
  );

  // The total line always sits on the totals' own scale, which is the plot's
  // whenever it shows: it fades in place while the model lines glide around it.
  let totalPoints = $derived(
    hasTotalLine ? linePoints(bucketTotals, niceMax(Math.max(...bucketTotals, 0.01))) : [],
  );

  function linePoints(values: number[], niceM: number): Array<{x: number; y: number}> {
    const n = visibleBuckets.length;
    return values.map((v, i) => ({
      x: bucketCenter(i, n, true) * chartWidth,
      y: chartHeight - (v / niceM) * chartHeight,
    }));
  }

  // Smooth SVG path from points (cardinal spline approximation)
  function smoothPath(pts: Array<{x: number; y: number}>): string {
    if (pts.length === 0) return "";
    if (pts.length === 1) return `M${pts[0].x},${pts[0].y}`;
    let d = `M${pts[0].x},${pts[0].y}`;
    for (let i = 1; i < pts.length; i++) {
      const prev = pts[i - 1];
      const curr = pts[i];
      const cpx = (prev.x + curr.x) / 2;
      d += ` C${cpx},${prev.y} ${cpx},${curr.y} ${curr.x},${curr.y}`;
    }
    return d;
  }

  function areaPath(pts: Array<{x: number; y: number}>): string {
    if (pts.length === 0) return "";
    const line = smoothPath(pts);
    const last = pts[pts.length - 1];
    const first = pts[0];
    return `${line} L${last.x},${chartHeight} L${first.x},${chartHeight} Z`;
  }

  function bucketAriaLabel(bucket: ChartBucket): string {
    return `${bucket.label}: ${fmtVal(bucket.total)}`;
  }

</script>

<div
  class="ch desktop"
  class:compact-pie={compactPie}
  bind:clientWidth={panelWidth}
  onmouseleave={onLeave}
  role="region"
  aria-label={$tr.chart.aria}
>
  <div class="ch-top">
    <div class="ch-left">
      <span class="ch-t">{chartTitle}</span>
      {#if $chartMode === "line" && hasTotalLine}
        <!-- Legend chip for the total line: labels it and toggles it -->
        <button
          type="button"
          class="total-chip"
          class:on={showTotal}
          aria-pressed={showTotal}
          title={showTotal ? $tr.chart.hideTotalLine : $tr.chart.showTotalLine}
          onclick={toggleTotal}
          transition:fade={{ duration: prefersReducedMotion() ? 0 : 120 }}
        >
          <svg class="total-swatch" width="14" height="6" viewBox="0 0 14 6" aria-hidden="true">
            <!-- Each side's stroke stops at the dot's edge, never inside it -->
            <path class="swatch-seg track left" d="M0.5,3 H4.8" pathLength="1"/>
            <path class="swatch-seg ink left" d="M0.5,3 H4.8" pathLength="1"/>
            <path class="swatch-seg track right" d="M9.2,3 H13.5" pathLength="1"/>
            <path class="swatch-seg ink right" d="M9.2,3 H13.5" pathLength="1"/>
            <circle class="swatch-ring" cx="7" cy="3" r="1.75"/>
            <circle class="swatch-fill" cx="7" cy="3" r="2.25"/>
          </svg>
          {$tr.chart.total}
        </button>
      {/if}
    </div>
    <div class="ch-right">
      <div class="tabbar mode-toggle seg-toggle">
        <button type="button" class:on={!byTokens} aria-pressed={!byTokens} title={$tr.chart.showCost} onclick={() => chartMetric.set("cost")}>{msg("费用")}</button>
        <button type="button" class:on={byTokens} aria-pressed={byTokens} title={$tr.chart.showTokens} onclick={() => chartMetric.set("tokens")}>{msg("Token")}</button>
      </div>
      {#if canGroupProjects || agentBuckets?.length}
        <div class="tabbar mode-toggle seg-toggle">
          <button type="button" class:on={segmentMode === "model"} aria-pressed={segmentMode === "model"} title={$tr.chart.byModel} onclick={() => chartSegmentMode.set("model")}>{$tr.breakdown.models}</button>
          {#if agentBuckets?.length}
            <button type="button" class:on={segmentMode === "agent"} aria-pressed={segmentMode === "agent"}
              title={msg("按应用来源分组")} onclick={() => chartSegmentMode.set("agent")}>{msg("来源")}</button>
          {/if}
          {#if canGroupProjects}
            <button type="button" class:on={segmentMode === "project"} aria-pressed={segmentMode === "project"} title={$tr.chart.byProject} onclick={() => chartSegmentMode.set("project")}>{$tr.breakdown.projects}</button>
          {/if}
        </div>
      {/if}
      <div class="tabbar mode-toggle">
        <button
          type="button"
          class:on={$chartMode === "bar"}
          aria-label={$tr.chart.showBar}
          aria-pressed={$chartMode === "bar"}
          title={$tr.chart.showBar}
          onclick={() => chartMode.set("bar")}
        >
          <svg width="10" height="10" viewBox="0 0 10 10">
            <rect x="1" y="4" width="2" height="6" rx=".5" fill="currentColor"/>
            <rect x="4" y="1" width="2" height="9" rx=".5" fill="currentColor"/>
            <rect x="7" y="3" width="2" height="7" rx=".5" fill="currentColor"/>
          </svg>
        </button>
        <button
          type="button"
          class:on={$chartMode === "line"}
          aria-label={$tr.chart.showLine}
          aria-pressed={$chartMode === "line"}
          title={$tr.chart.showLine}
          onclick={() => chartMode.set("line")}
        >
          <svg width="10" height="10" viewBox="0 0 10 10">
            <path d="M1,7 C3,3 5,5 9,2" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round"/>
          </svg>
        </button>
        <button
          type="button"
          class:on={$chartMode === "pie"}
          aria-label={$tr.chart.showPie}
          aria-pressed={$chartMode === "pie"}
          title={$tr.chart.showPie}
          onclick={() => chartMode.set("pie")}
        >
          <svg width="10" height="10" viewBox="0 0 10 10">
            <circle cx="5" cy="5" r="4" fill="none" stroke="currentColor" stroke-width="1"/>
            <path d="M5,5 L5,1 A4,4 0 0 1 8.46,7 Z" fill="currentColor"/>
          </svg>
        </button>
      </div>
    </div>
  </div>

  {#snippet detailRows(displayed: ChartBucket)}
    {@const segs = sortedSegments(displayed)}
    <!-- 留出四分之一绘图区供提示框跟随指针，短窗口中把尾部条目合并。 -->
    {@const capacity = Math.max(2, Math.min(9, Math.floor((plotHeight * 0.8 - 70) / 22)))}
    {@const limit = segs.length > capacity ? capacity - 1 : segs.length}
    {@const extra = segs.length > limit ? segs.slice(limit) : []}
    <div class="detail-head">
      <span class="detail-label">{displayed.label}</span>
      <span class="detail-total">{fmtVal(displayed.total)}{byTokens ? msg(" Token") : ""}</span>
    </div>
    {#if segs.length > 0}
      <div class="detail-rows">
        {#each segs.slice(0, limit) as seg}
          <div class="detail-row">
            <span class="detail-dot" style="background:{segmentColorFn(seg.model_key)}"></span>
            <span class="detail-name">{segDisplayName(seg.model_key, seg.model)}</span>
            <span class="detail-cost">{byTokens ? formatTokens(seg.tokens) : formatModelCost(seg.cost, seg.pricing_available, seg.model_key, $tr)}</span>
          </div>
        {/each}
        {#if extra.length}
          <div class="detail-row">
            <span class="detail-name">{msg("其余 {0} 个{1}", extra.length, segmentNoun)}</span>
            <span class="detail-cost">{fmtVal(extra.reduce((sum, seg) => sum + val(seg), 0))}</span>
          </div>
        {/if}
      </div>
    {/if}
  {/snippet}

  <div class="chart-body" class:pie-mode={$chartMode === "pie"}>
    <!-- Y-axis labels (hidden in pie mode) -->
    {#if $chartMode !== "pie" && !noCost}
      <div class="y-axis">
        {#each yTicks() as tick}
          <span class="y-label" style="top: {tick.y / chartHeight * 100}%">{yLabel(tick.val)}</span>
        {/each}
      </div>
    {/if}

    <!-- Chart area -->
    <div
      class="chart-area"
      bind:clientWidth={plotWidth}
      bind:clientHeight={plotHeight}
      role="group"
      aria-label={$tr.chart.aria}
      onmouseleave={onLeave}
    >
      {#key `${dataKey}-${$chartMode}-${$chartMetric}`}
      <div class="chart-fade">
        {#if noCost}
          <div class="pie-empty-state">{msg("该时段暂无费用记录")}</div>
        {:else if $chartMode === "pie"}
          <!-- PIE / DONUT CHART -->
          {@const arcs = pieArcs()}
          {@const total = pieTotal}
          <div
            class="pie-wrap"
            role="group"
            aria-label={$tr.chart.shareAria(byTokens, segmentNoun)}
          >
            {#if arcs.length === 0}
              <div class="pie-empty-state">{$tr.chart.noData}</div>
            {:else}
              {@const focus = hoveredSlice >= 0 ? arcs[hoveredSlice] : null}
              <svg viewBox="0 0 {PIE_VB} {PIE_VB}" preserveAspectRatio="xMidYMid meet" class="pie-donut">
                <g>
                  {#each arcs as arc, i}
                    <path
                      d={arc.path}
                      fill={segmentColorFn(arc.key)}
                      class="pie-slice"
                      class:dim={hoveredSlice !== -1 && hoveredSlice !== i}
                      class:active={hoveredSlice === i}
                      role="img"
                      aria-label={sliceAriaLabel(arc)}
                    />
                  {/each}
                </g>
                <text x={PIE_CX} y={PIE_CY - 5} text-anchor="middle" dominant-baseline="central" class="pie-center-label">
                  {focus ? fmtVal(focus.value) : $tr.chart.total}
                </text>
                <text x={PIE_CX} y={PIE_CY + 7} text-anchor="middle" dominant-baseline="central" class="pie-center-value">
                  {focus ? `${(focus.pct * 100).toFixed(1)}%` : fmtVal(total)}
                </text>
                <!-- Gapless hit sectors over the whole disc: inside it the
                     pointer is always on exactly one slice, so sliding between
                     two categories never crosses a spot nobody owns (the ring
                     gaps, the hole) and the centre never flashes the total on
                     the way. -->
                <g class="pie-hit" aria-hidden="true" onmouseleave={() => highlightedKey = ""}>
                  {#each arcs as arc}
                    <path
                      d={arc.hit}
                      class="pie-hit-sector"
                      role="presentation"
                      onmouseenter={() => highlightedKey = arc.key}
                    />
                  {/each}
                </g>
              </svg>

              {@const item = focus ?? arcs[0]}
              <div class="pie-caption" title={item.name}>
                <span>{focus ? (segmentMode === "project" ? msg("当前项目") : segmentMode === "agent" ? msg("当前来源") : msg("当前模型")) : byTokens ? msg("用量最高") : msg("费用最高")}</span>
                <i style:background={segmentColorFn(item.key)}></i>
                <b>{item.name}</b>
                {#if compactPie || !focus}<strong>{shareLabel(item.pct * 100)}</strong>{/if}
              </div>
              {#if compactPie}
                <div class="share-summary">
                  <b>{fmtVal(item.value)}{byTokens ? msg(" Token") : ""}</b>
                  {#if arcs.length > 1}
                    <span>{msg("其余合计")} {fmtVal(total - item.value)}{byTokens ? msg(" Token") : ""}</span>
                  {/if}
                </div>
              {/if}
            {/if}
          </div>

        {:else if $chartMode === "bar"}
          <!-- BAR CHART -->
          <svg viewBox="0 0 {chartWidth} {chartHeight}" preserveAspectRatio="none" class="chart-svg">
            <!-- Grid lines -->
            {#each yTicks() as tick}
              <line x1="0" y1={tick.y} x2={chartWidth} y2={tick.y} style="stroke: var(--border)" stroke-width="1"/>
            {/each}

            {#each visibleBuckets as bucket, i}
              {@const niceM = niceMax(maxCost)}
              {@const x = barX(i)}
              {@const isActive = hoveredIdx === i}
              {@const segs = sortedSegments(bucket)}
              <g
                class="bar-group"
                role="img"
                aria-label={bucketAriaLabel(bucket)}
              >
                <!-- Invisible hit area -->
                <rect x={i * slotWidth} y="0" width={slotWidth} height={chartHeight}
                  fill={isActive ? "var(--tide)" : "transparent"} fill-opacity="0.07" />

                <!-- Stacked segments (bottom to top, sorted by cost desc) -->
                {#each segs as seg, si}
                  {@const segH = (val(seg) / niceM) * chartHeight}
                  {@const prevH = segs.slice(0, si).reduce((a, s) => a + (val(s) / niceM) * chartHeight, 0)}
                  {@const segY = chartHeight - prevH - segH}
                  <rect
                    x={x}
                    y={segY}
                    width={barWidth}
                    height={segH > 0 ? Math.max(segH, 0.35) : 0}
                    rx="2.5"
                    fill={segmentColorFn(seg.model_key)}
                    opacity={highlightedKey ? (seg.model_key === highlightedKey ? 1 : 0.19) : isActive ? 1 : hoveredIdx < 0 ? 0.86 : 0.68}
                    class="bar-seg"
                  />
                {/each}
              </g>
            {/each}
          </svg>

        {:else}
          <!-- LINE CHART -->
          <svg viewBox="0 0 {chartWidth} {chartHeight}" preserveAspectRatio="none" class="chart-svg line-svg">
            <!-- Grid lines -->
            {#each yTicks() as tick}
              <line x1="0" y1={tick.y} x2={chartWidth} y2={tick.y} style="stroke: var(--border)" stroke-width="1"/>
            {/each}

            <defs>
              {#each lineData() as ld, index}
                <linearGradient id="grad-{index}" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stop-color={segmentColorFn(ld.key)} stop-opacity="0.25"/>
                  <stop offset="100%" stop-color={segmentColorFn(ld.key)} stop-opacity="0.02"/>
                </linearGradient>
              {/each}
            </defs>

            {#each lineData() as ld, index}
              <g class="line-series" class:muted={highlightedKey !== "" && ld.key !== highlightedKey}>
                <!-- Area fill -->
                <path d={areaPath(ld.points)} fill="url(#grad-{index})" class="area-path"/>
                <!-- Line -->
                <path
                  d={smoothPath(ld.points)}
                  pathLength="1"
                  fill="none"
                  stroke={segmentColorFn(ld.key)}
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  class="line-path"
                />
                <!-- Dots -->
                {#each ld.points as pt, i}
                  <circle
                    cx={pt.x} cy={pt.y} r={hoveredIdx === i ? 3.5 : 2}
                    fill={segmentColorFn(ld.key)}
                    class="dot"
                  />
                {/each}
              </g>
            {/each}

            <!-- Total, drawn last so it sits over the model lines -->
            {#if showTotal}
              <g class="line-series" class:muted={!!highlightedKey} transition:fade={{ duration: totalFadeMs() }}>
                <path
                  d={smoothPath(totalPoints)}
                  pathLength="1"
                  fill="none"
                  style="stroke: var(--t2)"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  class="line-path"
                />
                {#each totalPoints as pt, i}
                  <circle
                    cx={pt.x} cy={pt.y} r={hoveredIdx === i ? 3.5 : 2}
                    class="dot"
                    style="fill: var(--t2)"
                  />
                {/each}
              </g>
            {/if}

            <!-- Hover vertical line -->
            {#if hoveredIdx >= 0}
              {@const hx = bucketCenter(hoveredIdx, visibleBuckets.length, true) * chartWidth}
              <line x1={hx} y1="0" x2={hx} y2={chartHeight} style="stroke: var(--t3); pointer-events: none" stroke-width="1" stroke-dasharray="3,3"/>
            {/if}
          </svg>
        {/if}
      </div>
      {/key}
      {#if $chartMode !== "pie" && !noCost}
        {#if visibleBuckets.length}
          <button type="button" class="time-probe" class:available={!!pointed?.segments.length}
            aria-label={pointed ? bucketAriaLabel(pointed) + (pointed.segments.length ? msg("，回车查看请求") : msg("，无请求"))
              : msg("使用左右方向键选择时段，回车查看请求")}
            aria-keyshortcuts="ArrowLeft ArrowRight Home End Enter Escape"
            onpointerenter={pointAt} onpointermove={pointAt}
            onfocus={(e) => { if (e.currentTarget.matches(":focus-visible")) focusBucket(visibleBuckets.length - 1); }}
            onkeydown={moveBucket} onblur={onLeave} onclick={drillDown}></button>
        {/if}
        <ChartTooltip bind:this={tooltip} width={Math.max(166, Math.min(228, plotWidth / 2 - 16))}>
          {#if pointed}
            {@render detailRows(pointed)}
            {#if pointed.sort_key && pointed.segments.length}
              <div class="inspect-hint">{keyboard ? msg("按回车查看该时段请求") : msg("点击查看该时段请求")}</div>
            {/if}
          {/if}
        </ChartTooltip>
      {/if}
    </div>
  </div>

  {#if $chartMode !== "pie" && !noCost}
    <div class="desktop-axis">
      {#each axisTicks as tick}
        <span style:left={tick.position * 100 + "%"}>{tick.label}</span>
      {/each}
    </div>
  {/if}

  {#key dataKey + segmentMode}
    <div class="details">
      {@render legend()}
    </div>
  {/key}
</div>

<style>
  .ch { position: relative; }
  .ch-top { display: flex; justify-content: space-between; align-items: center; margin-bottom: 10px; gap: 8px; }
  .ch-left { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .ch-t { font: 500 var(--fs-fine)/1 var(--font-ui); color: var(--t3); flex-shrink: 0; }

  /* Total-line legend chip. Its swatch is the line in miniature and draws in
     step by step, the way the chart's own lines draw in: the left stroke runs
     up to the dot, the dot fills out from its centre, the right stroke carries
     on. Off plays it backwards and leaves a faint track and an empty ring. */
  .total-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 16px;
    padding: 0 6px 0 5px;
    flex-shrink: 0;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--t4);
    font: 500 var(--fs-fine)/1 var(--font-ui);
    cursor: var(--cursor-action);
    transition:
      color var(--t-fast) ease,
      background var(--t-fast) ease;
  }
  .total-chip:hover { color: var(--t3); background: var(--surface-2); }
  .total-chip.on { color: var(--t2); background: var(--surface-2); }
  .total-chip.on:hover { color: var(--t1); background: var(--surface-hover); }
  .total-chip:active { background: var(--surface-press); }
  .total-chip:focus-visible { outline: var(--focus-ring); outline-offset: 1px; }
  .total-swatch { flex-shrink: 0; overflow: visible; }
  /* The colour tokens are translucent, so no two swatch shapes may overlap at
     rest or the overlap reads darker. Each stroke is split between ink (the
     drawn part) and track (the rest) by complementary dash patterns that move
     together; the fill covers the ring while the ring fades out. */
  .swatch-seg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.25;
    stroke-dashoffset: 1;
    transition: stroke-dashoffset 100ms var(--ease-out);
  }
  .swatch-seg.ink { stroke-dasharray: 1 1; }
  .swatch-seg.track { stroke-dasharray: 0 1 1 0; opacity: 0.35; }
  .swatch-ring {
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
    transition: opacity 100ms ease 80ms;
  }
  .swatch-fill {
    fill: currentColor;
    transform-box: fill-box;
    transform-origin: center;
    transform: scale(0);
    transition: transform 100ms cubic-bezier(0.4, 0, 1, 1) 80ms;
  }
  /* Turning off: right stroke retracts, the dot empties, then the left. */
  .swatch-seg.left { transition-delay: 160ms; }
  /* Turning on: left stroke, the dot (with a slight overshoot), right stroke. */
  .total-chip.on .swatch-seg { stroke-dashoffset: 0; transition-duration: 120ms; }
  .total-chip.on .swatch-seg.left { transition-delay: 0ms; }
  .total-chip.on .swatch-seg.right { transition-delay: 210ms; }
  .total-chip.on .swatch-ring { opacity: 0; transition: opacity 150ms ease 100ms; }
  .total-chip.on .swatch-fill {
    transform: scale(1);
    transition: transform 150ms var(--ease-out) 100ms;
  }
  @media (prefers-reduced-motion: reduce) {
    .total-chip,
    .total-chip .swatch-seg,
    .total-chip.on .swatch-seg,
    .total-chip .swatch-ring,
    .total-chip.on .swatch-ring,
    .total-chip .swatch-fill,
    .total-chip.on .swatch-fill { transition: none; }
  }
  .ch-right { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }

  .y-axis { position: relative; flex-shrink: 0; width: var(--axis-width); }
  .y-label {
    position: absolute;
    right: 0;
    font: 500 var(--fs-fine)/1 var(--font-ui);
    color: var(--t2);
    font-variant-numeric: tabular-nums;
    white-space: nowrap; /* a label wider than the column must not wrap off its tick */
    transform: translateY(-50%);
  }

  .chart-area { position: relative; flex: 1; min-width: 0; }
  .chart-svg {
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .pie-wrap { display: flex; align-items: center; }
  .pie-donut { overflow: visible; }
  .pie-slice {
    pointer-events: none;
    opacity: 0.92;
    transition: opacity 100ms ease;
  }
  .pie-slice.dim { opacity: 0.28; }
  .pie-slice.active { opacity: 1; }
  .pie-center-label {
    font: 500 var(--fs-small)/1 var(--font-ui);
    fill: var(--t3);
    pointer-events: none;
  }
  .pie-center-value {
    font: 600 var(--fs-body)/1 var(--font-ui);
    fill: var(--t1);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .pie-hit-sector {
    fill: transparent;
    pointer-events: fill;
    cursor: var(--cursor-action);
  }
  .pie-empty-state {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    font: 500 var(--fs-label)/1 var(--font-ui);
    color: var(--t3);
  }

  .detail-head {
    display: flex; justify-content: space-between; align-items: baseline;
    margin-bottom: 5px;
  }
  .detail-label { font: 600 var(--fs-label)/1 var(--font-ui); color: var(--t1); }
  .detail-total { font: 600 var(--fs-label)/1 var(--font-ui); color: var(--t1); font-variant-numeric: tabular-nums; }
  .detail-rows {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .detail-row { display: flex; align-items: center; gap: 5px; }
  .detail-dot { width: 5px; height: 5px; border-radius: 1.5px; flex-shrink: 0; }
  .detail-name { font: 400 var(--fs-label)/1 var(--font-ui); color: var(--t2); flex: 1; }
  .detail-cost { font: 500 var(--fs-label)/1 var(--font-ui); color: var(--t1); font-variant-numeric: tabular-nums; }

  .ch.desktop {
    --axis-width: 52px;
    display: grid;
    grid-template:
      "toolbar toolbar" auto
      "chart   details" minmax(160px, 1fr)
      "axis    details" auto
      / minmax(0, 1fr) clamp(336px, 38%, 650px);
    min-width: 0;
    padding: 0;
  }
  /* 圆环受短边限制，将多余的宽度留给可读的名称、数值和占比。 */
  .ch.desktop:has(> .pie-mode) {
    grid-template-columns: clamp(244px, 31%, 405px) minmax(0, 1fr);
  }
  .desktop .ch-top {
    grid-area: toolbar;
    padding: 10px var(--inset);
    margin: 0;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
    gap: 10px;
  }
  .details {
    grid-area: details;
    container-type: size;
    contain: size;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    scrollbar-color: var(--scope-sub) transparent;
    border-left: 1px solid var(--border);
  }
  .desktop .ch-t {
    color: var(--t1);
    font-weight: 550;
    font-size: var(--fs-strong);
  }
  .desktop .total-chip {
    height: 26px;
    padding: 0 8px;
  }
  .mode-toggle {
    --segments: 3;
    --index: 0;
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
  }
  .mode-toggle:has(> button:nth-child(2):last-child) { --segments: 2; }
  .mode-toggle:has(button:nth-child(2).on) { --index: 1; }
  .mode-toggle:has(button:nth-child(3).on) { --index: 2; }
  .mode-toggle button {
    position: relative;
    display: grid;
    place-items: center;
    width: 28px;
    height: 22px;
    border: 0;
    border-radius: var(--tabbar-thumb-radius);
    color: var(--t2);
    background: transparent;
    cursor: var(--cursor-action);
    transition: color var(--t-fast);
  }
  .mode-toggle button.on { color: var(--tide); }
  .mode-toggle button:hover:not(.on) { color: var(--t1); }
  .mode-toggle button svg { width: 14px; height: 14px; }
  .seg-toggle button {
    width: auto;
    padding: 0 9px;
    font: 500 var(--fs-small)/1 var(--font-ui);
  }
  .desktop .chart-body {
    display: flex;
    grid-area: chart;
    padding: 22px 24px 0 10px;
    gap: 10px;
    min-width: 0;
    align-items: stretch;
  }
  .desktop .chart-body.pie-mode {
    padding: 12px var(--inset);
  }
  .time-probe {
    position: absolute;
    inset: 0;
    width: 100%;
    padding: 0;
    background: transparent;
    border: none;
    cursor: crosshair;
    touch-action: pan-y;
  }
  .time-probe.available { cursor: pointer; }
  .time-probe:focus-visible { outline: 2px solid var(--tide); outline-offset: 3px; border-radius: 3px; }
  .inspect-hint { color: var(--tide-secondary); font-size: var(--fs-small); margin-top: 6px; }
  @keyframes chartChange {
    from { opacity: .7; }
    to { opacity: 1; }
  }
  .desktop .chart-fade {
    animation: chartChange var(--t-fast) var(--ease-out);
    position: absolute;
    inset: 0;
    min-height: 0;
  }
  .desktop .pie-wrap, .desktop .pie-empty-state { height: 100%; }
  .desktop .pie-wrap { flex-direction: column; justify-content: center; gap: 6px; padding: 0; }
  .desktop .pie-donut {
    flex: 0 1 auto;
    width: min(100%, 342px);
    height: min(calc(100% - 26px), 342px);
    min-height: 0;
  }
  .pie-caption {
    display: flex;
    align-items: center;
    gap: 7px;
    max-width: 96%;
    min-width: 0;
    line-height: 20px;
    color: var(--t3);
    white-space: nowrap;
    font: 400 12px/20px var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  .pie-caption i { width: 7px; height: 7px; margin-left: 5px; border-radius: 2px; flex: none; }
  .pie-caption b { font-weight: 500; color: var(--t1); overflow: hidden; text-overflow: ellipsis; }
  .pie-caption strong { color: var(--t1); font-weight: 600; }
  .pie-caption span, .pie-caption strong { flex: none; }
  .desktop .pie-center-label { font-size: 5.4px; }
  .desktop .pie-center-value { font-size: 7.5px; }
  @container (max-width: 1000px) {
    .desktop .ch-right { gap: 4px; }
    .desktop .mode-toggle button { width: 27px; }
    .desktop .seg-toggle button { width: auto; padding: 0 7px; }
    .desktop .total-chip { padding: 0 4px; }
    .desktop .pie-wrap { gap: 4px; }
  }
  .desktop-axis {
    grid-area: axis;
    position: relative;
    height: 16px;
    margin: 10px 24px 12px calc(var(--axis-width) + 20px);
  }
  .line-series.muted { opacity: .18; }
  @media (prefers-reduced-motion: no-preference) {
    .desktop .line-series { transition: opacity 100ms ease; }
  }
  @media (max-height: 730px) {
    .desktop .ch-top { padding-block: 7px; }
    .desktop .chart-body { padding-top: 16px; }
    .desktop .chart-body.pie-mode { padding-block: 6px; }
    .desktop .pie-center-label { font-size: 6.5px; }
    .desktop .pie-center-value { font-size: 9.5px; }
    .desktop-axis { margin-block: 7px 8px; }
  }
  @container (max-width: 760px) {
    .ch.desktop, .ch.desktop:has(> .pie-mode) {
      grid-template: "toolbar" auto "chart" clamp(130px, 35vh - 82px, 250px) "axis" auto "details" minmax(min-content, 1fr) / minmax(0, 1fr);
    }
    /* 上下排列时整页滚动，明细不再夹在图表和构成条之间单独滚动。 */
    .details {
      container-type: inline-size;
      contain: layout;
      overflow: visible;
      min-height: min-content;
      border-left: 0;
      border-top: 1px solid var(--border);
    }
  }
  .ch.desktop.compact-pie {
    grid-template: "toolbar" auto "chart" clamp(62px, 10vh, 88px) "details" minmax(175px, 1fr) / minmax(0, 1fr);
  }
  @container (max-width: 760px) {
    .ch.desktop.compact-pie { grid-template-rows: auto clamp(62px, 10vh, 88px) minmax(min-content, 1fr); }
  }
  .compact-pie .details {
    container-name: share-details;
    border-left: 0;
    border-top: 1px solid var(--border);
  }
  .compact-pie .chart-body.pie-mode { padding-block: 5px; }
  .compact-pie .pie-wrap { flex-direction: row; justify-content: flex-start; gap: 14px; }
  .compact-pie .pie-donut { width: clamp(52px, 8.6vh, 76px); height: 100%; flex-shrink: 0; }
  .compact-pie .pie-center-label, .compact-pie .pie-center-value { display: none; }
  .compact-pie .pie-caption { font-size: 13px; gap: 9px; }
  .compact-pie .pie-caption i { display: none; }
  .compact-pie .pie-caption b { font-weight: 550; }
  .compact-pie .pie-caption strong { font-size: 18px; letter-spacing: -.3px; }
  .share-summary {
    display: flex;
    flex: none;
    align-items: center;
    margin-left: auto;
    gap: 14px;
    font: 400 12px/1.5 var(--font-ui);
    font-variant-numeric: tabular-nums;
    color: var(--t3);
  }
  .share-summary b { font-weight: 550; color: var(--t1); }
  .share-summary span { border-left: 1px solid var(--border); padding-left: 14px; }
  @container (max-width: 845px) {
    .compact-pie .pie-wrap { gap: 8px; }
    .compact-pie .pie-caption { font-size: 12px; }
    .compact-pie .pie-caption strong { font-size: 16px; }
    .share-summary { flex-direction: column; gap: 1px; align-items: flex-end; }
    .share-summary span { border: none; padding: 0; }
  }
  .desktop-axis span {
    position: absolute;
    transform: translateX(-50%);
    font-size: var(--fs-fine);
    color: var(--t2);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .desktop .detail-head { margin: 0; gap: 6px; }
  .desktop .detail-rows {
    margin-top: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
    gap: 8px;
  }
  .desktop .detail-row { gap: 7px; }
  .desktop .detail-dot { width: 7px; height: 7px; }
  .desktop .detail-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
