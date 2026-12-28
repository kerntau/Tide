<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { formatCost } from "../utils/format.js";
  import { formatCompact, hitRate } from "../monitor/requestLog";
  import Icon from "../monitor/Icon.svelte";
  import { fmtCompact } from "../monitor/types";
  import { tr } from "../i18n/index.js";
  import type { UsagePayload } from "../types/index.js";

  interface Props { data: UsagePayload; inspectCost: (issue: "reference" | "unpriced") => void }
  let { data, inspectCost }: Props = $props();

  let isLive = $derived(!!data.active_block?.is_active);
  let burnRate = $derived(data.active_block?.burn_rate_per_hour ?? 0);

  let inLabel = $derived(shortCount(data.input_tokens));
  let outLabel = $derived(shortCount(data.output_tokens));
  let cacheWrites = $derived(data.cache_write_5m_tokens + data.cache_write_1h_tokens);
  let cacheTotal = $derived(data.cache_read_tokens + cacheWrites);
  let cacheLabel = $derived(shortCount(cacheTotal));
  let cacheRate = $derived(hitRate({
    input: data.input_tokens, cache_read: data.cache_read_tokens, cache_write: cacheWrites,
  }));
  let reference = $derived((data.reference_tokens ?? 0) > 0);
  let unpriced = $derived(data.model_breakdown.some((m) => m.pricing_available === false && m.tokens > 0));
  let missingCost = $derived(unpriced && data.total_cost === 0);
  let coverage = $derived(data.unpriced_tokens && data.total_tokens
    ? Math.max(0, (data.total_tokens - data.unpriced_tokens) / data.total_tokens * 100)
    : null);

  let modelCount = $derived(new Set(data.model_breakdown.filter((m) => m.cost > 0 || m.tokens > 0).map((m) => m.display_name)).size);
  let perMillionLabel = $derived(
    !unpriced && data.total_tokens > 0 ? formatCost((data.total_cost / data.total_tokens) * 1_000_000) : "—",
  );

  const countFormat = new Intl.NumberFormat();
  function formatCount(n: number): string {
    return countFormat.format(n);
  }

  function shortCount(n: number): string {
    return formatCompact(Math.round(n));
  }
</script>

