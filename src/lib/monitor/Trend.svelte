<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { isEnglish } from "../i18n/language.js";
  import Mark from "./Mark.svelte";
  import ChartTooltip from "../components/ChartTooltip.svelte";
  import type { AgentSnapshot, TrendBucket } from "./types";
  import { throughputStacks } from "./agentOverview";
  import { agentName, fmtTime } from "./types";

  let { buckets, agents, agent, openMinute }: { openMinute?: (minute: number) => void; buckets: TrendBucket[]; agents: AgentSnapshot[]; agent: string; } = $props();
  const stacks = $derived(agent ? null : throughputStacks(buckets, agents));
  const sources = $derived(stacks?.sources ?? []);

  let width = $state(960);
  let hover = $state<number | null>(null);
  const W = $derived(Math.max(320, width));
  let height = $state(220);
  const H = $derived(Math.max(138, height));
  const left = $derived(isEnglish() ? 110 : 94);
  const right = 20;
  const top = 10;
  const plotW = $derived(W - left - right);
  const sessionBase = $derived(H - 24);
  const sessionHeight = $derived(Math.round(Math.min(70, H * .22)));
  const sessionTop = $derived(sessionBase - sessionHeight);
  const barBase = $derived(sessionTop - 20);
  const plotH = $derived(barBase - top);

  const peakTput = $derived(Math.max(0, ...buckets.map((b) => b.throughput)));
  const peakSessions = $derived(Math.max(0, ...buckets.map((b) => b.sessions)));

  // 两条趋势共用分钟刻度，各自保留量纲。低矮窗口只保留必要的刻度。
  const divisions = $derived(plotH > 122 ? 4 : 2);
  const unit = $derived(10 ** Math.max(0, Math.floor(Math.log10(Math.max(1, peakTput / divisions)))));
  const tick = $derived(Math.max(1, Math.ceil(peakTput / divisions / unit)) * unit);
  const maxTput = $derived(tick * divisions);
  const maxSessions = $derived(Math.max(1, peakSessions));
  const step = $derived(plotW / Math.max(1, buckets.length));
  const empty = $derived(!buckets.some((b) => b.output_tokens > 0 || b.sessions > 0));
  function barHeight(throughput: number): number {
    return (throughput / maxTput) * plotH;
  }
  const grid = $derived(Array.from({ length: divisions + 1 }, (_, i) => ({
    y: barBase - plotH * i / divisions,
    output: i * tick,
  })));
  const bars = $derived(
    buckets.map((b, i) => {
      const x = left + i * step;
      return {
        ...b,
        x,
        parts: stacks?.series[i] ?? [],
        barX: x + step * 0.14,
        barWidth: Math.max(1, step * 0.72),
        barY: barBase - barHeight(b.throughput),
        barH: barHeight(b.throughput),
        cx: x + step / 2,
        cy: sessionBase - sessionHeight * b.sessions / maxSessions,
      };
    }),
  );
  const focus = $derived(hover == null ? null : bars[hover]);
  // 会话数是每分钟的离散计数。每一段覆盖对应柱子的完整宽度。
  const linePath = $derived(bars.map((b, i) =>
    (i ? "V" : "M" + left + " ") + b.cy + "H" + (b.x + step)).join(""));
  function chooseMinute(event: MouseEvent) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const slot = Math.floor((event.clientX - rect.left) * bars.length / rect.width);
    hover = Math.max(0, Math.min(slot, bars.length - 1));
  }

  function moveMinute(event: KeyboardEvent) {
    const index = hover ?? bars.length - 1;
    if (event.key === "ArrowRight") hover = Math.min(bars.length - 1, index + 1);
    else if (event.key === "ArrowLeft") hover = Math.max(0, index - 1);
    else if (event.key === "Home") hover = 0;
    else if (event.key === "End") hover = bars.length - 1;
    else if (event.key === "Escape") hover = null;
    else return;
    event.preventDefault();
  }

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

