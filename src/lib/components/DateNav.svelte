<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { tr } from "../i18n/index.js";

  interface Props {
    periodLabel: string;
    hasEarlierData: boolean;
    isAtPresent: boolean;
    onBack: () => void;
    onForward: () => void;
    onReset: () => void;
  }
  let { periodLabel, hasEarlierData, isAtPresent, onBack, onForward, onReset }: Props = $props();
</script>

<div class="date-nav">
  <button
    class="arrow"
    class:disabled={!hasEarlierData}
    disabled={!hasEarlierData}
    onclick={onBack}
    aria-label={$tr.popover.previousPeriodAria}
    title={$tr.popover.previousPeriodAria}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m10 3-5 5 5 5" /></svg>
  </button>

  <button
    class="label"
    class:clickable={!isAtPresent}
    onclick={onReset}
    disabled={isAtPresent}
    aria-label={$tr.popover.currentPeriodAria}
    title={isAtPresent ? periodLabel : msg("回到当前时段")}
  >{periodLabel}</button>

  <button
    class="arrow"
    class:disabled={isAtPresent}
    disabled={isAtPresent}
    onclick={onForward}
    aria-label={$tr.popover.nextPeriodAria}
    title={$tr.popover.nextPeriodAria}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg>
  </button>
</div>

<style>
  .date-nav {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    padding: 0;
    font-variant-numeric: tabular-nums;
  }
  .arrow {
    background: none;
    border: none;
    display: grid;
    place-items: center;
    color: var(--t2);
    cursor: var(--cursor-action);
    width: 32px;
    height: 32px;
    border-radius: 7px;
    transition: color var(--t-fast) ease, opacity var(--t-fast) ease, background var(--t-fast) ease;
    line-height: 1;
  }
  .arrow svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linejoin: round;
    stroke-linecap: round;
    transition: transform var(--t-fast) var(--ease-out);
  }
  .arrow:first-child:hover:enabled svg { transform: translateX(-2px); }
  .arrow:last-child:hover:enabled svg { transform: translateX(2px); }
  .arrow:hover:not(:disabled) {
    color: var(--t1);
    background: var(--surface-hover);
  }
  .arrow.disabled {
    color: var(--t4, var(--t3));
    cursor: default;
    opacity: 0.4;
  }
  .label {
    background: none;
    border: none;
    font: 500 var(--fs-body)/1 var(--font-ui);
    color: var(--t1);
    letter-spacing: 0.2px;
    cursor: default;
    padding: 9px 8px;
    min-width: 132px;
    border-radius: 4px;
    transition: color var(--t-fast) ease;
  }
  .label.clickable {
    cursor: var(--cursor-action);
  }
  .label.clickable:hover {
    background: var(--surface-press);
    color: var(--accent);
  }
</style>
