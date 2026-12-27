<script lang="ts">
  import ChartTooltip from "../components/ChartTooltip.svelte";
  import { liveSeries } from "./agentOverview";
  import { fmtTime, fmtPercent, type UsageSample } from "./types";

  let { samples, now, minutes }: { samples: UsageSample[]; now: number; minutes: number; } = $props();
  let width = $state(650);
  let hover = $state<number | null>(null);
  const top = 17;
  let height = $state(166);
  const bottom = $derived(Math.max(82, height - 27));
  const left = 40;
  let right = $derived(Math.max(width - 38, left + 1));
  let buckets = $derived(liveSeries(samples, now, minutes));
  let peak = $derived(Math.max(2, Math.ceil(Math.max(...buckets.map(b => b.speed)) / 2) * 2));
  const fractions = $derived(height >= 250 ? [0, .25, .5, .75, 1] : [0, .5, 1]);
  const grid = $derived(fractions.map(fraction => ({ fraction, y: bottom - fraction * (bottom - top) })));
  let step = $derived((right - left) / (buckets.length - 1));
  let points = $derived(buckets.map((b, i) => ({
    ...b,
    x: left + step * i,
    y: bottom - (bottom - top) * b.speed / peak,
    cacheY: b.hit == null ? null : bottom - (bottom - top) * b.hit,
  })));
  let cachePoints = $derived(points.filter(p => p.cacheY != null));
  let line = $derived(points.map(p => p.x + "," + p.y).join(" "));
  // 缓存没有采样值的区间留空，避免连线暗示这些时间也有命中。
  let cacheLine = $derived(points.map((point, index) => {
    if (point.cacheY == null) return "";
    const command = points[index - 1]?.cacheY == null ? "M" : "L";
    return command + point.x + "," + point.cacheY;
  }).join(" "));
  let current = $derived(hover == null ? null : points[hover]);
  let hasData = $derived(points.some(p => p.speed || p.hit != null));
  let ticks = $derived([0, .25, .5, .75, 1].map(n => points[Math.round(n * (points.length - 1))]));
</script>

<div class="trend" bind:clientWidth={width}>
  <div class="legend">
    <span>输出吞吐量 <small>tok/s</small></span><span class="hit">缓存命中率</span>
    <small>每 {buckets[0].step} 秒</small>
  </div>
  <svg bind:clientHeight={height} viewBox={'0 0 ' + Math.max(width, 274) + ' ' + height} role="img"
    aria-label={'近 ' + minutes + ' 分钟吞吐量与缓存命中率'}>
    {#if hasData}
      {#each grid as { fraction, y }}
        <line x1={left} x2={right} y1={y} y2={y} class="grid" />
        <text x={left - 9} y={y + 4} text-anchor="end">{peak * fraction}</text>
        <text x={right + 9} y={y + 4}>{fraction * 100}%</text>
      {/each}
      {#each ticks as tick}
        <text x={tick.x} y={height - 5} text-anchor="middle">{fmtTime(tick.end).slice(0, minutes <= 5 ? 8 : 5)}</text>
      {/each}
      <polygon points={left + ',' + bottom + ' ' + line + ' ' + right + ',' + bottom} fill="var(--accent)" opacity=".09" />
      <polyline points={line} stroke="var(--accent)" />
      <path d={cacheLine} stroke="var(--green)" />
      {#each cachePoints as point}
        <circle cx={point.x} cy={point.cacheY} r="2.6" fill="var(--green)" />
      {/each}
      {#if current}
        <line x1={current.x} x2={current.x} y1={top} y2={bottom} stroke="var(--muted)" stroke-dasharray="4 3" />
        <circle cx={current.x} cy={current.y} r="4" fill="var(--accent)" />
      {/if}
      {#each points as point, i}
        <rect role="presentation" x={point.x - step / 2} y="0" width={step} height={bottom + 4} fill="transparent" onmouseenter={() => hover = i} onmouseleave={() => hover = null} />
      {/each}
    {:else}
      <text x={(left + right) / 2} y={height / 2} text-anchor="middle">这段时间暂无用量</text>
    {/if}
  </svg>
  <ChartTooltip>
    {#if current && hasData}
      <div class="tip">
        {fmtTime(current.end - current.step)} – {fmtTime(current.end)}
        <div>吞吐量 <b>{current.speed.toFixed(1)} tok/s</b></div>
        <div>缓存命中 <b>{fmtPercent(current.hit)}</b></div>
      </div>
    {/if}
  </ChartTooltip>
</div>

<style>
  .trend { min-width: 0; position: relative; display: flex; flex-direction: column; gap: 8px; justify-content: center }
  .legend, .legend span, .tip div { display: flex; align-items: center }
  .legend { gap: 14px; font-size: 12px; flex-wrap: wrap }
  .legend span { gap: 6px }
  .legend span::before { content: ''; width: 15px; height: 3px; border-radius: 4px; background: var(--accent) }
  .legend .hit::before { background: var(--green) }
  small { color: var(--muted) }
  .legend > small { margin-left: auto }
  .trend svg { flex: 1 0 0; width: 100%; height: 0; min-height: clamp(116px, 100vh - 480px, 166px); overflow: visible }
  .grid { stroke: var(--line); stroke-dasharray: 4 4 }
  text { fill: var(--muted); font-size: 11px }
  polyline, path { stroke-linejoin: round; stroke-linecap: round; fill: none; stroke-width: 2 }
  .tip div { justify-content: space-between; margin-top: 4px }
  b { color: var(--ink) }
</style>
