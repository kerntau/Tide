<script lang="ts" generics="T extends string">
  import Icon from "../monitor/Icon.svelte";

  type Option = { id: T; label: string; swatch?: "glass" | "solid" };
  let { id, label, title, value, options, onSelect, language = false }: {
    id: string;
    label?: string;
    title: string;
    value: T;
    options: readonly Option[];
    onSelect: (value: T) => void;
    language?: boolean;
  } = $props();

  let trigger: HTMLButtonElement;
  let menu: HTMLDivElement;
  let current = $derived(options.find((option) => option.id === value));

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
    const rect = trigger.getBoundingClientRect();
    menu.style.right = Math.max(8, window.innerWidth - rect.right) + "px";
    menu.style.top = (rect.bottom + 6) + "px";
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
    let next: number;
    switch (event.key) {
      case "ArrowDown": next = (i + 1) % items.length; break;
      case "ArrowUp": next = (i + items.length - 1) % items.length; break;
      case "Home": next = 0; break;
      case "End": next = items.length - 1; break;
      default: return;
    }
    event.preventDefault();
    items[next].focus();
  }
</script>

<svelte:window onresize={close} />

<button bind:this={trigger} class="picker" class:language type="button" popovertarget={id} aria-haspopup="menu"
  aria-label={[title, current?.label].join(" · ")} {title}
  onkeydown={(event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      menu.showPopover();
    }
  }}>
  {#if language}<Icon name="globe" size={16} />{/if}
  {label ?? current?.label}
  <Icon name="down" size={14} />
</button>
<div bind:this={menu} {id} popover="auto" role="menu" tabindex="-1" aria-label={title}
  onbeforetoggle={position} onkeydown={move}
  ontoggle={(event) => {
    if (event.newState === "open") menu.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus({ preventScroll: true });
  }}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && !menu.contains(event.relatedTarget) && event.relatedTarget !== trigger) close();
  }}>
  {#each options as option (option.id)}
    <button type="button" lang={language ? option.id : undefined} role="menuitemradio" aria-checked={value === option.id}
      tabindex="-1" onclick={() => choose(option.id)}>
      {#if option.swatch}<span class:glass={option.swatch === "glass"}></span>{/if}
      {option.label}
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
    font: 500 12.5px/1 var(--font-ui);
    white-space: nowrap;
    transition: background-color var(--t-fast), color var(--t-fast);
  }
  .picker { gap: 4px; height: var(--tool-height); padding-inline: 7px 5px; }
  .language { gap: 6px; }
  .picker :global(svg:last-child) { color: var(--t3); transition: transform var(--t-normal) var(--ease-out); }
  .picker:has(+ :popover-open) :global(svg:last-child) { transform: rotate(180deg); }
  button:hover, .picker:has(+ :popover-open) { background: var(--surface-hover); color: var(--t1); }
  button:active { background: var(--surface-press); }
  [popover] {
    position: fixed;
    inset: auto;
    width: max-content;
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
  [popover] :global(svg) { margin-left: auto; }
  [popover] span { width: 16px; height: 16px; border-radius: 50%; background: var(--surface-2); border: 1px solid var(--border); }
  [popover] .glass { background: linear-gradient(135deg, #fff 10%, #bad4fc 60%, #8fafe3); }
  @media (max-width: 1000px) { .picker { padding-inline: 4px; } }
</style>
