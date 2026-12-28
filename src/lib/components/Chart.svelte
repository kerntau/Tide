<script lang="ts">
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import { modelName as readableModel } from "../monitor/requestLog.js";
  import ChartTooltip from "./ChartTooltip.svelte";
  import { tr } from "../i18n/index.js";
  import { tick, untrack, type Snippet } from "svelte";
  import { Tween } from "svelte/motion";
  import { cubicOut } from "svelte/easing";
  import { fade } from "svelte/transition";
  import { modelColor, formatCost, formatModelCost, formatTokens, formatAxisTokens, currencySymbol, convertCost, deviceColor, deviceDisplayNames } from "../utils/format.js";
  import { settings } from "../stores/settings.js";
  import { activeOffset, activePeriod, chartMetric, chartMode, chartSegmentMode, chartShowTotal } from "../stores/usage.js";
  import type { ChartBucket, ChartHoverDetail } from "../types/index.js";
  import { filterVisibleChartBuckets, getXAxisLabels } from "./chartBuckets.js";
  import { lineChartPeak, lineSeriesValues } from "./chartLines.js";
  import { shareLabel } from "./breakdownMetric.js";
  import { pieHitSectorPaths } from "./pieHitAreas.js";
  import { disclosureMotion } from "../utils/disclosureMotion.js";
  import { scrollFade } from "../utils/scrollFade.js";
  import { createStickyHover } from "../utils/stickyHover.js";

  const DETAIL_CONFIG = {
    HOVER_DELAY_MS: 50,
    /** Grace period after the pointer leaves the chart before the panel rolls
     * up; long enough to re-enter after an overshoot, short enough that the
     * dismissal does not read as lag. */
    LEAVE_DELAY_MS: 150,
    /** Height animation of the detail panel (see disclosureMotion). The
     * window follows the content for the same duration, so keep these in
     * step with what the resize loop can track smoothly. */
    OPEN_MS: 200,
    CLOSE_MS: 200,
  } as const;

  interface Props {
    buckets: ChartBucket[];
    desktop?: boolean;
    inspectBucket?: (key: string, label: string) => void;
    highlightedKey?: string;
    legend?: Snippet;
    dataKey: string;
    deviceBuckets?: ChartBucket[] | null;
    agentBuckets?: ChartBucket[];
    projectAvailable?: boolean;
    /** Null hides the "by project" option. */
    projectBuckets?: ChartBucket[] | null;
  }
  let { buckets, dataKey, deviceBuckets, agentBuckets, projectBuckets, projectAvailable, desktop = false, inspectBucket, legend, highlightedKey = $bindable("") }: Props = $props();

  // Project segments share the device palette; "No project" stays gray.
  // (A fixed color: SVG fill attributes do not resolve CSS variables.)
  function projectColor(key: string): string {
    return key === "project:none" ? "#9a9a9a" : deviceColor(key);
  }

  // 由采集器注册的来源标识与速览、运行总览和热力图复用同一组颜色。
  function sourceColor(id: string) {
    return "var(--tide-agent-" + id + ", var(--tide))";
  }
  let canGroupProjects = $derived(projectAvailable ?? !!projectBuckets);

  // 单一来源或缺少项目信息时只临时显示模型，切回汇总后沿用用户所选分组。
  let segmentMode = $derived(
    ($chartSegmentMode === "device" && !deviceBuckets) ||
    ($chartSegmentMode === "agent" && !agentBuckets?.length) ||
    ($chartSegmentMode === "project" && !canGroupProjects) ? "model" : $chartSegmentMode
  );

  // Color function based on segment mode.
  let segmentColorFn = $derived(
    segmentMode === "device" && deviceBuckets
      ? deviceColor
      : segmentMode === "agent" && agentBuckets
        ? sourceColor
        : segmentMode === "project" && projectBuckets
        ? projectColor
        : modelColor
  );

  let hiddenModels = $state<string[]>([]);
  $effect(() => {
    const unsub = settings.subscribe((s) => (hiddenModels = s.hiddenModels));
    return unsub;
  });

  let segmentNoun = $derived(
    segmentMode === "device" && deviceBuckets
      ? $tr.chart.nounDevice
      : segmentMode === "agent" && agentBuckets
        ? "Agent"
        : segmentMode === "project" && projectBuckets
        ? $tr.chart.nounProject
        : $tr.chart.nounModel
  );

  // 项目聚合只返回有用量的时间桶，沿用模型横轴，保留没有活动的时段。
  let activeBuckets = $derived.by(() => {
    if (segmentMode === "device" && deviceBuckets) return deviceBuckets;
    if (segmentMode === "agent" && agentBuckets?.length) return agentBuckets;
    if (segmentMode !== "project" || !projectBuckets) return buckets;
    if (!desktop) return projectBuckets;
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
  let xAxisLabels = $derived(getXAxisLabels(visibleBuckets));

  let plotWidth = $state(0);
  let plotHeight = $state(0);
  let chartHeight = $derived(desktop && plotHeight ? plotHeight : 108);
  let chartWidth = $derived(desktop && plotWidth ? plotWidth : 280);
  const chartTitle = $derived.by(() => {
    if ($chartMode === "pie") return byTokens ? msg("用量占比") : msg("费用占比");
    if ($activePeriod === "year") return byTokens ? msg("每月用量") : msg("每月费用");
    if ($activePeriod === "week" || $activePeriod === "month") return byTokens ? msg("每日用量") : msg("每日费用");
    return byTokens ? msg("每小时用量") : msg("每小时费用");
  });

  // 桌面图的刻度与每个桶的中心对齐，窄窗自动减少标签。
  let axisTicks = $derived.by(() => {
    const count = visibleBuckets.length;
    const labels = Math.min(count, Math.max(2, Math.floor(plotWidth / 70)));
    const step = Math.max(1, Math.ceil(count / Math.max(1, labels)));
    const ticks: { position: number; label: string }[] = [];
    for (let index = 0; index < count; index += step) {
      const position = $chartMode === "bar"
        ? (barX(index) + barWidth / 2) / chartWidth
        : count > 1 ? index / (count - 1) : 0.5;
      ticks.push({ position, label: visibleBuckets[index].label });
    }
    return ticks;
  });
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
    onEnter(Math.min(count - 1, index));
  }

  function focusBucket(index: number) {
    const count = visibleBuckets.length;
    if (!count) return;
    keyboard = true;
    onEnter(Math.max(0, Math.min(index, count - 1)));
    const x = $chartMode === "line" && count > 1 ? hoveredIdx / (count - 1) : (hoveredIdx + 0.5) / count;
    tooltip?.aim(x);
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
    if (pointed?.sort_key && pointed.segments.length) inspectBucket?.(pointed.sort_key, pointed.label);
  }

  // The detail panel has two pieces of state: `displayedIdx` says which
  // bucket's rows are in the DOM, `detailOpen` says whether the panel is
  // unrolled. They diverge only while the panel rolls up — the rows stay
  // mounted (at a shrinking height) until the motion settles, otherwise the
  // collapse has nothing to show and the panel just vanishes.
  let displayedIdx = $state(-1);
  let detailOpen = $state(false);
  let hoverTimer: ReturnType<typeof setTimeout> | null = null;
  let leaveTimer: ReturnType<typeof setTimeout> | null = null;
  let previousDataKey = $state("");
  let chartContainerEl: HTMLDivElement | null = null;

  let displayed = $derived(displayedIdx >= 0 ? visibleBuckets[displayedIdx] ?? null : null);

  function isPointerInsideChartContainer(): boolean {
    return Boolean(chartContainerEl?.matches(":hover"));
  }

  function prefersReducedMotion(): boolean {
    return Boolean(window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
  }

  /** Tell the window sizing loop the panel is opening/closing and for how
   * long its height animates (0 = it changed at once). */
  function dispatchChartHover(active: boolean, durationMs?: number) {
    if (desktop) return;
    const animated = durationMs ?? (active ? DETAIL_CONFIG.OPEN_MS : DETAIL_CONFIG.CLOSE_MS);
    const detail: ChartHoverDetail = {
      active,
      durationMs: prefersReducedMotion() ? 0 : animated,
    };
    window.dispatchEvent(new CustomEvent<ChartHoverDetail>("chart-hover", { detail }));
  }

  async function openDetail(i: number) {
    const wasOpen = detailOpen;
    displayedIdx = i;
    // Let the rows mount before the action measures them for the unroll.
    await tick();
    detailOpen = true;
    await tick();
    // Swapping rows while open changes the height at once (no motion), so the
    // window takes one measured resize; a fresh open follows the unroll.
    dispatchChartHover(true, wasOpen ? 0 : undefined);
  }

  function closeDetail(durationMs?: number) {
    if (!detailOpen) return;
    detailOpen = false;
    dispatchChartHover(false, durationMs);
  }

  /** disclosureMotion reports the roll-up finished: now the rows can go. */
  function onDetailSettled(open: boolean) {
    if (!open && !detailOpen) displayedIdx = -1;
  }

  function onEnter(i: number) {
    hoveredIdx = i;
    if (desktop) return;
    if (leaveTimer) { clearTimeout(leaveTimer); leaveTimer = null; }
    if (hoverTimer) { clearTimeout(hoverTimer); hoverTimer = null; }
    const hasDetail = (visibleBuckets[i]?.total ?? 0) > 0;
    if (!hasDetail) {
      closeDetail();
      return;
    }

    if (DETAIL_CONFIG.HOVER_DELAY_MS > 0) {
      hoverTimer = setTimeout(() => {
        hoverTimer = null;
        if (hoveredIdx === i) void openDetail(i);
      }, DETAIL_CONFIG.HOVER_DELAY_MS);
    } else {
      void openDetail(i);
    }
  }

  function onLeave() {
    keyboard = false;
    hoveredIdx = -1;
    if (desktop) return;
    if (hoverTimer) { clearTimeout(hoverTimer); hoverTimer = null; }
    if (leaveTimer) clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => {
      leaveTimer = null;
      if (hoveredIdx >= 0) return;
      if (isPointerInsideChartContainer()) return;
      closeDetail();
    }, DETAIL_CONFIG.LEAVE_DELAY_MS);
  }

  function clearHoverAndDetailState() {
    if (hoverTimer) { clearTimeout(hoverTimer); hoverTimer = null; }
    if (leaveTimer) { clearTimeout(leaveTimer); leaveTimer = null; }
    hoveredIdx = -1;
    // The buckets changed underneath the panel, so its rows are stale: drop
    // them now rather than rolling up someone else's data.
    displayedIdx = -1;
    if (detailOpen) {
      closeDetail();
    } else {
      // Keeps the sizing loop's hover flag in sync and remeasures the view.
      dispatchChartHover(false, 0);
    }
  }

  // Reset on tab / provider / offset change.
  $effect(() => {
    if (previousDataKey === "") { previousDataKey = dataKey; return; }
    if (dataKey === previousDataKey) return;
    previousDataKey = dataKey;
    clearHoverAndDetailState();
  });

  $effect(() => {
    const bucketCount = visibleBuckets.length;
    const shouldClear = hoveredIdx >= bucketCount || displayedIdx >= bucketCount;
    if (shouldClear) clearHoverAndDetailState();
  });


  $effect(() => {
    return () => {
      if (hoverTimer) clearTimeout(hoverTimer);
      if (leaveTimer) clearTimeout(leaveTimer);
      sliceHover.dispose();
      // Unmounting mid-hover must not leave the window's shrink gate closed.
      if (detailOpen) dispatchChartHover(false, 0);
    };
  });

  // In device-segment mode, map raw device keys → friendly display names
  // (collision-aware). Null in model mode so model names render unchanged.
  let deviceNameMap = $derived.by(() => {
    if (segmentMode !== "device") return null;
    const keys = new Set<string>();
    for (const b of visibleBuckets) {
      for (const s of b.segments) keys.add(s.model_key);
    }
    return deviceDisplayNames(keys);
  });
  function segDisplayName(modelKey: string, modelName: string): string {
    if (modelKey === "project:none") return $tr.breakdown.noProject;
    if (modelKey === "project:other") return $tr.chart.otherProjects;
    if (deviceNameMap) return deviceNameMap.get(modelKey) ?? modelName;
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
  let noCost = $derived(desktop && !byTokens && !bucketTotals.some((value) => value > 0));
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

  // After a toggle the total line only fades; the draw-in belongs to the
  // chart's entrance, which re-keying (tab, mode, metric) brings back.
  let totalToggled = $state(false);
  $effect(() => {
    void dataKey; void $chartMode; void $chartMetric; void segmentMode;
    totalToggled = false;
    if (desktop) {
      highlightedKey = "";
      untrack(() => {
        sliceHover.clear();
        clearHoverAndDetailState();
      });
    }
  });

  async function toggleTotal() {
    totalToggled = true;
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
    const divisions = desktop && chartHeight > 150 ? 4 : 2;
    return Array.from({ length: divisions + 1 }, (_, index) => ({
      val: nice * (divisions - index) / divisions,
      y: chartHeight * index / divisions,
    }));
  });

  function niceMax(v: number): number {
    if (desktop) {
      const peak = byTokens ? Math.max(4, v) : v;
      const magnitude = 10 ** Math.floor(Math.log10(peak));
      const rounded = [1, 1.2, 1.6, 2, 2.4, 3, 4, 5, 6, 8, 10].find((step) => step * magnitude >= peak);
      return (rounded ?? 10) * magnitude;
    }
    if (byTokens) {
      // 1 / 2 / 5 × 10^k, so the half-way tick stays a round number too.
      const p = 10 ** Math.floor(Math.log10(Math.max(v, 1)));
      return [1, 2, 5, 10].map((m) => m * p).find((s) => v <= s) ?? 10 * p;
    }
    const steps = [0.5, 1, 2, 5, 10, 15, 20, 30, 50, 75, 100, 150, 200, 300, 500, 750, 1000];
    for (const s of steps) {
      if (v <= s) return s;
    }
    return Math.ceil(v / 500) * 500;
  }

  function yLabel(v: number): string {
    if (byTokens) return formatAxisTokens(v);
    const sym = currencySymbol();
    const c = convertCost(v);
    if (c === 0) return `${sym}0`;
    if (desktop && c < 0.1) return sym + c.toFixed(3);
    if (desktop && c < 10) return sym + Number(c.toFixed(2));
    if (c < 1) return `${sym}${c.toFixed(2)}`;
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
    for (const b of desktop ? filteredBuckets : visibleBuckets) {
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
  let compactPie = $derived(desktop && !!legend && $chartMode === "pie" &&
    (panelWidth <= 760 || (pieTotal > 0 && val(pieSlices[0]) >= pieTotal * .9)));
  let localSlice = $state(-1);
  let sharedLegend = $derived(desktop && !!legend);
  let hoveredSlice = $derived(sharedLegend ? (highlightedKey ? pieSlices.findIndex((slice) => slice.key === highlightedKey) : -1) : localSlice);
  /** Grace before the centre falls back to the total after the pointer leaves
   * a slice or row. Slices and rows are hit-tested without gaps (see the hit
   * sectors and the row borders), so this only covers the stretch between the
   * donut and the list and a pointer skimming past the ring's outer edge. */
  const PIE_LEAVE_DELAY_MS = 150;
  const sliceHover = createStickyHover({
    leaveDelayMs: untrack(() => desktop) ? 0 : PIE_LEAVE_DELAY_MS,
    onChange: (i) => {
      if (sharedLegend) highlightedKey = i < 0 ? "" : pieSlices[i]?.key ?? "";
      else localSlice = i;
    },
  });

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
  let barGap = $derived(
    visibleBuckets.length > 1
      ? Math.max(Math.min(2, chartWidth / visibleBuckets.length * 0.15), 1)
      : 1
  );
  let barWidth = $derived(
    desktop ? Math.min(80, slotWidth * 0.76) : visibleBuckets.length > 0
      ? (chartWidth - barGap * Math.max(visibleBuckets.length - 1, 0)) / visibleBuckets.length
      : chartWidth
  );

  function barX(i: number): number {
    if (desktop) return (i + 0.5) * slotWidth - barWidth / 2;
    return i * (barWidth + barGap);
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
    const stepX = n > 1 ? chartWidth / (n - 1) : chartWidth / 2;
    return values.map((v, i) => ({
      x: n > 1 ? i * stepX : chartWidth / 2,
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
  class="ch"
  class:desktop
  class:compact-pie={compactPie}
  bind:clientWidth={panelWidth}
  bind:this={chartContainerEl}
  onmouseleave={onLeave}
  role="region"
  aria-label={$tr.chart.aria}
>
  <div class="ch-top">
    <div class="ch-left">
      <span class="ch-t">
        {#if desktop}
          {chartTitle}
        {:else}
          {$tr.chart.title(byTokens, segmentNoun)}
        {/if}
      </span>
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
      <div class="mode-toggle seg-toggle">
        <button type="button" class:on={!byTokens} aria-pressed={!byTokens} title={$tr.chart.showCost} onclick={() => chartMetric.set("cost")}>{desktop ? msg("费用") : currencySymbol()}</button>
        <button type="button" class:on={byTokens} aria-pressed={byTokens} title={$tr.chart.showTokens} onclick={() => chartMetric.set("tokens")}>{desktop ? msg("Token") : "T"}</button>
      </div>
      {#if deviceBuckets || canGroupProjects || agentBuckets?.length}
        <div class="mode-toggle seg-toggle">
          <button type="button" class:on={segmentMode === "model"} aria-pressed={segmentMode === "model"} title={$tr.chart.byModel} onclick={() => chartSegmentMode.set("model")}>{desktop ? $tr.breakdown.models : "M"}</button>
          {#if deviceBuckets}
            <button type="button" class:on={segmentMode === "device"} title={$tr.chart.byDevice} onclick={() => chartSegmentMode.set("device")}>D</button>
          {/if}
          {#if agentBuckets?.length}
            <button type="button" class:on={segmentMode === "agent"} aria-pressed={segmentMode === "agent"}
              title={msg("按应用来源分组")} onclick={() => chartSegmentMode.set("agent")}>{msg("来源")}</button>
          {/if}
          {#if canGroupProjects}
            <button type="button" class:on={segmentMode === "project"} aria-pressed={segmentMode === "project"} title={$tr.chart.byProject} onclick={() => chartSegmentMode.set("project")}>{desktop ? $tr.breakdown.projects : "P"}</button>
          {/if}
        </div>
      {/if}
      <div class="mode-toggle">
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
    {@const limit = desktop && segs.length > capacity ? capacity - 1 : segs.length}
    {@const extra = segs.length > limit ? segs.slice(limit) : []}
    <div class="detail-head">
      <span class="detail-label">{displayed.label}</span>
      <span class="detail-total">{fmtVal(displayed.total)}{desktop && byTokens ? msg(" Token") : ""}</span>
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

  {#if !desktop}
    <div
      class="detail"
      class:open={detailOpen}
      aria-hidden={!detailOpen}
      use:disclosureMotion={{
        open: detailOpen,
        openMs: DETAIL_CONFIG.OPEN_MS,
        closeMs: DETAIL_CONFIG.CLOSE_MS,
        onSettled: onDetailSettled,
      }}
    >
      {#if displayed}
        <div class="detail-inner">{@render detailRows(displayed)}</div>
      {/if}
    </div>
  {/if}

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
      onmouseleave={() => { if (desktop) onLeave(); }}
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
            class="pie-wrap" class:shared={sharedLegend}
            role="group"
            aria-label={$tr.chart.shareAria(byTokens, segmentNoun)}
            onmouseleave={() => sliceHover.clear()}
          >
            {#if arcs.length === 0}
              <div class="pie-empty-state">{$tr.chart.noData}</div>
            {:else}
              {@const focus = hoveredSlice >= 0 ? arcs[hoveredSlice] : null}
              <svg viewBox="0 0 {PIE_VB} {PIE_VB}" preserveAspectRatio="xMidYMid meet" class="pie-donut">
                <g class="pie-rings">
                  {#each arcs as arc, i}
                    <path
                      d={arc.path}
                      fill={segmentColorFn(arc.key)}
                      class="pie-slice"
                      class:dim={hoveredSlice !== -1 && hoveredSlice !== i}
                      class:active={hoveredSlice === i}
                      style="--delay: {i * 0.05}s"
                      role="img"
                      aria-label={sliceAriaLabel(arc)}
                    />
                  {/each}
                </g>
                <text x={PIE_CX} y={PIE_CY - 5} text-anchor="middle" dominant-baseline="central" class="pie-center-label">
                  {focus ? desktop ? fmtVal(focus.value) : focus.name : $tr.chart.total}
                </text>
                <text x={PIE_CX} y={PIE_CY + 7} text-anchor="middle" dominant-baseline="central" class="pie-center-value">
                  {focus ? `${(focus.pct * 100).toFixed(1)}%` : fmtVal(total)}
                </text>
                <!-- Gapless hit sectors over the whole disc: inside it the
                     pointer is always on exactly one slice, so sliding between
                     two categories never crosses a spot nobody owns (the ring
                     gaps, the hole) and the centre never flashes the total on
                     the way. -->
                <g class="pie-hit" aria-hidden="true">
                  {#each arcs as arc, i}
                    <path
                      d={arc.hit}
                      class="pie-hit-sector"
                      role="presentation"
                      onmouseenter={() => sliceHover.enter(i)}
                      onmouseleave={() => sliceHover.leave()}
                    />
                  {/each}
                </g>
              </svg>

              {#if sharedLegend}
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
              {:else}
                <ul class="pie-breakdown" role="list" use:scrollFade>
                  {#each arcs as arc, i}
                    <li
                      class="pie-row"
                      class:active={hoveredSlice === i}
                      style="--delay: {i * 0.04 + 0.08}s"
                      onmouseenter={() => sliceHover.enter(i)}
                      onmouseleave={() => sliceHover.leave()}
                    >
                      <span class="pie-row-dot" style="background:{segmentColorFn(arc.key)}"></span>
                      <span class="pie-row-name" title={arc.name}>{arc.name}</span>
                      <span class="pie-row-pct">{(arc.pct * 100).toFixed(0)}%</span>
                      <span class="pie-row-cost">{fmtVal(arc.value)}</span>
                    </li>
                  {/each}
                </ul>
              {/if}
            {/if}
          </div>

        {:else if $chartMode === "bar"}
          <!-- BAR CHART -->
          <svg viewBox="0 0 {chartWidth} {chartHeight}" preserveAspectRatio="none" class="chart-svg">
            <!-- Grid lines -->
            {#each yTicks() as tick}
              <line x1="0" y1={tick.y} x2={chartWidth} y2={tick.y} style="stroke: var(--border)" stroke-width={desktop ? 1 : 0.5}/>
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
                onmouseenter={() => onEnter(i)}
                style="cursor: var(--cursor-action); --delay: {(i / Math.max(visibleBuckets.length - 1, 1)) * 0.35 + 0.04}s;"
              >
                <!-- Invisible hit area -->
                <rect x={desktop ? i * slotWidth : x - 1} y="0" width={desktop ? slotWidth : barWidth + 2} height={chartHeight}
                  fill={desktop && isActive ? "var(--tide)" : "transparent"} fill-opacity="0.07" />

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
                    rx={desktop ? 2.5 : 1.5}
                    fill={segmentColorFn(seg.model_key)}
                    opacity={highlightedKey ? (seg.model_key === highlightedKey ? 1 : 0.19) : isActive ? 1 : hoveredIdx < 0 && desktop ? 0.86 : 0.68}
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
              <line x1="0" y1={tick.y} x2={chartWidth} y2={tick.y} style="stroke: var(--border)" stroke-width={desktop ? 1 : 0.5}/>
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
                  stroke-width={desktop ? 2 : 1.5}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  class="line-path"
                />
                <!-- Dots -->
                {#each ld.points as pt, i}
                  <circle
                    cx={pt.x} cy={pt.y} r={hoveredIdx === i ? 3.5 : desktop ? 2 : 1.5}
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
                  stroke-width={desktop ? 1.8 : 1.25}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  class="line-path"
                  class:no-draw={totalToggled}
                />
                {#each totalPoints as pt, i}
                  <circle
                    cx={pt.x} cy={pt.y} r={hoveredIdx === i ? 3.5 : desktop ? 2 : 1.5}
                    class="dot"
                    style="fill: var(--t2)"
                  />
                {/each}
              </g>
            {/if}

            <!-- Hover hit areas (invisible columns) -->
            {#each visibleBuckets as bucket, i}
              {@const stepX = visibleBuckets.length > 1 ? chartWidth / (visibleBuckets.length - 1) : chartWidth}
              {@const x = visibleBuckets.length > 1 ? i * stepX : chartWidth / 2}
              <g
                role="img"
                aria-label={bucketAriaLabel(bucket)}
                onmouseenter={() => onEnter(i)}
                style="cursor: var(--cursor-action)"
              >
                <rect
                  x={Math.max(0, x - stepX / 2)}
                  y="0"
                  width={Math.min(chartWidth, x + stepX / 2) - Math.max(0, x - stepX / 2)}
                  height={chartHeight}
                  fill="transparent"
                />
              </g>
            {/each}

            <!-- Hover vertical line -->
            {#if hoveredIdx >= 0}
              {@const stepX = visibleBuckets.length > 1 ? chartWidth / (visibleBuckets.length - 1) : chartWidth / 2}
              {@const hx = visibleBuckets.length > 1 ? hoveredIdx * stepX : chartWidth / 2}
              <line x1={hx} y1="0" x2={hx} y2={chartHeight} style="stroke: var(--t3); pointer-events: none" stroke-width="1" stroke-dasharray="3,3"/>
            {/if}
          </svg>
        {/if}
      </div>
      {/key}
      {#if desktop && $chartMode !== "pie" && !noCost}
        {#if inspectBucket && visibleBuckets.length}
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
            {#if inspectBucket && pointed.sort_key && pointed.segments.length}
              <div class="inspect-hint">{keyboard ? msg("按回车查看该时段请求") : msg("点击查看该时段请求")}</div>
            {/if}
          {/if}
        </ChartTooltip>
      {/if}
    </div>
  </div>

  {#if desktop && $chartMode !== "pie" && !noCost}
    <div class="desktop-axis">
      {#each axisTicks as tick}
        <span style:left={tick.position * 100 + "%"}>{tick.label}</span>
      {/each}
    </div>
  {:else if !desktop && xAxisLabels.length > 0 && $chartMode !== "pie"}
    <div class="xa">
      {#each xAxisLabels as label}
        <span>{label}</span>
      {/each}
    </div>
  {/if}

  {#if legend}
    {#key dataKey + segmentMode}
      <div class="details">
        {@render legend()}
      </div>
    {/key}
  {/if}
</div>

<style>
  .ch {
    padding: 14px 12px;
    display: flex;
    flex-direction: column;
    position: relative;
  }
  .ch-top { order: 1; }
  .chart-body { order: 2; }
  .xa { order: 3; }
  .detail { order: 4; }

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

  /* Mode toggle */
  .mode-toggle {
    display: flex;
    flex-shrink: 0;
    background: var(--surface-2);
    border-radius: 4px;
    padding: 1.5px;
    gap: 1px;
  }
  .mode-toggle button {
    display: flex; align-items: center; justify-content: center;
    width: 20px; height: 16px;
    border: none; background: none;
    color: var(--t3); cursor: var(--cursor-action);
    border-radius: 4px;
    transition: color var(--t-fast) ease, background var(--t-fast) ease;
  }
  .mode-toggle button.on {
    color: var(--t1);
    background: var(--surface-hover);
  }
  .mode-toggle button:hover:not(.on) { color: var(--t2); }
  .seg-toggle {
    margin-right: 2px;
  }
  .seg-toggle button {
    font: 600 var(--fs-fine)/1 var(--font-ui);
    width: 16px;
  }

  /* Height is driven by disclosureMotion (0 → measured px → auto), so the
     unroll and roll-up are real layout motion the window can follow. The
     margins sit outside the animated box so the chart's footprint is stable. */
  .detail {
    height: 0;
    overflow: hidden;
  }
  .detail { margin-top: 10px; }

  /* Chart body: y-axis + chart area side by side */
  .chart-body { display: flex; align-items: stretch; gap: 4px; }

  .y-axis {
    position: relative;
    width: 28px;
    height: 108px;
    flex-shrink: 0;
  }
  .y-label {
    position: absolute;
    right: 0;
    font: 500 var(--fs-fine)/1 var(--font-ui);
    color: var(--t2);
    font-variant-numeric: tabular-nums;
    white-space: nowrap; /* a label wider than the column must not wrap off its tick */
    transform: translateY(-50%);
  }

  .chart-area {
    flex: 1;
    height: 108px;
    min-height: 108px;
    position: relative;
  }
  .chart-fade {
    animation: chartFadeIn .2s ease both;
    /* The bar and line SVGs fill this box; without a definite height they
       fall back to their viewBox aspect and overflow the axis when wider. */
    height: 100%;
    min-height: 108px;
  }
  @keyframes chartFadeIn {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  .chart-svg {
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  /* Bar groups — grow whole column from chart floor */
  .bar-group {
    transform-box: fill-box;
    transform-origin: center bottom;
    animation: svgBarGrow var(--t-slow) var(--ease-out) backwards;
    animation-delay: var(--delay, 0s);
  }
  @keyframes svgBarGrow {
    from { transform: scaleY(0); }
    to   { transform: scaleY(1); }
  }
  /* 图表可能有数百个分段，仅在交互时过渡，不为每一段长期保留合成层。 */
  .bar-seg { transition: opacity var(--t-fast) ease; }

  /* Pie / donut chart */
  .chart-body.pie-mode { align-items: center; }
  .chart-body.pie-mode .chart-area { height: auto; min-height: 108px; }
  .pie-wrap {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 108px;
    padding-left: 2px;
  }
  .pie-donut {
    flex: 0 0 96px;
    width: 96px;
    height: 96px;
    overflow: visible;
  }
  .pie-rings {
    transform-box: fill-box;
    transform-origin: center;
    animation: pieRingsIn var(--t-slow) var(--ease-out) backwards;
  }
  @keyframes pieRingsIn {
    from { opacity: 0; transform: rotate(-12deg) scale(0.94); }
    to   { opacity: 1; transform: rotate(0) scale(1); }
  }
  .pie-slice {
    pointer-events: none;
    opacity: 0.92;
    transition: opacity var(--t-fast) ease, filter var(--t-fast) ease;
  }
  .pie-slice.dim { opacity: 0.28; }
  .pie-slice.active {
    opacity: 1;
    filter: brightness(1.08);
  }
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
  .pie-breakdown {
    flex: 1 1 auto;
    min-width: 0;
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    /* Rows touch: the 4px they used to be apart is a transparent border on
       each row now, so the pointer is never between two categories. */
    gap: 0;
    max-height: 108px;
    overflow-y: auto;
    /* No scrollbar: the list is rebuilt on every tab switch and WebKit showed
       the bar for a moment each time, right beside the costs. Like the rest of
       the popover it still scrolls; a fade marks the hidden rows instead. */
    scrollbar-width: none;
  }
  .pie-breakdown::-webkit-scrollbar { display: none; }
  .pie-breakdown:global([data-more-below]) {
    -webkit-mask-image: linear-gradient(to bottom, #000 calc(100% - 16px), transparent 100%);
    mask-image: linear-gradient(to bottom, #000 calc(100% - 16px), transparent 100%);
  }
  .pie-row {
    display: grid;
    grid-template-columns: 6px minmax(0, 1fr) auto auto;
    align-items: center;
    column-gap: 8px;
    padding: 3px 6px;
    border: solid transparent;
    border-width: 2px 0;
    background-clip: padding-box;
    /* Outer radius that leaves the highlight's padding-box corners at 5px. */
    border-radius: 5px / 7px;
    cursor: default;
    opacity: 0;
    animation: pieRowIn var(--t-slow) var(--ease-out) forwards;
    animation-delay: var(--delay, 0s);
    transition: background var(--t-fast) ease;
  }
  .pie-row:hover, .pie-row.active {
    background: var(--surface-2);
  }
  @keyframes pieRowIn {
    from { opacity: 0; transform: translateY(2px); }
    to   { opacity: 1; transform: translateY(0); }
  }
  .pie-row-dot { width: 6px; height: 6px; border-radius: 2px; }
  .pie-row-name {
    font: 500 var(--fs-body)/1.2 var(--font-ui);
    color: var(--t1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pie-row-pct {
    font: 600 var(--fs-label)/1 var(--font-ui);
    color: var(--t2);
    font-variant-numeric: tabular-nums;
    text-align: right;
    min-width: 28px;
  }
  .pie-row-cost {
    font: 500 var(--fs-label)/1 var(--font-ui);
    color: var(--t3);
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }
  .pie-empty-state {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 108px;
    font: 500 var(--fs-label)/1 var(--font-ui);
    color: var(--t3);
  }

  /* Line chart */
  .desktop .line-path, .line-path.no-draw {
    animation: none;
    stroke-dasharray: none;
    stroke-dashoffset: 0;
  }
  .line-path {
    stroke-dasharray: 1;
    stroke-dashoffset: 1;
    animation: drawLine .6s ease both;
  }
  @media (prefers-reduced-motion: reduce) {
    .line-path {
      animation: none;
      stroke-dasharray: none;
      stroke-dashoffset: 0;
    }
  }
  .area-path {
    animation: fadeIn .8s ease both;
  }
  .dot {
    transition: r var(--t-fast) ease;
  }
  @keyframes drawLine {
    to { stroke-dashoffset: 0; }
  }
  @keyframes fadeIn {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  .xa { display: flex; justify-content: space-between; margin-top: 8px; padding: 0 29px 0 32px; }
  .xa span { font: 400 var(--fs-fine)/1 var(--font-ui); color: var(--t4); font-variant-numeric: tabular-nums; }

  .detail-inner {
    padding: 8px 10px;
    min-height: 0;
    overflow: hidden;
    background: var(--surface-2);
    border-radius: 8px;
    /* Rows fade slightly faster than the box rolls up, so the collapse reads
       as the panel folding away rather than text being sliced off. */
    opacity: 0;
    transition: opacity var(--t-fast) ease;
  }
  .detail.open .detail-inner {
    opacity: 1;
    transition-duration: var(--t-normal);
  }
  @media (prefers-reduced-motion: reduce) {
    .detail-inner { transition: none; }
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
  .desktop .mode-toggle {
    --parts: 3;
    position: relative;
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    gap: 0;
    background: var(--surface-2);
    padding: 3px;
    border-radius: 7px;
  }
  .desktop .mode-toggle:has(> button:only-child) { --parts: 1; }
  .desktop .mode-toggle:has(> button:nth-child(2):last-child) { --parts: 2; }
  .desktop .mode-toggle::before {
    content: "";
    position: absolute;
    inset: 3px auto 3px 3px;
    width: calc((100% - 6px) / var(--parts));
    border-radius: 5px;
    box-shadow: 0 1px 3px #03172c20;
    background: var(--surface);
    transition: transform var(--t-normal) var(--ease-out);
  }
  .desktop .mode-toggle:has(button:nth-child(2).on)::before { transform: translateX(100%); }
  .desktop .mode-toggle:has(button:nth-child(3).on)::before { transform: translateX(200%); }
  .desktop .mode-toggle button {
    position: relative;
    width: 28px;
    height: 22px;
  }
  .desktop .mode-toggle button.on { color: var(--tide); background: transparent; }
  .desktop .mode-toggle button:hover:not(.on) { color: var(--t1); }
  .desktop .mode-toggle button svg { width: 14px; height: 14px; }
  .desktop .seg-toggle button {
    width: auto;
    padding: 0 9px;
    font-size: var(--fs-small);
    font-weight: 500;
  }
  .desktop .chart-body {
    grid-area: chart;
    padding: 22px 24px 0 10px;
    gap: 10px;
    min-width: 0;
    align-items: stretch;
  }
  .desktop .chart-body.pie-mode {
    padding: 12px var(--inset);
  }
  .desktop .y-axis { width: var(--axis-width); }
  .desktop .y-axis, .desktop .chart-body .chart-area { height: auto; min-height: 0; }
  .desktop .chart-area { min-width: 0; }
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
  .desktop .pie-rings { animation: none; }
  .desktop .pie-wrap.shared { flex-direction: column; justify-content: center; gap: 6px; padding: 0; }
  .desktop .shared .pie-donut {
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
  .desktop .pie-slice { transition: opacity 100ms ease; will-change: auto; }
  .desktop .pie-slice.active { filter: none; }
  .desktop .pie-donut {
    flex: 0 0 41%;
    width: 41%;
    height: 100%;
  }
  .desktop .pie-center-label { font-size: 5.4px; }
  .desktop .pie-center-value { font-size: 7.5px; }
  .desktop .pie-breakdown { max-height: 100%; }
  .desktop .pie-row { padding: 7px 4px; }
  .desktop .pie-row-name { white-space: normal; overflow-wrap: anywhere; }
  @container (max-width: 1000px) {
    .desktop .ch-right { gap: 4px; }
    .desktop .mode-toggle button { width: 27px; }
    .desktop .seg-toggle button { width: auto; padding: 0 7px; }
    .desktop .total-chip { padding: 0 4px; }
    .desktop .pie-wrap { gap: 4px; }
    .desktop .pie-row { column-gap: 4px; }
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
      grid-template: "toolbar" auto "chart" clamp(130px, 35vh - 82px, 250px) "axis" auto "details" minmax(108px, 1fr) / minmax(0, 1fr);
    }
    .details { border-left: 0; border-top: 1px solid var(--border); }
  }
  .ch.desktop.compact-pie {
    grid-template: "toolbar" auto "chart" clamp(62px, 10vh, 88px) "details" minmax(175px, 1fr) / minmax(0, 1fr);
  }
  .compact-pie .details {
    container-name: share-details;
    border-left: 0;
    border-top: 1px solid var(--border);
  }
  .compact-pie .chart-body.pie-mode { padding-block: 5px; }
  .compact-pie .pie-wrap.shared { flex-direction: row; justify-content: flex-start; gap: 14px; }
  .compact-pie .shared .pie-donut { width: clamp(52px, 8.6vh, 76px); height: 100%; flex-shrink: 0; }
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
    .compact-pie .pie-wrap.shared { gap: 8px; }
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
  .desktop .bar-group, .desktop .area-path { animation: none; }
  .desktop .bar-seg, .desktop .dot { transition: none; will-change: auto; }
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
