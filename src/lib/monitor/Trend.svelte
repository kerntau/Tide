<script lang="ts">
  import ChartTooltip from "../components/ChartTooltip.svelte";
  import type { TrendBucket } from "./types";
  import { agentName, fmtTime } from "./types";

  let { buckets, agent }: { buckets: TrendBucket[]; agent: string; } = $props();

  let width = $state(960);
  let hover = $state<number | null>(null);
  const W = $derived(Math.max(480, width));
  let height = $state(190);
  const H = $derived(Math.max(92, height));
  const left = 42;
  const right = 38;
  const top = 14;
  const bottom = 28;
  const plotW = $derived(W - left - right);
  const plotH = $derived(H - top - bottom);

  const peakTput = $derived(Math.max(0, ...buckets.map((b) => b.throughput)));
  const peakSessions = $derived(Math.max(0, ...buckets.map((b) => b.sessions)));

  const maxTput = $derived(Math.max(3, Math.ceil(peakTput / 3) * 3));
  const maxSessions = $derived(Math.max(3, Math.ceil(peakSessions / 3) * 3));
  const step = $derived(buckets.length ? plotW / buckets.length : plotW);
  const empty = $derived(!buckets.some((b) => b.output_tokens > 0 || b.sessions > 0));
  function barHeight(throughput: number): number {
    return (throughput / maxTput) * plotH;
  }
  function lineY(sessions: number): number {
    return top + plotH - (sessions / maxSessions) * plotH;
  }

  const grid = $derived(
    [0, 1, 2, 3].map((i) => ({
      y: top + (plotH * i) / 3,
      output: maxTput * (3 - i) / 3,
      sessions: maxSessions * (3 - i) / 3,
    })),
  );
  const bars = $derived(
    buckets.map((b, i) => {
      const x = left + i * step;
      return {
        ...b,
        x,
        barX: x + step * 0.14,
        barWidth: Math.max(1, step * 0.72),
        barY: top + plotH - barHeight(b.throughput),
        barH: barHeight(b.throughput),
        cx: x + step / 2,
        cy: lineY(b.sessions),
      };
    }),
  );
  const focus = $derived(hover == null ? null : bars[hover]);
  const linePath = $derived(
    bars
      .map((b, i) => `${i === 0 ? "M" : "L"}${b.cx.toFixed(1)},${b.cy.toFixed(1)}`)
      .join(" "),
  );
  const ticks = $derived(
    [0, 1, 2, 3].map((i) => {
      const idx = Math.min(buckets.length - 1, Math.round((i * (buckets.length - 1)) / 3));
      const bucket = buckets[idx];
      return {
        x: left + idx * step + step / 2,
        label: bucket ? fmtTime(bucket.minute).slice(0, 5) : "",
      };
    }),
  );
</script>

<section class="panel trend-panel">
  <div class="panel-head">
    <h2>{agent ? agentName(agent) : "全局"}趋势 · 近 60 分钟</h2>
    {#if !empty}
      <div class="legend">
        <span class="output">平均吞吐量 <b>峰值 {peakTput.toFixed(1)} tok/s</b></span>
        <span class="sessions">活跃会话 <b>峰值 {peakSessions}</b></span>
      </div>
    {/if}
  </div>
  {#if empty}
    <div class="empty">近 60 分钟暂无会话活动</div>
  {:else}
    <div class="plot" bind:clientWidth={width} bind:clientHeight={height}>
      <svg viewBox={'0 0 ' + W + ' ' + H} role="img" aria-label="每分钟平均吞吐量与活跃会话">
        {#each grid as g}
          <line x1={left} y1={g.y} x2={W - right} y2={g.y} class="grid" />
          <text x={left - 8} y={g.y + 3} text-anchor="end">{g.output}</text>
          <text x={W - right + 8} y={g.y + 3}>{g.sessions}</text>
        {/each}
        {#each bars as b}
          <rect x={b.barX} y={b.barY} width={b.barWidth} height={b.barH} rx="2" class="bar" class:current={focus === b} />
        {/each}
        <path d={linePath} />
        {#each bars as b, i}
          {#if b.sessions > 0}
            <circle cx={b.cx} cy={b.cy} r="2.5" />
          {/if}
          <rect role="presentation" x={b.x} y={top} width={step} height={plotH} fill="transparent" onmouseenter={() => hover = i} onmouseleave={() => hover = null} />
        {/each}
        {#if focus}
          <line x1={focus.cx} y1={top} x2={focus.cx} y2={H - bottom} class="guide" />
        {/if}
        {#each ticks as t}
          <text x={t.x} y={H - 8} text-anchor="middle">{t.label}</text>
        {/each}
      </svg>
      <ChartTooltip>
        {#if focus}
          <div class="tip">
            {fmtTime(focus.minute).slice(0, 5)}
            <div>平均吞吐量 <b>{focus.throughput.toFixed(1)} tok/s</b></div>
            <div>活跃会话 <b>{focus.sessions}</b></div>
          </div>
        {/if}
      </ChartTooltip>
    </div>
  {/if}
</section>

<style>
  .trend-panel { display: flex; flex-direction: column; flex: 1 0 clamp(148px, 25vh, 320px) }
  .plot { position: relative; flex: 1; min-height: 0; margin: 0 var(--pad) 9px }
  .trend-panel .empty { flex: 1; display: grid; place-items: center; padding: 12px }
  @media (max-height: 700px) {
    .trend-panel .panel-head { padding-block: 6px }
    .plot { margin-bottom: 5px }
  }
  .legend, .legend span, .tip div { display: flex; align-items: center; gap: 7px }
  .legend { color: var(--secondary); font-size: 12px; gap: 20px }
  .legend span::before { content: ""; border-radius: 2px; width: 10px; height: 10px }
  .output::before { background: var(--accent) }
  .legend .sessions::before { height: 3px; width: 13px; background: var(--green) }
  b { color: var(--ink); font-weight: 550 }
  svg { position: absolute; inset: 0; width: 100%; height: 100% }
  .grid, .guide { stroke: var(--line); stroke-dasharray: 3 4 }
  .guide { stroke: var(--muted); pointer-events: none }
  text { fill: var(--muted); font-size: 11px }
  .bar { fill: var(--accent); opacity: .75 }
  .current { opacity: 1 }
  path { fill: none; stroke: var(--green); stroke-width: 2; stroke-linejoin: round; stroke-linecap: round }
  circle { fill: var(--paper); stroke: var(--green); stroke-width: 1.5 }
  .tip div { justify-content: space-between; margin-top: 4px }
</style>
