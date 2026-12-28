<script lang="ts">
  import RequestLink from "./RequestLink.svelte";
  import { msg } from "../i18n/desktop.js";
  import ChartTooltip from "../components/ChartTooltip.svelte";
  import { liveSeries } from "./agentOverview";
  import { fmtTime, fmtInt, fmtPercent, type UsageSample } from "./types";

  let { samples, now, minutes, stream, open }: {
    samples: UsageSample[];
    now: number;
    minutes: number;
    stream?: number;
    open: (since: number, until: number) => void;
  } = $props();
  const fillId = $props.id();
  let width = $state(650);
  let hover = $state<number | null>(null);
  const top = 17;
  let height = $state(166);
  const bottom = $derived(Math.max(82, height - 27));
  const left = 40;
  let right = $derived(Math.max(width - 38, left + 1));
  let buckets = $derived(liveSeries(samples, now, minutes, stream));
  let peak = $derived.by(() => {
    const max = Math.max(2, ...buckets.map(b => b.speed));
    const unit = 10 ** Math.floor(Math.log10(max));
    return Math.ceil(max / unit * 2) * unit / 2;
  });
  const fractions = $derived(height >= 250 ? [0, .25, .5, .75, 1] : [0, .5, 1]);
  const grid = $derived(fractions.map(fraction => ({ fraction, y: bottom - fraction * (bottom - top) })));
  let step = $derived((right - left) / (buckets.length - 1));
  let points = $derived(buckets.map((b, i) => ({
    ...b,
    x: left + step * i,
    y: bottom - (bottom - top) * b.speed / peak,
    cacheY: b.hit == null ? null : bottom - (bottom - top) * b.hit,
  })));
  // 仅给孤立的采样值画点，连续数据只在指向时强调。
  let cachePoints = $derived(points.filter((p, i) => p.cacheY != null &&
    points[i - 1]?.cacheY == null && points[i + 1]?.cacheY == null));
  let line = $derived(points.map(p => p.x + "," + p.y).join(" "));
  // 缓存没有采样值的区间留空，避免连线暗示这些时间也有命中。
  let cacheLine = $derived(points.map((point, index) => {
    if (point.cacheY == null) return "";
    const command = points[index - 1]?.cacheY == null ? "M" : "L";
    return command + point.x + "," + point.cacheY;
  }).join(" "));
  let current = $derived(hover == null ? null : points[hover]);
  let hasData = $derived(points.some(p => p.speed || p.hit != null));
  let tickFractions = $derived(width < 422 ? [0, .5, 1] : [0, .25, .5, .75, 1]);
  let ticks = $derived(tickFractions.map(n => points[Math.round(n * (points.length - 1))]));
  const scope = $derived(stream == null ? msg("全部会话") : msg("当前会话"));

  function pointAt(event: MouseEvent) {
    const { left: offset } = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return Math.max(0, Math.min(points.length - 1, Math.round((event.clientX - offset - left) / step)));
  }

  function select(event: KeyboardEvent) {
    const index = hover ?? points.length - 1;
    if (event.key === "ArrowLeft") hover = Math.max(0, index - 1);
    else if (event.key === "ArrowRight") hover = Math.min(points.length - 1, index + 1);
    else if (event.key === "Home") hover = 0;
    else if (event.key === "End") hover = points.length - 1;
    else if (event.key === "Escape") hover = null;
    else return;
    event.preventDefault();
  }

  function inspect(event: MouseEvent) {
    const point = event.detail ? points[pointAt(event)] : current;
    if (!point || (!point.output && point.hit == null)) return;
    // 趋势按左开右闭滚动，请求索引按左闭右开检索。
    open(point.end - point.step + 1, point.end + 1);
  }
</script>

