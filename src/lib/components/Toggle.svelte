<script lang="ts">
  import {
    getUsageProviderLabel,
    getUsageProviderLogoKind,
  } from "../providerMetadata.js";
  import type { UsageProvider } from "../types/index.js";
  import ProviderLogo from "./ProviderLogo.svelte";
  import Icon from "../monitor/Icon.svelte";
  import Mark from "../monitor/Mark.svelte";

  type ToggleOption = {
    value: UsageProvider;
    label: string;
    running?: boolean;
  };

  interface Props {
    active: UsageProvider;
    onChange: (provider: UsageProvider) => void;
    brandTheming?: boolean;
    options: ToggleOption[];
    desktop?: boolean;
    vertical?: boolean;
    showSelection?: boolean;
  }
  let { active, onChange, brandTheming = true, options, desktop = false, vertical = false, showSelection = true }: Props = $props();

  let agentCount = $derived(options.filter((option) => option.value !== "all").length);
  let activeIdx = $derived(Math.max(options.findIndex((o) => o.value === active), 0));
  let activeOption = $derived(options[activeIdx] ?? options[0]);
  let showLogo = $derived(brandTheming);
  let activeLogoKind = $derived(getUsageProviderLogoKind(active));
  let activeLabel = $derived(activeOption?.label ?? getUsageProviderLabel(active));
  // Past this many tabs the names no longer fit, so each tab shows its logo.
  const MAX_NAMED_TABS = 5;
  let iconTabs = $derived(!desktop && options.length > MAX_NAMED_TABS);

</script>

<div class="tog-wrap" class:desktop class:vertical>
  {#if showLogo}
    <div class={`provider-logo ${activeLogoKind}`}>
      <ProviderLogo kind={activeLogoKind} size={14} />
      <span>{activeLabel}</span>
    </div>
  {/if}
  <div class="tabbar">
    {#if !desktop}
      <div class="tabbar-thumb" style="width: calc((100% - 2 * var(--tabbar-inset)) / {options.length}); transform: translateX({activeIdx * 100}%)"></div>
    {/if}
    {#each options as opt (opt.value)}
      <button
        class:on={showSelection && active === opt.value}
        class:icon={iconTabs}
        onclick={() => onChange(opt.value)}
        title={desktop && opt.value === "all"
          ? agentCount ? "查看列表中 " + agentCount + " 个 Agent 的总用量" : "查看总用量"
          : vertical ? "查看 " + opt.label + " 的用量" + (opt.running ? " · 运行中" : "") : opt.label}
        aria-label={opt.label}
        aria-pressed={showSelection && active === opt.value}
      >
        {#if iconTabs}
          <ProviderLogo kind={getUsageProviderLogoKind(opt.value)} size={13} />
        {:else}
          {#if desktop}
            <span class="agent-logo" aria-hidden="true">
              {#if opt.value === "all"}
                <Icon name="models" size={16} />
              {:else}
                <Mark id={opt.value} name={opt.label} />
              {/if}
            </span>
          {/if}
          <span class="source-label">{opt.label}</span>
          {#if vertical && opt.value === "all" && agentCount}
            <span class="count" aria-hidden="true">{agentCount}</span>
          {/if}
          {#if vertical && opt.running}<span class="running" aria-label="运行中"></span>{/if}
        {/if}
      </button>
    {/each}
  </div>
</div>

<style>
  .tog-wrap { padding: 10px 12px 0; animation: fadeUp var(--t-slow) var(--ease-out) both .03s; }
  .desktop { padding: 0; animation: none; }
  .desktop .tabbar {
    gap: 2px;
    flex-wrap: wrap;
    padding: 3px;
    border-radius: 9px;
    box-shadow: var(--tide-shadow);
    background: var(--surface);
    border: 1px solid var(--border);
  }
  .desktop .tabbar > button {
    flex: 1 0 auto;
    min-width: max-content;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    font-size: var(--fs-body);
    color: var(--t2);
    border-radius: 6px;
    padding: 6px clamp(7px, .65vw, 11px);
    transition: color var(--t-normal) ease, background var(--t-normal) ease;
  }
  .desktop .tabbar > button:hover { background: var(--surface-hover); color: var(--t1); }
  .desktop .tabbar > button.on {
    color: var(--tide);
    font-weight: 600;
    background: var(--tide-soft);
  }
  .agent-logo {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
  }
  .agent-logo :global(.mark) { width: 100%; height: 100%; }
  .agent-logo :global(.mark svg) { display: block; width: 15px; height: 15px; }
  @container (max-width: 1120px) {
    .desktop .tabbar > button { font-size: var(--fs-small); padding: 5px 3px; gap: 4px; letter-spacing: 0; }
    .agent-logo { width: 16px; height: 16px; }
  }
  .desktop.vertical { min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  .desktop.vertical .tabbar {
    flex-direction: column;
    align-items: stretch;
    border: 0;
    padding: 0;
    gap: 2px;
    box-shadow: none;
    overflow: visible;
  }
  .vertical .tabbar > button {
    justify-content: flex-start;
    width: 100%;
    min-width: 0;
    padding: 0 10px;
    height: 32px;
    gap: 10px;
    font-size: 12.5px;
  }
  @media (max-width: 1110px) {
    .vertical .tabbar > button { padding-inline: 6px; gap: 7px; font-size: 12px; }
  }
  @media (max-height: 700px) {
    .vertical .tabbar > button { height: 28px; }
  }
  .vertical .source-label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .vertical .tabbar > button.on {
    background: color-mix(in srgb, var(--tide) 7%, var(--tide-rail));
    font-weight: 550;
  }
  .vertical .count {
    margin-left: auto;
    font-size: 11px;
    color: var(--t3);
    font-variant-numeric: tabular-nums;
  }
  .vertical .running {
    margin-left: auto;
    width: 5px;
    height: 5px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--tide);
  }
  /* Tabs look: .tabbar in app.css. */
  button.icon { padding: 4px 0; display: flex; justify-content: center; }
  button.icon.on { color: var(--accent, var(--t1)); }

  .provider-logo {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 0 2px 6px;
    animation: fadeUp .2s ease both;
  }
  .provider-logo span {
    font: 600 var(--fs-body)/1 var(--font-ui);
    letter-spacing: .2px;
  }
  .provider-logo.all {
    color: var(--t2);
  }
  .provider-logo.claude {
    color: var(--accent);
  }
  .provider-logo.codex {
    color: var(--accent);
  }
  .provider-logo.cursor {
    color: var(--accent);
  }
  .provider-logo.kimi {
    color: var(--accent);
  }
  .provider-logo.gemini {
    color: var(--accent);
  }
  .provider-logo.generic {
    color: var(--t2);
  }
</style>
