<script lang="ts">
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import { effortLabel, modelName, priceBand, priceIssue, referenceNote } from "../monitor/requestLog";
  import { agentName, fmtInt, fmtCost, type Currency } from "../monitor/types";
  import { chartMetric } from "../stores/usage.js";
  import { shareLabel, sharePercent } from "./breakdownMetric.js";
  import { modelColor, formatTokens } from "../utils/format.js";
  import EffortBadge from "../monitor/EffortBadge.svelte";
  import PriceTier from "../monitor/PriceTier.svelte";
  import RequestLink from "../monitor/RequestLink.svelte";
  import type { UsageGroup, UsageVariant } from "./breakdownMetric.js";

  let { row, currency, byAgent, modelHints, openGroup }: {
    row: UsageGroup;
    currency: Currency;
    byAgent: boolean;
    modelHints?: Record<string, string>;
    openGroup?: (row: UsageGroup, variant?: UsageVariant) => void;
  } = $props();

  // 相同来源与计费规则只解释一次，强度不同的记录分别追溯。
  const groups = $derived.by(() => {
    const grouped = new Map<string, { sample: UsageVariant; rows: UsageVariant[]; confirmed: number; count: number }>();
    for (const band of row.variants) {
      const key = JSON.stringify([band.agent, band.model, band.provider, band.rate, band.issue, band.reference_model]);
      const group = grouped.get(key) ?? { sample: band, rows: [], confirmed: 0, count: 0 };
      group.rows.push(band);
      group.count += band.count;
      group.confirmed += band.confirmed;
      grouped.set(key, group);
    }
    return [...grouped];
  });

  function origin(confirmed: number, count: number) {
    if (!confirmed) return msg("记录模型");
    if (confirmed === count) return msg("实际模型");
    return msg("{0} 条含返回型号", fmtInt(confirmed));
  }
</script>

