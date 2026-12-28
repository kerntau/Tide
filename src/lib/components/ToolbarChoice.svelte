<script lang="ts" generics="T extends string">
  import Mark from "../monitor/Mark.svelte";
  import Icon from "../monitor/Icon.svelte";

  type Option = { id: T; label: string; swatch?: "glass" | "solid" };
  let { id, label, title, value, options, onSelect, language = false, filter, hint }: {
    id: string;
    label?: string;
    title: string;
    value: T;
    options: readonly Option[];
    onSelect: (value: T) => void;
    language?: boolean;
    filter?: "agent" | "model" | "period" | "session";
    hint?: string;
  } = $props();

  let trigger: HTMLButtonElement;
  let menu: HTMLDivElement;
  let current = $derived(options.find((option) => option.id === value));

  let prefix = "";
  let lastKey = 0;
  function close() {
    if (menu?.matches(":popover-open")) menu.hidePopover();
  }

  function choose(next: T) {
    close();
    trigger.focus({ preventScroll: true });
    if (next !== value) onSelect(next);
  }

  // 使用弹层前再测量一次。不同语言会改变右侧控件的宽度。
  function position(event: ToggleEvent) {
    if (event.newState !== "open") return;
    // 弹出时由浏览器同步聚焦当前值，避免快速按方向键时被异步打开事件抢回焦点。
    const previous = menu.querySelector("button[autofocus]");
    const current = menu.querySelector<HTMLButtonElement>('[aria-checked="true"]') ?? menu.querySelector("button");
    previous?.removeAttribute("autofocus");
    if (current) current.autofocus = true;
    const rect = trigger.getBoundingClientRect();
    const below = window.innerHeight - rect.bottom;
    const above = below < 260 && rect.top > below;
    const left = filter && rect.left < window.innerWidth / 2;
    const offset = left ? rect.left : window.innerWidth - rect.right;
    menu.style.left = left ? rect.left + "px" : "auto";
    menu.style.right = left ? "auto" : offset + "px";
    menu.style.top = above ? "auto" : (rect.bottom + 5) + "px";
    menu.style.bottom = above ? (window.innerHeight - rect.top + 5) + "px" : "auto";
    menu.style.maxHeight = Math.min(360, (above ? rect.top : below) - 14) + "px";
    menu.style.maxWidth = Math.min(420, window.innerWidth - offset - 10) + "px";
    prefix = "";
  }

  function move(event: KeyboardEvent) {
    if (event.key === "Tab" && event.shiftKey) {
      event.preventDefault();
      close();
      trigger.focus({ preventScroll: true });
      return;
    }
    const items = Array.from(menu.querySelectorAll("button"));
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (!items.length) return;
    let next: number;
    switch (event.key) {
      case "ArrowDown": next = (i + 1) % items.length; break;
      case "ArrowUp": next = (i + items.length - 1) % items.length; break;
      case "Home": next = 0; break;
      case "End": next = items.length - 1; break;
      default: {
        if (event.key.length !== 1 || event.key === " " || event.ctrlKey || event.altKey || event.metaKey) return;
        const key = event.key.toLocaleLowerCase();
        prefix = event.timeStamp - lastKey < 700 ? prefix + key : key;
        lastKey = event.timeStamp;
        next = options.findIndex(option => option.label.toLocaleLowerCase().startsWith(prefix));
        if (next < 0) return;
      }
    }
    event.preventDefault();
    items[next].focus();
  }
</script>

<svelte:window onresize={close} />

