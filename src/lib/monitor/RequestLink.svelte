<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import Icon from "./Icon.svelte";

  // 图表的提示框不接收指针事件，保留同样的视觉提示，点击由图表负责。
  let { scope = "", text = msg("查看请求"), onclick }: { scope?: string; text?: string; onclick?: () => void } = $props();
  let label = $derived([text, scope].filter(Boolean).join(" · "));
</script>

{#snippet content()}
  {text}<Icon name="arrow" size={14} />
{/snippet}
{#if onclick}
  <button type="button" class="requests-link" aria-label={label} title={label} {onclick}>{@render content()}</button>
{:else}
  <span class="requests-link">{@render content()}</span>
{/if}

<style>
  .requests-link {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-height: 26px;
    padding: 0 5px;
    border: 0;
    border-radius: 5px;
    color: var(--tide);
    background: none;
    font: 520 12px/1.3 var(--font-ui);
    white-space: nowrap;
    vertical-align: middle;
    transition: background-color var(--t-fast) var(--ease-out);
  }
  button.requests-link { cursor: var(--cursor-action); }
  button.requests-link:is(:hover, :focus-visible) { background: color-mix(in srgb, var(--tide) 9%, transparent); }
  button.requests-link:focus-visible { outline: var(--focus-ring); outline-offset: 1px; }
  @media (prefers-reduced-motion: no-preference) {
    .requests-link :global(svg) { transition: transform var(--t-fast) var(--ease-out); }
    button.requests-link:is(:hover, :focus-visible) :global(svg) { transform: translateX(1.5px); }
  }
</style>
