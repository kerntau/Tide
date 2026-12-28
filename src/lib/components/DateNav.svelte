<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { tr } from "../i18n/index.js";
  import { activeOffset, customWindow } from "../stores/usage.js";
  import type { DailyUsage } from "../monitor/types.js";
  import Icon from "../monitor/Icon.svelte";
  import DateRangePicker from "./DateRangePicker.svelte";

  let { periodLabel, hasEarlierData, agent, today, daily, preset }: {
    periodLabel: string;
    preset?: { start: string; end: string } | null;
    hasEarlierData: boolean;
    agent: string;
    today: string;
    daily: DailyUsage[];
  } = $props();

  function reset() {
    $customWindow = null;
    $activeOffset = 0;
  }
</script>

<div class="date-nav">
  {#if $customWindow || $activeOffset < 0}
    <button class="arrow" onclick={reset} title={msg("回到当前时段")} aria-label={msg("回到当前时段")}>
      <Icon name="refresh" size={14} />
    </button>
  {/if}
  {#if !$customWindow}
    <button class="arrow" disabled={!hasEarlierData} onclick={() => $activeOffset--}
      aria-label={$tr.popover.previousPeriodAria} title={$tr.popover.previousPeriodAria}>
      <Icon name="left" size={16} />
    </button>
  {/if}
  <DateRangePicker {preset} {today} {daily} {agent} value={$customWindow} label={periodLabel}
    onApply={window => { $activeOffset = 0; $customWindow = window; }} />
  {#if !$customWindow}
    <button class="arrow" disabled={$activeOffset === 0} onclick={() => $activeOffset++}
      aria-label={$tr.popover.nextPeriodAria} title={$tr.popover.nextPeriodAria}>
      <Icon name="right" size={16} />
    </button>
  {/if}
</div>

<style>
  .date-nav { display: flex; align-items: center; gap: 3px; min-width: 0; }
  .arrow {
    display: grid; place-items: center; width: 27px; height: 28px; flex: none; border: none;
    background: none; border-radius: var(--tide-control); color: var(--t2); cursor: var(--cursor-action);
    transition: background var(--t-fast), color var(--t-fast);
  }
  .arrow:hover:enabled { background: var(--surface-hover); color: var(--tide); }
  .arrow:disabled { cursor: default; opacity: .35; }
</style>