{#snippet mark(key: string)}
  {#if filter === "agent"}
    {#if key}<Mark id={key} size={15} />{:else}<Icon name="agents" size={15} />{/if}
  {/if}
{/snippet}

<button bind:this={trigger} class="picker" class:language class:filter={!!filter} data-filter={filter} type="button" popovertarget={id} aria-haspopup="menu"
  aria-label={[title, current?.label].join(" · ")} title={hint ?? (filter ? current?.label : title)}
  onkeydown={(event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      menu.showPopover();
    }
  }}>
  {#if language}<Icon name="languages" size={16} />{/if}
  {@render mark(value)}
  {#if filter === "period"}<Icon name="clock" size={15} />{/if}
  {#if filter === "model"}<Icon name="models" size={15} />{/if}
  <span class="name">{label ?? current?.label}</span>
  <Icon name="down" size={14} />
</button>
<div bind:this={menu} {id} popover="auto" role="menu" tabindex="-1" aria-label={title}
  onbeforetoggle={position} onkeydown={move}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && !menu.contains(event.relatedTarget) && event.relatedTarget !== trigger) close();
  }}>
  {#each options as option (option.id)}
    <button type="button" lang={language ? option.id : undefined} role="menuitemradio" aria-checked={value === option.id}
      tabindex="-1" onclick={() => choose(option.id)}>
      {#if option.swatch}<span class:glass={option.swatch === "glass"}></span>{/if}
      {@render mark(option.id)}
      <span class="name">{option.label}</span>
      {#if value === option.id}<Icon name="check" size={15} />{/if}
    </button>
  {/each}
</div>

<style>
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding-inline: 9px;
    border: 0;
    border-radius: var(--tide-control);
    background: none;
    color: inherit;
    cursor: var(--cursor-action);
    font: 500 12.5px/20px var(--font-ui);
    white-space: nowrap;
    transition: background-color var(--t-fast), color var(--t-fast);
  }
  .picker { gap: 4px; height: var(--tool-height); padding-inline: 7px 5px; }
  .language { gap: 6px; }
  .picker > :global(svg:last-child) { color: var(--t3); transition: transform var(--t-normal) var(--ease-out); }
  .picker:has(+ :popover-open) > :global(svg:last-child) { transform: rotate(180deg); }
  button:hover, .picker:has(+ :popover-open) { background: var(--surface-hover); color: var(--t1); }
  button:active { background: var(--surface-press); }
  [popover] {
    position: fixed;
    inset: auto;
    width: max-content;
    overflow: hidden auto;
    overscroll-behavior: contain;
    min-width: 150px;
    padding: 4px;
    margin: 0;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 10px;
    color: var(--t2);
    box-shadow: 0 6px 24px #0c182420, 0 1px 4px #050e1914;
    transform-origin: top right;
  }
  [popover] button { width: 100%; gap: 10px; }
  [popover] button[aria-checked="true"] { color: var(--tide); background: var(--tide-soft); font-weight: 600; }
  button > :global(svg) { flex: none; }
  [popover] button > :global(svg:last-child), .filter > :global(svg:last-child) { margin-left: auto; }
  /* 为字形留出侧边空间，抵消内距以保持省略宽度和图标间距。 */
  .name { padding-inline: 2px; margin-inline: -2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .picker.filter {
    height: 29px;
    min-width: 0;
    max-width: var(--filter-width, 240px);
    padding-inline: 9px 7px;
    gap: 7px;
    font-size: 12px;
    border: 1px solid var(--border);
    border-radius: var(--tabbar-radius);
    color: var(--t2);
    background: var(--surface);
  }
  .filter:is(:hover, :has(+ :popover-open)) {
    background: var(--surface-hover);
    border-color: color-mix(in srgb, var(--t3) 36%, var(--border));
    color: var(--t1);
  }
  button:focus-visible { outline: var(--focus-ring); outline-offset: 1px; }
  [popover] button:focus-visible { outline-offset: -2px; }
  @container monitor (max-width: 910px) {
    .picker.filter { padding-inline: 6px 4px; gap: 5px; }
  }
  [popover] span:not(.name) { width: 16px; height: 16px; border-radius: 50%; background: var(--surface-2); border: 1px solid var(--border); }
  [popover] .glass { background: linear-gradient(135deg, #fff 10%, #bad4fc 60%, #8fafe3); }
  @media (max-width: 1000px) { .picker { padding-inline: 4px; } }
</style>
