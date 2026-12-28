<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { formatCost } from "../utils/format.js";
  import { settings } from "../stores/settings.js";
  import { formatCompact, hitRate } from "../monitor/requestLog";
  import Icon from "../monitor/Icon.svelte";
  import { fmtCompact } from "../monitor/types";
  import { tr } from "../i18n/index.js";
  import type { UsagePayload } from "../types/index.js";

  interface Props { data: UsagePayload }
  let { data }: Props = $props();

  let threshold = $state(0);
  let showDetails = $state(true);
  $effect(() => {
    const unsub = settings.subscribe((s) => {
      threshold = s.costAlertThreshold;
      showDetails = s.showCardDetails;
    });
    return unsub;
  });

  let overBudget = $derived(threshold > 0 && data.total_cost >= threshold);
  let isLive = $derived(!!data.active_block?.is_active);
  let burnRate = $derived(data.active_block?.burn_rate_per_hour ?? 0);

  let inLabel = $derived(shortCount(data.input_tokens));
  let outLabel = $derived(shortCount(data.output_tokens));
  // Cache reads + writes typically dominate Claude Code totals (the model
  // re-reads cached context every turn). Surfacing this term is what makes
  // in + out + cache reconcile against the headline `total_tokens`.
  let cacheTotal = $derived(
    (data.cache_read_tokens ?? 0)
      + (data.cache_write_5m_tokens ?? 0)
      + (data.cache_write_1h_tokens ?? 0),
  );
  let cacheLabel = $derived(shortCount(cacheTotal));
  let cacheWrites = $derived(data.cache_write_5m_tokens + data.cache_write_1h_tokens);
  let cacheRate = $derived(hitRate({
    input: data.input_tokens, cache_read: data.cache_read_tokens, cache_write: cacheWrites,
  }));
  let unpriced = $derived(data.model_breakdown.some((m) => m.pricing_available === false && m.tokens > 0));
  let missingCost = $derived(unpriced && data.total_cost === 0);
  let coverage = $derived(data.unpriced_tokens && data.total_tokens
    ? Math.max(0, (data.total_tokens - data.unpriced_tokens) / data.total_tokens * 100)
    : null);

  // Fallback facts for the cost card when no edit counts exist.
  let modelCount = $derived(new Set(data.model_breakdown.filter((m) => m.cost > 0 || m.tokens > 0).map((m) => m.display_name)).size);
  let perMillionLabel = $derived(
    !unpriced && data.total_tokens > 0 ? formatCost((data.total_cost / data.total_tokens) * 1_000_000) : "—",
  );

  // Change stats derivations
  let cs = $derived(data.change_stats);

  let compTotal = $derived(
    cs ? cs.code_lines_changed + cs.docs_lines_changed + cs.config_lines_changed + cs.other_lines_changed : 0
  );

  let compPcts = $derived(
    cs && compTotal > 0
      ? {
          code: (cs.code_lines_changed / compTotal) * 100,
          docs: (cs.docs_lines_changed / compTotal) * 100,
          config: (cs.config_lines_changed / compTotal) * 100,
          other: (cs.other_lines_changed / compTotal) * 100,
        }
      : { code: 0, docs: 0, config: 0, other: 0 }
  );

  let effLabel = $derived(
    cs?.cost_per_100_net_lines != null
      ? `${formatCost(cs.cost_per_100_net_lines)}${$tr.metrics.per100Lines}`
      : "—"
  );

  // Composition and $/100L only see sessions that edited files. When some of
  // the period's sessions didn't (research, chat), say how much of the usage
  // the card covers, or a day of mostly research reads as all code.
  let scopeLabel = $derived.by(() => {
    if (!cs || cs.edit_cost_share == null || cs.edit_sessions >= cs.total_sessions) return null;
    const pct = cs.edit_cost_share * 100;
    const share = pct > 0 && pct < 1 ? "<1%" : `${Math.round(pct)}%`;
    return $tr.metrics.scopeLabel(cs.edit_sessions, cs.total_sessions, share);
  });

  let compAriaLabel = $derived(
    compTotal > 0
      ? $tr.metrics.compositionAria(
          `${$tr.metrics.code} ${formatShare(compPcts.code)}, ${$tr.metrics.docs} ${formatShare(compPcts.docs)}, ${$tr.metrics.config} ${formatShare(compPcts.config)}, ${$tr.metrics.other} ${formatShare(compPcts.other)}`,
          scopeLabel,
        )
      : $tr.metrics.noEditsAria
  );

  const countFormat = new Intl.NumberFormat();
  function formatCount(n: number): string {
    return countFormat.format(n);
  }

  function shortCount(n: number): string {
    return formatCompact(Math.round(n));
  }
  function lineCount(n: number): string {
    return n < 10_000 ? formatCount(n) : shortCount(n);
  }

  function formatShare(pct: number): string {
    return pct > 0 && pct < 1 ? "<1%" : `${pct.toFixed(0)}%`;
  }