<div class="met">
  <div class="met-top">
    <div class="m" title={reference ? msg("参考估算已计入合计，不代表实际扣款。") : msg("仅按模型官方单价估算已计价的用量，不含订阅或渠道优惠")}>
      <div class="m-v">{missingCost ? "—" : unpriced ? $tr.common.partialCost(formatCost(data.total_cost)) : formatCost(data.total_cost)}</div>
      <div class="m-l">
        <span class="symbol"><Icon name="coins" size={14} /></span>
        {#if isLive}<span class="live-dot"></span>{/if}{reference ? msg("估算费用") : msg("官方价估算")}
      </div>
      {#if reference}
        <button class="m-d missing" title={msg("查看参考价请求") + " · " + formatCount(data.reference_tokens ?? 0) + msg(" Token")}
          onclick={() => inspectCost("reference")}>
          <span>{msg("其中参考价")}</span><b>{formatCost(data.reference_cost ?? 0)}</b>
          <Icon name="right" size={13} />
        </button>
      {:else if unpriced}
        <button class="m-d missing" title={msg("查看未计价请求")} onclick={() => inspectCost("unpriced")}>
          {#if missingCost}{msg("暂无官方单价")}
          {:else if coverage != null && data.unpriced_tokens}
            <span>{msg("已计价")} <b>{coverage > 99.9 ? ">99.9" : coverage < 0.1 ? "<0.1" : coverage.toFixed(1)}%</b></span>
            <span class="m-d-end" title={formatCount(data.unpriced_tokens)}>{fmtCompact(data.unpriced_tokens)} {msg("未计价")}</span>
          {:else}{msg("部分用量未计价")}{/if}
          <Icon name="right" size={13} />
        </button>
      {:else if isLive && data.active_block}
        <div class="m-d">
          <span title={$tr.metrics.burnRateTitle}><b>{formatCost(burnRate)}</b>{$tr.metrics.perHour}</span>
          <span class="m-d-end" title={$tr.metrics.projectedTitle}><b>{formatCost(data.active_block.projected_cost)}</b> {$tr.metrics.projected}</span>
        </div>
      {:else}
        <div class="m-d">
          <span title={$tr.metrics.modelsTitle}><b>{formatCount(modelCount)}</b> {$tr.metrics.models(modelCount)}</span>
          <span class="m-d-end" title={$tr.metrics.perMillionTitle}><b>{perMillionLabel}</b> {$tr.metrics.perMillion}</span>
        </div>
      {/if}
    </div>

    <div class="m volume">
      <div class="m-v" title={formatCount(data.total_tokens)}>{fmtCompact(data.total_tokens)}</div>
      <div class="m-l"><span class="symbol"><Icon name="bolt" size={14} /></span>{msg("Token 总量")}</div>
      <div class="m-d">
        <span class="m-d-i" title={$tr.metrics.inputTokensTitle(formatCount(data.input_tokens))}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v9m-4-4 4 4 4-4M3 14h10" /></svg><b>{inLabel}</b></span>
        <span class="m-d-i" title={$tr.metrics.outputTokensTitle(formatCount(data.output_tokens))}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 11V2m-4 4 4-4 4 4M3 14h10" /></svg><b>{outLabel}</b></span>
        {#if cacheTotal > 0}<span class="m-d-end cache-total" title={$tr.metrics.cacheTokensTitle(formatCount(cacheTotal))}><b>{cacheLabel}</b> {$tr.metrics.cache}</span>{/if}
      </div>
    </div>

    <div class="m">
      <div class="m-v">{cacheRate}</div>
      <div class="m-l" title={msg("缓存读取量占全部输入的比例，含缓存写入")}><span class="symbol"><Icon name="models" size={14} /></span>{msg("缓存命中率")}</div>
      <div class="m-d">
        <span title={formatCount(data.cache_read_tokens)}>{msg("读取")} <b>{shortCount(data.cache_read_tokens)}</b></span>
        <span class="m-d-end" title={formatCount(cacheWrites)}>{msg("写入")} <b>{shortCount(cacheWrites)}</b></span>
      </div>
    </div>

    <div class="m">
      <div class="m-v">{formatCount(data.session_count)}</div>
      <div class="m-l"><span class="symbol"><Icon name="chat" size={14} /></span>{msg("会话数")}</div>
      <div class="m-d">
        <span>{msg("平均")}<span class="session-label">{msg("每会话")}</span></span>
        <span class="m-d-end avg"><b>{data.session_count ? shortCount(data.total_tokens / data.session_count) : "—"}</b>{msg(" Token")}</span>
      </div>
    </div>
  </div>
</div>

<style>
  .m-d.missing { background: none; border: 0; padding: 0; gap: 4px; cursor: var(--cursor-action); }
  .missing :global(svg) { color: var(--tide); flex: none; }
  .missing:hover, .missing:hover .m-d-end { color: var(--tide); }
  .met {
    container-type: inline-size;
  }
  .met-top {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    border: 1px solid var(--border);
    border-radius: var(--tide-radius);
    background: var(--surface);
    box-shadow: var(--tide-shadow);
    padding-block: 11px;
  }
  .met-top .m {
    padding-block: 0;
    border: none;
    border-radius: 0;
    box-shadow: none;
  }
  .met-top .m:not(.volume) { border-left: 1px solid var(--border); }
  .volume { order: -1; }
  .symbol {
    display: inline-flex;
    color: var(--tide);
  }
  @container (max-width: 940px) {
    .met-top .m-d { font-size: var(--fs-fine); gap: 4px; }
    .met-top .m-d .cache-total { display: none; }
    .met-top .m-d-i { flex: 1; }
    .met-top .m-v { font-size: 20px; }
  }
  @container (min-width: 600px) and (max-width: 800px) {
    .met-top { padding-block: 9px; }
    .met-top .m { padding-inline: 10px; gap: 4px; }
    .met-top .m-v { font-size: 18px; }
    .met-top .m-l { font-size: 12px; }
    .met-top .m-d, .met-top .m-d b { font-size: 11px; }
    .met-top .session-label, .met-top .m-d-end:not(.avg) { display: none; }
    .met-top .m-d-end.avg { margin-left: 2px; }
    .met-top .m-d-i { flex: initial; }
  }
  @container (max-width: 599px) {
    .met-top { grid-template-columns: repeat(2, minmax(0, 1fr)); row-gap: 14px; }
    .met-top .m:nth-child(3) { border-left: none; }
  }

  .m {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    padding: 10px clamp(10px, 1vw, 16px);
    border-radius: var(--tide-radius);
    box-shadow: var(--tide-shadow);
    background: var(--surface);
    border: 1px solid var(--border);
    transition: background var(--t-fast) ease;
  }
  .m-v {
    font: 600 clamp(20px, 1.55vw, 23px)/1.15 var(--font-ui);
    color: var(--t1); font-variant-numeric: tabular-nums;
    letter-spacing: -.4px;
    user-select: text;
  }
  .m-l {
    display: flex; align-items: center; gap: 5px;
    order: -1;
    font: 500 var(--fs-body)/1.2 var(--font-ui);
    color: var(--t2);
  }
  .m-d {
    display: flex; align-items: baseline; gap: 8px;
    font: 400 var(--fs-small)/1.4 var(--font-ui);
    color: var(--t3);
    font-variant-numeric: tabular-nums;
    flex-wrap: wrap;
  }
  .m-d > span { white-space: nowrap; }
  /* Numbers a step larger than the words beside them, so the line reads as values. */
  .m-d b, .m-d > span:not(:has(b)) { font-size: var(--fs-small); }
  .m-d b { font-weight: 500; color: var(--t2); }
  .m-d-end { margin-left: auto; }
  /* Down / up arrows stand for in / out (cache keeps its word: no icon says it),
     so token counts in the billions still fit the line. */
  .m-d-i { display: inline-flex; align-items: center; gap: 3px; }
  .m-d-i svg {
    width: 11px; height: 11px; flex-shrink: 0;
    fill: none; stroke: currentColor; stroke-width: 1.6;
    stroke-linecap: round; stroke-linejoin: round;
  }

  /* Live dot */
  .live-dot {
    width: 4px; height: 4px; border-radius: 50%;
    background: var(--accent);
    flex-shrink: 0;
    /* Signal the transition to live, then keep the accent dot without
       scheduling frames throughout a potentially hours-long session. */
    animation: livePulse 2s ease-in-out 2;
  }
  @keyframes livePulse {
    0%, 100% { opacity: 1; }
    50% { opacity: 0.3; }
  }
</style>
