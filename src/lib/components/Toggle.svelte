<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import type { UsageProvider } from "../types/index.js";
  import Icon from "../monitor/Icon.svelte";
  import Mark from "../monitor/Mark.svelte";

  type Source = { value: UsageProvider; label: string; running?: boolean };
  let { active, options, showSelection, onChange }: {
    active: UsageProvider;
    options: Source[];
    showSelection: boolean;
    onChange: (provider: UsageProvider) => void;
  } = $props();

  const agentCount = $derived(options.filter((item) => item.value !== "all").length);

  function hint(item: Source) {
    if (item.value === "all") {
      return agentCount ? msg("查看列表中 {0} 个 Agent 的总用量", agentCount) : msg("查看总用量");
    }
    return msg("查看 {0} 的用量", item.label) + (item.running ? msg(" · 运行中") : "");
  }
</script>

<div class="sources" role="group" aria-label={msg("我的 Agent")}>
  {#each options as item (item.value)}
    <button type="button" aria-pressed={showSelection && active === item.value}
      title={hint(item)} onclick={() => onChange(item.value)}>
      <span class="agent-logo" aria-hidden="true">
        {#if item.value === "all"}<Icon name="models" size={16} />
        {:else}<Mark id={item.value} size={18} />{/if}
      </span>
      <span class="source-label">{item.label}</span>
      {#if item.value === "all" && agentCount}
        <span class="count" aria-hidden="true">{agentCount}</span>
      {:else if item.running}
        <span class="running" role="img" aria-label={msg("运行中")}></span>
      {/if}
    </button>
  {/each}
</div>

<style>
  .sources { display: grid; gap: 2px; grid-template-columns: minmax(0, 1fr); min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  button {
    display: flex;
    align-items: center;
    padding-inline: 10px;
    gap: 10px;
    height: 32px;
    font: 500 12.5px/1.3 var(--font-ui);
    color: var(--t2);
    border: none;
    border-radius: var(--tide-control);
    background: transparent;
    cursor: var(--cursor-action);
    transition: color var(--t-fast), background-color var(--t-fast);
  }
  button:hover { background: var(--surface-hover); color: var(--t1); }
  button[aria-pressed="true"] { background: var(--tide-soft); color: var(--tide); font-weight: 600; }
  .agent-logo { display: grid; place-items: center; width: 18px; height: 18px; flex: none; }
  .source-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .count, .running { margin-left: auto; flex: none; }
  .count { font: 500 11px/1 var(--font-ui); color: var(--t3); font-variant-numeric: tabular-nums; }
  .running { width: 6px; height: 6px; border-radius: 50%; background: var(--tide); }
  @media (max-width: 1110px) {
    button { padding-inline: 6px; gap: 7px; font-size: 12px; }
  }
  @media (max-height: 700px) { button { height: 28px; } }
</style>
