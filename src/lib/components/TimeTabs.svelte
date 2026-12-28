<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import type { UsagePeriod } from "../types/index.js";
  import { periodTabs } from "../views/periodMode.js";
  import { settings } from "../stores/settings.js";
  import { tr } from "../i18n/index.js";

  interface Props {
    active: UsagePeriod;
    onChange: (period: UsagePeriod) => void;
  }
  let { active, onChange }: Props = $props();

  let tabs = $derived(periodTabs($settings.rollingPeriods, $tr).map((tab) =>
    tab.value === "5h" ? { ...tab, label: msg("近 5 小时") } : tab,
  ));

  let activeIdx = $derived(Math.max(tabs.findIndex((t) => t.value === active), 0));
</script>

<div class="tabbar tabs">
  <div class="tabbar-thumb" style="width: calc((100% - 2 * var(--tabbar-inset)) / {tabs.length}); transform: translateX({activeIdx * 100}%)"></div>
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
  /* Look: .tabbar in app.css. */
  .tabs {
    margin: 0;
    width: min(100%, clamp(390px, 35vw, 480px));
    --tabbar-radius: 8px;
    --tabbar-inset: 3px;
    --tabbar-track: var(--surface);
    --tabbar-thumb: color-mix(in srgb, var(--accent) 10%, transparent);
    border: 1px solid var(--border);
  }
  .tabs > button {
    padding: 8px 4px;
    font-size: var(--fs-body);
    color: var(--t2);
  }
  .tabs > button.on { font-weight: 600; }
  .tabs > button:hover { color: var(--t1); }
</style>