<div class="model-rates" data-agent={byAgent ? row.model_key : undefined}
  style:--band-color={byAgent ? "var(--agent-color, var(--tide))" : modelColor(row.model_key)}>
  {#if openGroup && row.variants.length > 1}
    <header>
      <strong>{msg("时段合计")}</strong>
      <span>{msg("{0} 条记录", fmtInt(row.variants.reduce((n, b) => n + b.count, 0)))}</span>
      <RequestLink scope={localModelLabel(row.display_name) + " · " + msg("时段合计")} onclick={() => openGroup?.(row)} />
    </header>
  {/if}
  {#each groups as [key, group] (key)}
    {@const sample = group.sample}
    {@const rate = sample.rate}
    {@const label = byAgent ? modelName(sample.name) : agentName(sample.agent)}
    <section class="rate-group">
      <div class="heading">
        <strong title={sample.model}>{label}</strong>
        {#if byAgent && sample.provider}<span>{localModelLabel(sample.provider)}</span>{/if}
        <PriceTier {rate} />
      </div>
      <div class="bands">
        {#each group.rows as band}
          {@const share = sharePercent(band[$chartMetric], row[$chartMetric])}
          <div class="band">
            <span class="level">
              {#if band.effort}<EffortBadge value={band.effort} />{:else}{msg("未记录强度")}{/if}
            </span>
            <span class="ratio" title={$chartMetric === "cost" ? msg("费用占比") : msg("用量占比")}>
              <i><span style:width={(share ?? 0) + "%"}></span></i>
              {shareLabel(share)}
            </span>
            <span class="quantity">{msg("{0} 条记录", fmtInt(band.count))}</span>
            <span title={fmtInt(band.tokens)}>{formatTokens(band.tokens)}{msg(" Token")}</span>
            <b>{rate ? fmtCost(band.cost, currency) : "—"}</b>
            {#if openGroup}
              <RequestLink scope={[label, effortLabel(band.effort), priceBand(rate)].join(" · ")}
                onclick={() => openGroup?.(row, band)} />
            {/if}
          </div>
        {/each}
      </div>
      <details open={groups.length === 1}>
        <summary>{origin(group.confirmed, group.count)} · {localModelLabel(sample.model)}
          {#if rate?.reference}
            · {msg("参考价")}
          {:else if rate?.threshold}
            · {msg("单次输入（含缓存）")}{rate.tier === "long" ? ">" : "≤"} {fmtInt(rate.threshold)}
          {:else}
            · {rate ? msg("官方单价") : msg("未计价原因")}
          {/if}
        </summary>
        {#if rate}
          {#if rate.reference}<p>{referenceNote(rate, sample.reference_model)}</p>{/if}
          <p>{msg("每百万 Token（")}{rate.cny ? msg("元") : msg("美元")}{msg("） · 输入")} {rate.input} {msg("· 缓存读取")} {rate.read} {msg("· 输出")} {rate.output}</p>
        {:else if sample.issue === "unknown_model" && modelHints?.[sample.model]}
          <p>{msg("同名请求曾返回")} {modelName(modelHints[sample.model])}{msg("。这部分仅有别名，未计入费用。")}</p>
        {:else}
          <p>{priceIssue(sample.issue ?? undefined)}</p>
        {/if}
      </details>
    </section>
  {/each}
</div>

<style>
  .model-rates {
    grid-column: 1 / -1;
    min-width: 0;
    overflow-wrap: anywhere;
    background: color-mix(in srgb, var(--surface-2) 65%, var(--surface));
    padding: 0 8px 3px 12px;
    border-radius: 0 0 8px 8px;
    color: var(--t2);
    font: 400 12px/1.5 var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  @media (prefers-reduced-motion: no-preference) {
    .model-rates { animation: appear var(--t-fast) var(--ease-out); }
    @keyframes appear { from { opacity: .6; transform: translateY(-2px); } }
  }
  header, .heading { display: flex; gap: 3px 10px; flex-wrap: wrap; align-items: center; }
  header { padding: 4px 0; }
  header > span { margin-right: auto; }
  .rate-group { padding: 9px 0; }
  header + section, section + section { border-top: 1px solid var(--border); }
  .heading { margin-bottom: 4px; }
  .bands { display: grid; grid-template-columns: minmax(90px, 1fr) repeat(4, max-content); gap: 0 clamp(8px, 2cqi, 22px); }
  .band {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    min-height: 33px;
    text-align: right;
  }
  .ratio { display: none; }
  @container (min-width: 660px) {
    .bands { grid-template-columns: 110px minmax(98px, 1fr) minmax(76px, max-content) minmax(98px, max-content) minmax(70px, max-content) max-content; }
    .band { min-height: clamp(38px, 5.1cqh, 49px); }
    .ratio { display: grid; grid-template-columns: minmax(30px, 1fr) 50px; align-items: center; gap: 6px; color: var(--t3); }
    .ratio i, .ratio i span { display: block; height: 4px; border-radius: 2px; }
    .ratio i { background: var(--border); }
    .ratio i span { background: var(--band-color, var(--tide)); }
  }
  .band + .band { border-top: 1px solid color-mix(in srgb, var(--border) 50%, transparent); }
  .level { text-align: left; color: var(--t3); }
  strong, b { color: var(--t1); font-weight: 550; }
  details { margin-top: 5px; color: var(--t3); font-size: var(--fs-small); }
  summary { width: fit-content; cursor: var(--cursor-action); }
  summary:hover { color: var(--t1); }
  p { margin: 3px 0 0; color: var(--t2); }
  @container (max-width: 478px) {
    .bands { grid-template-columns: minmax(90px, 1fr) max-content max-content max-content; }
    .band { padding: 5px 0; row-gap: 4px; }
    .band .quantity { grid-area: 2 / 1; text-align: left; font-size: var(--fs-small); color: var(--t3); }
    .band > :global(:nth-child(n+4)) { grid-row: 1 / 3; }
  }
  @container (max-width: 396px) {
    .bands { grid-template-columns: max-content minmax(0, 1fr) max-content; }
    .band span:nth-child(4) { grid-column: 2; grid-row: 2; }
    .band b { grid-column: 2; grid-row: 1; }
  }
</style>