<section class="panel trend-panel" data-agent={agent}>
  <div class="panel-head">
    <h2>{#if agent}<Mark id={agent} />{/if}{agent ? msg("{0}趋势", agentName(agent)) : msg("全局趋势")} <span>{msg("近 60 分钟")}</span></h2>
    {#if !empty}
      <div class="legend">
        {#each sources as id (id)}
          <span class="source" data-agent={id}><Mark {id} size={14} />{agentName(id)}</span>
        {/each}
        <span>{msg("峰值")} <b>{peakTput.toFixed(1)} tok/s</b></span>
        <span>{msg("最多")} <b>{msg("{0} 个会话", peakSessions)}</b></span>
      </div>
    {/if}
  </div>
  {#if empty}
    <div class="empty">{msg("近 60 分钟暂无会话活动")}</div>
  {:else}
    <div class="plot" bind:clientWidth={width} bind:clientHeight={height}>
      <svg viewBox={'0 0 ' + W + ' ' + H} role="img" aria-label={msg("每分钟平均吞吐量与活跃会话")}>
        <text class="key" x="0" y={top + plotH / 2 - 4}>{msg("吞吐量")}</text>
        <text x="0" y={top + plotH / 2 + 11}>tok/s</text>
        {#each grid as g}
          <line x1={left} y1={g.y} x2={W - right} y2={g.y} class="grid" />
          <text x={left - 8} y={g.y + 3} text-anchor="end">{g.output}</text>
        {/each}
        <text class="key" x="0" y={sessionTop + sessionHeight / 2 + 4}>{msg("活跃会话")}</text>
        {#each [sessionTop, sessionBase] as y}
          <line x1={left} y1={y} x2={W - right} y2={y} class="grid" />
          <text x={left - 8} y={y + 3} text-anchor="end">{y === sessionTop ? maxSessions : 0}</text>
        {/each}
        {#if focus}
          <rect class="column" x={focus.x} y={top} width={step} height={sessionBase - top} />
        {/if}
        {#each bars as b}
          {#each b.parts as part}
            <rect x={b.barX} y={barBase - barHeight(part.offset + part.speed)}
              width={b.barWidth} height={barHeight(part.speed)} rx={b.parts.length === 1 ? 2 : 0}
              class="bar" data-agent={part.id} class:current={focus === b} />
          {:else}
            <rect x={b.barX} y={b.barY} width={b.barWidth} height={b.barH} rx="2" class="bar" class:current={focus === b} />
          {/each}
        {/each}
        <path class="fill" d={linePath + "V" + sessionBase + "H" + left + "Z"} />
        <path class="sessions" d={linePath} />
        {#if focus}
          <line x1={focus.cx} y1={top} x2={focus.cx} y2={sessionBase} class="guide" />
          <circle cx={focus.cx} cy={focus.cy} r="3.5" />
        {/if}
        {#each ticks as t}
          <text x={t.x} y={H - 8} text-anchor="middle">{t.label}</text>
        {/each}
      </svg>
      <button class="probe" aria-label={focus ? fmtTime(focus.minute).slice(0, 5) + " · " + focus.throughput.toFixed(1) + msg(" tok/s，查看请求") : msg("左右键选择分钟，回车查看请求")}
        style:left={left + "px"} style:right={right + "px"} style:top={top - 4 + "px"} style:bottom={H - sessionBase - 4 + "px"}
        onfocus={() => hover ??= bars.length - 1} onblur={() => hover = null}
        onmousemove={chooseMinute} onmouseleave={() => hover = null}
        onkeydown={moveMinute} onclick={(event) => {
          if (event.detail) chooseMinute(event);
          if (focus) openMinute?.(focus.minute);
        }}></button>
      <ChartTooltip width={204}>
        {#if focus}
          <div class="tip">
            {fmtTime(focus.minute).slice(0, 5)}
            <div>{msg("平均吞吐量")} <b>{focus.throughput.toFixed(1)} tok/s</b></div>
            {#if sources.length > 1}
              {#each focus.parts as part}
                <div>
                  <span class="source" data-agent={part.id}>{agentName(part.id)}</span>
                  <b>{part.speed.toFixed(1)} tok/s</b>
                </div>
              {/each}
            {/if}
            <div>{msg("活跃会话")} <b>{focus.sessions}</b></div>
            {#if openMinute}<small>{msg("点击查看这一分钟的请求")}</small>{/if}
          </div>
        {/if}
      </ChartTooltip>
    </div>
  {/if}
</section>

<style>
  .trend-panel {
    --session-color: light-dark(#637c9b, #adbed6);
    display: flex;
    flex-direction: column;
    flex: 1 0 clamp(212px, 32vh, 340px);
  }
  .probe { position: absolute; padding: 0; border: none; background: transparent; cursor: pointer }
  .tip small { display: block; margin-top: 6px; font-size: 11px; color: var(--muted) }
  .plot { position: relative; flex: 1; min-height: 138px; margin: 0 var(--pad) 8px }
  .trend-panel .empty { flex: 1; display: grid; place-items: center; padding: 12px }
  .trend-panel .panel-head { gap: 5px 16px }
  .panel-head h2 { display: flex; align-items: center; gap: 6px }
  .panel-head h2 span { color: var(--muted); font-size: 12px; margin-left: 6px; font-weight: 400 }
  @media (max-height: 700px) {
    .trend-panel { flex-basis: 184px }
    .trend-panel .panel-head { padding-block: 6px }
    .plot { margin-bottom: 5px }
  }
  .legend, .tip div { display: flex; align-items: center; gap: 7px }
  .legend { color: var(--secondary); font-size: 12px; flex-wrap: wrap; gap: 4px 16px }
  .source { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap }
  .legend .source { border-bottom: 2px solid var(--agent-color, var(--accent)); padding-block: 3px }
  .tip .source::before { content: ""; width: 9px; height: 9px; border-radius: 2px; background: var(--agent-color, var(--accent)) }
  b { color: var(--ink); font-weight: 550 }
  svg { position: absolute; inset: 0; width: 100%; height: 100% }
  .grid, .guide { stroke: var(--line); stroke-dasharray: 3 4 }
  .guide { stroke: var(--muted); pointer-events: none }
  text { fill: var(--muted); font-size: 11px }
  .bar { fill: var(--agent-color, var(--accent)); opacity: .84 }
  .current { opacity: 1 }
  .key { font-size: 12px; fill: var(--secondary); font-weight: 500 }
  .column { fill: var(--wash) }
  .fill { fill: var(--session-color); opacity: .11 }
  .sessions { fill: none; stroke: var(--session-color); stroke-width: 1.6; stroke-linejoin: round }
  circle { fill: var(--paper); stroke: var(--session-color); stroke-width: 2 }
  .tip div { justify-content: space-between; margin-top: 4px }
</style>