<div class="trend" bind:clientWidth={width}>
  <div class="legend">
    <span>{msg("输出吞吐量")} <small>tok/s</small></span><span class="hit">{msg("缓存命中率")}</span>
    <small>{scope} · {msg("每 {0} 秒", buckets[0].step)}</small>
  </div>
  <div class="plot" bind:clientHeight={height}>
  <svg viewBox={'0 0 ' + Math.max(width, 274) + ' ' + height} role="img"
    aria-label={msg("近 {0} 分钟吞吐量与缓存命中率", minutes)}>
    {#if hasData}
      {#each grid as { fraction, y }}
        <line x1={left} x2={right} y1={y} y2={y} class="grid" />
        <text x={left - 9} y={y + 4} text-anchor="end">{peak * fraction}</text>
        <text x={right + 9} y={y + 4}>{fraction * 100}%</text>
      {/each}
      {#each ticks as tick}
        <text x={tick.x} y={height - 5} text-anchor="middle">{fmtTime(tick.end).slice(0, minutes <= 5 ? 8 : 5)}</text>
      {/each}
      <defs>
        <linearGradient id={fillId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="var(--accent)" stop-opacity=".16" />
          <stop offset="100%" stop-color="var(--accent)" stop-opacity=".018" />
        </linearGradient>
      </defs>
      <polygon points={left + ',' + bottom + ' ' + line + ' ' + right + ',' + bottom} fill={"url(#" + fillId + ")"} />
      <polyline points={line} stroke="var(--accent)" />
      <path d={cacheLine} stroke="var(--tide-cache-read)" stroke-dasharray="4 3" />
      {#each cachePoints as point}
        <circle cx={point.x} cy={point.cacheY} r="2.6" fill="var(--tide-cache-read)" />
      {/each}
      {#if current}
        <line x1={current.x} x2={current.x} y1={top} y2={bottom} stroke="var(--muted)" stroke-dasharray="4 3" />
        <circle cx={current.x} cy={current.y} r="4" stroke="var(--paper)" stroke-width="1.5" fill="var(--accent)" />
        {#if current.cacheY != null}
          <circle cx={current.x} cy={current.cacheY} r="4" stroke="var(--paper)" stroke-width="1.5" fill="var(--tide-cache-read)" />
        {/if}
      {/if}
    {:else}
      <text x={(left + right) / 2} y={height / 2} text-anchor="middle">{msg("这段时间暂无用量")}</text>
    {/if}
  </svg>
  {#if hasData}
    <button class="inspect" class:available={current && (current.output || current.hit != null)}
      aria-label={current ? scope + " " + fmtTime(current.end) + msg(" 输出 ") + current.output + msg(" Token，查看请求") : msg("选择时段并查看请求")}
      aria-keyshortcuts="ArrowLeft ArrowRight Home End Enter"
      onpointermove={event => hover = pointAt(event)} onpointerleave={() => hover = null}
      onfocus={() => hover ??= points.findLastIndex(point => point.output || point.hit != null)}
      onblur={() => hover = null} onkeydown={select} onclick={inspect}></button>
  {/if}
  <ChartTooltip>
    {#if current && hasData}
      <div class="tip">
        {fmtTime(current.end - current.step + 1)} – {fmtTime(current.end)}
        <div>{msg("输出")} <b>{fmtInt(current.output)}{msg(" Token")}</b></div>
        <div>{msg("吞吐量")} <b>{current.speed.toFixed(1)} tok/s</b></div>
        <div>{msg("缓存命中")} <b>{fmtPercent(current.hit)}</b></div>
        {#if current.output || current.hit != null}<p><RequestLink /></p>{/if}
      </div>
    {/if}
  </ChartTooltip>
  </div>
</div>

<style>
  .trend { min-width: 0; position: relative; display: flex; flex-direction: column; gap: 8px; justify-content: center }
  .legend, .legend span, .tip div { display: flex; align-items: center }
  .legend { gap: 14px; font-size: 12px; flex-wrap: wrap }
  .legend span { gap: 6px }
  .legend span::before { content: ''; width: 15px; height: 3px; border-radius: 4px; background: var(--accent) }
  .legend .hit::before { background: repeating-linear-gradient(90deg, var(--tide-cache-read) 0 4px, transparent 4px 6px) }
  small { color: var(--muted) }
  .legend > small { margin-left: auto }
  .plot { flex: 1 0 0; position: relative; width: 100%; min-height: clamp(116px, 100vh - 480px, 166px); }
  .trend svg, .inspect { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
  .inspect { background: transparent; cursor: crosshair; }
  .inspect.available { cursor: var(--cursor-action); }
  .tip p { border-top: var(--hairline); margin-top: 7px; padding-top: 6px; color: var(--accent); }
  @container (max-width: 840px) {
    .legend > small { font-size: 10px; }
    .legend span:first-child small { display: none; }
  }
  .grid { stroke: var(--line); stroke-dasharray: 4 4 }
  text { fill: var(--muted); font-size: 11px }
  polyline, path { stroke-linejoin: round; stroke-linecap: round; fill: none; stroke-width: 1.8 }
  .tip div { justify-content: space-between; margin-top: 4px }
  b { color: var(--ink) }
</style>
