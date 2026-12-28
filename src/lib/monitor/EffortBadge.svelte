<script lang="ts" module>
  // 固定强度用相对刻度。持续、自动等模式没有可比较的高低顺序。
  const steps = ["low", "medium", "high", "xhigh", "max"];
</script>

<script lang="ts">
  import { effortHint, effortLabel } from "./requestLog";

  let { value, compact = false }: { value?: string | null; compact?: boolean } = $props();
  const mode = $derived(value?.trim().toLowerCase() ?? "");
  const level = $derived(steps.indexOf(mode) + 1);
</script>

{#if mode}
  <span class="effort-badge" class:compact class:fixed={level > 0} data-mode={mode}
    title={effortHint(value)}>
    {#if mode === "persistent"}
      <svg class="loop" viewBox="0 0 20 16" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" aria-hidden="true">
        <path opacity=".55" d="M3.1 5.1C6.2 2 8.8 6.5 10 8s3.8 6 6.9 2.9" />
        <path d="M16.9 10.9C19.2 8.5 17.8 4.2 14.8 4.2 11.1 4.2 8.9 11.8 5.2 11.8 2.2 11.8.8 7.5 3.1 5.1" />
      </svg>
    {:else if level}
      <svg viewBox="0 0 17 14" fill="currentColor" aria-hidden="true">
        {#each steps as _, i}
          <rect x={i * 3.5} y={9.5 - i * 2} width="2.5" height={3 + i * 2} rx="1.15" opacity={i < level ? 1 : .2} />
        {/each}
      </svg>
    {:else if mode === "adaptive" || mode === "ultra"}
      <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
        <path d="M7 1.5Q7.5 7 13 8Q7.5 8.5 7 14.5Q6 8.5 1 8Q6 7 7 1.5M13 .5Q13.4 2.7 15.5 3Q13.4 3.3 13 5.5Q12.6 3.3 10.5 3Q12.6 2.7 13 .5" />
      </svg>
    {/if}
    <span>{effortLabel(value)}</span>
  </span>
{:else}
  <span class="unknown" title={effortHint(value)}>—</span>
{/if}

<style>
  .effort-badge {
    --tone: light-dark(#605773, #d5c8ef);
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    min-width: 0;
    height: 20px;
    padding-inline: 6px;
    border-radius: 6px;
    vertical-align: middle;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 9%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tone) 8%, transparent);
    font-size: 11px;
    line-height: 1;
    font-weight: 550;
    white-space: nowrap;
  }
  .effort-badge > span { overflow: hidden; text-overflow: ellipsis; }
  .effort-badge[data-mode="persistent"] { --tone: light-dark(#705397, #d9bffa); }
  .effort-badge.fixed { --tone: light-dark(#376860, #99d8c9); }
  .effort-badge[data-mode="max"], .effort-badge[data-mode="ultra"] { --tone: light-dark(#945720, #f6c08c); }
  svg { display: block; width: 14px; height: 13px; flex: none; }
  .loop { width: 16px; height: 14px; }
  .effort-badge.compact { height: 17px; font-size: 10px; gap: 3px; border-radius: 5px; padding-inline: 4px; flex: none; max-width: 100%; }
  .compact svg { width: 13px; height: 12px; }
  .compact .loop { width: 15px; }
  .unknown { color: var(--t3, inherit); }
</style>
