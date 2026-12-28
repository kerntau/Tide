<script lang="ts" module>
  // 固定强度用相对刻度。持续、自动等模式没有可比较的高低顺序。
  const steps = ["low", "medium", "high", "xhigh", "max"];
</script>

<script lang="ts">
  import { effortHint, effortLabel } from "./requestLog";

  let { value, compact = false }: { value?: string | null; compact?: boolean } = $props();
  const fillId = $props.id();
  const mode = $derived(value?.trim().toLowerCase() ?? "");
  const level = $derived(steps.indexOf(mode) + 1);
</script>

{#if mode}
  <span class="effort-badge" class:compact data-mode={mode}
    title={effortHint(value)}>
    {#if mode === "persistent"}
      <svg class="loop" viewBox="0 0 20 16" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" aria-hidden="true">
        <path opacity=".55" d="M3.1 5.1C6.2 2 8.8 6.5 10 8s3.8 6 6.9 2.9" />
        <path d="M16.9 10.9C19.2 8.5 17.8 4.2 14.8 4.2 11.1 4.2 8.9 11.8 5.2 11.8 2.2 11.8.8 7.5 3.1 5.1" />
      </svg>
    {:else if level}
      <svg class="bars" viewBox="0 0 18 14" aria-hidden="true">
        <defs>
          <linearGradient id={fillId} x1="0" x2="0" y1="0" y2="1">
            <stop stop-color="var(--bar-top)" />
            <stop offset="1" stop-color="var(--bar-base)" />
          </linearGradient>
        </defs>
        {#each steps as _, i}
          {@const height = 3 + i * 2.4}
          <rect x={.6 + i * 3.6} y={13.3 - height} width="2.5" {height} rx="1.25"
            class:lit={i < level} style:--i={i} fill={i < level ? "url(#" + fillId + ")" : "currentColor"} />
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
    --bar-top: light-dark(#646875, #f1f3f7);
    --bar-base: light-dark(#343844, #b3b9c4);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    max-width: 100%;
    min-width: 0;
    height: 20px;
    padding-inline: 7px;
    border-radius: 6px;
    vertical-align: middle;
    color: light-dark(#343842, #e9ecf2);
    background:
      radial-gradient(ellipse 69% 122% at 11% 3%, light-dark(#e8ebef, #3a3e49), transparent 94%),
      linear-gradient(154deg, light-dark(#eff0f3, #30343d) 10%, light-dark(#eef0f3, #2c3038) 92%);
    font: 550 11.5px/14px var(--tide-font);
    text-rendering: optimizeLegibility;
    white-space: nowrap;
  }
  .effort-badge > span { overflow: hidden; text-overflow: ellipsis; }
  .effort-badge:lang(zh):not([data-mode="ultra"]) > span {
    font-family: "Microsoft YaHei UI", "PingFang SC", sans-serif;
    font-weight: 500;
    letter-spacing: .018em;
    -webkit-text-stroke: .17px currentColor;
  }
  svg { display: block; flex: none; width: 14px; height: 13px; color: var(--bar-base); }
  .bars { width: 15px; height: 12px; color: light-dark(#c9cdd4, #575d69); overflow: visible; }
  .loop { width: 16px; height: 14px; }
  .compact { height: 17px; font-size: 10.5px; line-height: 13px; gap: 3px; border-radius: 5px; padding-inline: 5px; flex: none; }
  .compact:lang(zh):not([data-mode="ultra"]) > span { padding-top: .5px; }
  .compact svg { width: 12px; height: 11px; }
  .compact .bars { width: 13px; }
  .compact .loop { width: 14px; height: 12px; }
  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .effort-badge:hover .lit {
      transform-box: fill-box;
      transform-origin: bottom;
      animation: ripple 300ms cubic-bezier(.25, .65, .35, 1) calc(var(--i) * 32ms);
    }
    @keyframes ripple {
      42% { transform: scaleY(1.16); filter: brightness(1.17); }
    }
  }
  .unknown { color: var(--t3, inherit); }
</style>