</script>

<div class="met">
  <div class="met-top">
    <div class="m" class:alert={overBudget} class:live={isLive} title={msg("仅按模型官方单价估算已计价的用量，不含订阅或渠道优惠")}>
      <div class="m-v">{missingCost ? "—" : formatCost(data.total_cost)}</div>
      <div class="m-l">
        <span class="symbol"><Icon name="coins" size={14} /></span>
        {#if isLive}<span class="live-dot"></span>{/if}{overBudget ? $tr.metrics.overBudget : msg("官方价估算")}
        {#if cs && isLive && burnRate > 0}<span class="m-rate" title={$tr.metrics.burnRateTitle}>{formatCost(burnRate)}{$tr.metrics.perHour}</span>{/if}
      </div>
      {#if showDetails}
        {#if cs}
          <div class="m-d">
            <span class:ch-plus={cs.added_lines > 0} title={$tr.metrics.linesAddedTitle(formatCount(cs.added_lines))}>+{lineCount(cs.added_lines)}</span>
            <span class:ch-minus={cs.removed_lines > 0} title={$tr.metrics.linesRemovedTitle(formatCount(cs.removed_lines))}>&minus;{lineCount(cs.removed_lines)}</span>
            <span class="m-d-end" title={$tr.metrics.filesTouchedTitle(formatCount(cs.files_touched))}><b>{lineCount(cs.files_touched)}</b> {$tr.metrics.files(cs.files_touched)}</span>
          </div>
        {:else if unpriced}
          <div class="m-d">
            {#if missingCost}{msg("暂无官方单价")}
            {:else if coverage != null && data.unpriced_tokens}
              <span>{msg("已计价")} <b>{coverage > 99.9 ? ">99.9" : coverage < 0.1 ? "<0.1" : coverage.toFixed(1)}%</b></span>
              <span class="m-d-end" title={formatCount(data.unpriced_tokens)}>{fmtCompact(data.unpriced_tokens)} {msg("未计价")}</span>
            {:else}{msg("部分用量未计价")}{/if}
          </div>
        {:else if isLive && data.active_block}
          <!-- No edit counts (Cursor, Kimi and Gemini never log them; quiet hours for the
               rest): show facts every provider has instead of empty columns. -->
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
      {/if}
    </div>

    <div class="m volume">
      <div class="m-v" title={formatCount(data.total_tokens)}>{fmtCompact(data.total_tokens)}</div>
      <div class="m-l"><span class="symbol"><Icon name="bolt" size={14} /></span>{msg("Token 总量")}</div>
      {#if showDetails}
        <div class="m-d">
          <span class="m-d-i" title={$tr.metrics.inputTokensTitle(formatCount(data.input_tokens))}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v9m-4-4 4 4 4-4M3 14h10" /></svg><b>{inLabel}</b></span>
          <span class="m-d-i" title={$tr.metrics.outputTokensTitle(formatCount(data.output_tokens))}><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 11V2m-4 4 4-4 4 4M3 14h10" /></svg><b>{outLabel}</b></span>
          {#if cacheTotal > 0}<span class="m-d-end cache-total" title={$tr.metrics.cacheTokensTitle(formatCount(cacheTotal))}><b>{cacheLabel}</b> {$tr.metrics.cache}</span>{/if}
        </div>
      {/if}
    </div>

    <div class="m">
      <div class="m-v">{cacheRate}</div>
      <div class="m-l" title={msg("缓存读取量占全部输入的比例，含缓存写入")}><span class="symbol"><Icon name="models" size={14} /></span>{msg("缓存命中率")}</div>
      {#if showDetails}
        <div class="m-d">
          <span title={formatCount(data.cache_read_tokens)}>{msg("读取")} <b>{shortCount(data.cache_read_tokens)}</b></span>
          <span class="m-d-end" title={formatCount(cacheWrites)}>{msg("写入")} <b>{shortCount(cacheWrites)}</b></span>
        </div>
      {/if}
    </div>

    <div class="m">
      <div class="m-v">{formatCount(data.session_count)}</div>
      <div class="m-l"><span class="symbol"><Icon name="chat" size={14} /></span>{msg("会话数")}</div>
      {#if showDetails}
        <div class="m-d">
          <span>{msg("平均")}<span class="session-label">{msg("每会话")}</span></span>
          <span class="m-d-end avg"><b>{data.session_count ? shortCount(data.total_tokens / data.session_count) : "—"}</b>{msg(" Token")}</span>
        </div>
      {/if}
    </div>
  </div>

  <!-- Full-width Composition row (only when data exists) -->
  {#if showDetails && compTotal > 0}
    <div class="m met-comp">
      <div class="comp-head">
        <span>{$tr.metrics.fileEdits}</span>
        <span class="comp-eff">{effLabel}</span>
      </div>
      <div class="comp-note">{$tr.metrics.fileEditsNote}</div>
      <div class="comp-bar" role="img" aria-label={compAriaLabel} title={$tr.metrics.fileEditsTitle}>
        {#if compPcts.code > 0}
          <div class="comp-seg" style="width:{compPcts.code}%;background:var(--comp-code)"></div>
        {/if}
        {#if compPcts.docs > 0}
          <div class="comp-seg" style="width:{compPcts.docs}%;background:var(--comp-docs)"></div>
        {/if}
        {#if compPcts.config > 0}
          <div class="comp-seg" style="width:{compPcts.config}%;background:var(--comp-config)"></div>
        {/if}
        {#if compPcts.other > 0}
          <div class="comp-seg" style="width:{compPcts.other}%;background:var(--comp-other)"></div>
        {/if}
      </div>
      <div class="comp-legend">
        {#if compPcts.code > 0}<span class="comp-item"><span class="comp-dot" style="background:var(--comp-code)"></span>{$tr.metrics.code} {formatShare(compPcts.code)}</span>{/if}
        {#if compPcts.docs > 0}<span class="comp-item"><span class="comp-dot" style="background:var(--comp-docs)"></span>{$tr.metrics.docs} {formatShare(compPcts.docs)}</span>{/if}
        {#if compPcts.config > 0}<span class="comp-item"><span class="comp-dot" style="background:var(--comp-config)"></span>{$tr.metrics.config} {formatShare(compPcts.config)}</span>{/if}
        {#if compPcts.other > 0}<span class="comp-item"><span class="comp-dot" style="background:var(--comp-other)"></span>{$tr.metrics.other} {formatShare(compPcts.other)}</span>{/if}
        {#if scopeLabel}<span class="comp-scope" title={$tr.metrics.scopeTitle}>{scopeLabel}</span>{/if}
      </div>
    </div>
  {/if}
</div>

<style>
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
  .met-comp { width: 100%; }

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
  .m-rate {
    margin-left: auto;
    font-weight: 400;
    color: var(--t3);
    font-variant-numeric: tabular-nums;
  }

  /* One quiet line under the label: +added −removed … files, or in / out … cache. */
  .m-d {
    display: flex; align-items: baseline; gap: 8px;
    font: 400 var(--fs-small)/1.4 var(--font-ui);
    color: var(--t3);
    font-variant-numeric: tabular-nums;
    flex-wrap: wrap;
  }
  .m-d > span { white-space: nowrap; }
  /* Numbers a step larger than the words beside them, so the line reads as values. */
  .m-d b, .m-d .ch-plus, .m-d .ch-minus, .m-d > span:not(:has(b)) { font-size: var(--fs-small); }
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

  /* Alert state */
  .m.alert {
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.25);
  }
  .m.alert .m-v { color: #ef4444; }
  .m.alert .m-l { color: var(--ch-minus); }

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

  /* Change counts */
  .ch-plus { color: var(--ch-plus); }
  .ch-minus { color: var(--ch-minus); }

  /* Composition */
  .comp-head {
    display: flex; justify-content: space-between; align-items: center;
    font: 500 var(--fs-fine)/1 var(--font-ui);
    color: var(--t3);
      }
  .comp-eff {
    font-weight: 400; text-transform: none;
    letter-spacing: .1px; color: var(--t4);
  }
  .comp-note {
    font: 400 var(--fs-fine)/1.3 var(--font-ui);
    color: var(--t3);
    margin-top: 4px;
  }
  .comp-bar {
    display: flex; height: 5px; border-radius: 3px;
    overflow: hidden; background: var(--surface-2);
    margin-top: 5px;
    animation: hBarGrow .35s ease both .12s;
  }
  .comp-seg { height: 100%; flex-shrink: 0; }
  .comp-legend {
    display: flex; gap: 6px; flex-wrap: wrap;
    font: 400 var(--fs-fine)/1 var(--font-ui);
    color: var(--t4); letter-spacing: .1px;
    margin-top: 4px;
  }
  .comp-item { display: flex; align-items: center; gap: 2px; }
  .comp-scope { margin-left: auto; }
  .comp-dot {
    width: 4px; height: 4px; border-radius: 50%;
    flex-shrink: 0;
  }

  @keyframes hBarGrow {
    from { transform: scaleX(0); }
    to { transform: scaleX(1); }
  }
</style>
