<script lang="ts">
  import type { UsagePeriod } from "../types/index.js";
  import { periodTabs } from "../views/periodMode.js";
  import { tr } from "../i18n/index.js";

  interface Props {
    active: UsagePeriod | null;
    onChange: (period: UsagePeriod) => void;
  }
  let { active, onChange }: Props = $props();

  let tabs = $derived(periodTabs($tr));
  let activeIdx = $derived(Math.max(tabs.findIndex((t) => t.value === active), 0));
</script>

<div class="tabbar tabs" class:inactive={!active} style:--segments={tabs.length} style:--index={activeIdx}>
  {#each tabs as tab}
    <button
      class:on={active === tab.value}
      aria-pressed={active === tab.value}
      onclick={() => onChange(tab.value)}
      title={tab.label}
    >
      {tab.label}
    </button>
  {/each}
</div>

<style>
  .tabs { width: min(100%, clamp(390px, 35vw, 480px)); }
  .tabs.inactive::before { opacity: 0; }
  button {
    position: relative;
    flex: 1;
    height: 27px;
    background: none;
    border: 0;
    border-radius: var(--tabbar-thumb-radius);
    color: var(--t2);
    cursor: var(--cursor-action);
    white-space: nowrap;
    font: 500 var(--fs-label)/1.2 var(--font-ui);
    transition: color var(--t-fast);
  }
  button:hover { color: var(--t1); }
  button.on { color: var(--tide); font-weight: 600; }
</style>
