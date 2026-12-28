<script lang="ts">
  import { tick } from "svelte";
  import { msg } from "../i18n/desktop.js";
  import { intlLocale } from "../i18n/language.js";
  import Icon from "../monitor/Icon.svelte";
  import type { DailyUsage } from "../monitor/types.js";
  import { localWindow, shiftDay, windowFields, windowLabel, type TimeWindow } from "./timeWindow.js";

  let { value, label, today, daily, agent = "", compact = false, preset, daysOnly = false, onApply }: {
    value: TimeWindow | null;
    label?: string;
    preset?: { start: string; end: string } | null;
    today: string;
    daily: DailyUsage[];
    agent?: string;
    compact?: boolean;
    daysOnly?: boolean;
    onApply: (window: TimeWindow) => void;
  } = $props();

  let trigger: HTMLButtonElement;
  let panel: HTMLDivElement;
  const id = $props.id();
  let first = $state("");
  let last = $state("");
  let from = $state("");
  let to = $state("");
  let timed = $state(false);
  let anchor = $state("");
  let month = $state("");
  let cursor = $state("");
  let days = $derived(new Set(daily.filter(d => !agent || agent === "all" || d.agent === agent).map(d => d.day)));
  let earliest = $derived([...days].sort()[0] ?? today);
  let text = $derived(value ? windowLabel(value) : label ?? msg("自选时段"));
  let validTime = $derived(!timed || (from && to && (first !== today || from <= new Date().toTimeString().slice(0, 5))));
  let draft = $derived(first && last && last <= today && validTime
    ? localWindow(first, last, timed ? from : undefined, timed ? to : undefined) : null);
  const weekday = $derived(new Intl.DateTimeFormat(intlLocale(), { weekday: intlLocale().startsWith("zh") ? "narrow" : "short" }));
  const week = $derived(Array.from({ length: 7 }, (_, index) => weekday.format(new Date(2024, 0, 1 + index))));
  let monthTitle = $derived(month && new Date(month + "-01T12:00").toLocaleDateString(intlLocale(),
    { year: "numeric", month: "long" }));
  let grid = $derived.by(() => {
    if (!month) return [];
    const start = month + "-01";
    const offset = (new Date(start).getUTCDay() + 6) % 7;
    const lastDay = shiftDay(nextMonth(), -1);
    const weeks = Math.ceil((offset + Number(lastDay.slice(-2))) / 7);
    return Array.from({ length: weeks * 7 }, (_, n) => shiftDay(start, n - offset));
  });

  function nextMonth() {
    const date = new Date(month + "-01");
    date.setUTCMonth(date.getUTCMonth() + 1);
    return date.toISOString().slice(0, 10);
  }

  function focusDay(day: string) {
    if (!day || day > today || day < "1970-01-01") return;
    cursor = day;
    month = day.slice(0, 7);
  }

  function select(a: string, b: string) {
    first = a;
    last = b;
    timed = false;
    from = "00:00";
    to = "23:59";
    anchor = "";
    focusDay(b);
  }

  function pick(day: string) {
    if (!anchor) {
      first = last = anchor = day;
    } else {
      [first, last] = [anchor, day].sort();
      anchor = "";
    }
    focusDay(day);
  }

  async function move(event: KeyboardEvent, day: string) {
    const delta = new Map([["ArrowLeft", -1], ["ArrowRight", 1], ["ArrowUp", -7], ["ArrowDown", 7]]).get(event.key);
    if (!delta) return;
    event.preventDefault();
    focusDay(shiftDay(day, delta));
    await tick();
    panel.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus();
  }

  function close() {
    panel.hidePopover();
    trigger.focus({ preventScroll: true });
  }

  /** 明细下拉菜单和日历按钮共用同一份草稿，取消不触发查询。 */
  export function open() {
    panel.showPopover();
  }

  function prepare(event: ToggleEvent) {
    if (event.newState !== "open") return;
    select(preset?.start ?? today, preset?.end ?? today);
    if (value) {
      ({ first, last, from, to } = windowFields(value));
      timed = from !== "00:00" || to !== "23:59";
      focusDay(last);
    }
    const rect = trigger.getBoundingClientRect();
    panel.style.right = Math.max(10, Math.min(innerWidth - 354, innerWidth - rect.right)) + "px";
    panel.style.top = Math.max(8, Math.min(rect.bottom + 6, innerHeight - 463)) + "px";
    void tick().then(() => panel.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus({ preventScroll: true }));
  }
</script>

<svelte:window onresize={() => panel?.hidePopover()} />

<button class="trigger" class:compact class:chosen={!!value} bind:this={trigger} aria-haspopup="dialog" aria-controls={id}
  aria-label={msg("自选时段") + (value || label ? " · " + text : "")} title={value ? text : msg("自选时段")}
  type="button" popovertarget={id}>
  <Icon name="calendar" size={15} />
  {#if !compact}<span>{text}</span><Icon name="down" size={13} />{/if}
</button>

<div {id} bind:this={panel} popover="auto" onbeforetoggle={prepare} role="dialog" aria-label={msg("自选时段")} class="calendar">
  {#if month}
    <div class="shortcuts">
      <button onclick={() => select(shiftDay(today, -1), shiftDay(today, -1))}>{msg("昨天")}</button>
      <button onclick={() => select(shiftDay(today, -6), today)}>{msg("近 7 天")}</button>
      <button onclick={() => select(shiftDay(today, -29), today)}>{msg("近 30 天")}</button>
      <button onclick={() => select(earliest, today)}>{msg("全部历史")}</button>
    </div>
    <div class="heading">
      <button aria-label={msg("上个月")} disabled={month === "1970-01"} onclick={() => focusDay(shiftDay(month + "-01", -1))}><Icon name="left" size={15} /></button>
      <strong aria-live="polite">{monthTitle}</strong>
      <button aria-label={msg("下个月")} disabled={month >= today.slice(0, 7)} onclick={() => focusDay(nextMonth())}><Icon name="right" size={15} /></button>
    </div>
    <div class="grid">
      {#each week as d}<span>{d}</span>{/each}
      {#each grid as d (d)}
        <button class:outside={!d.startsWith(month)} class:edge={d === first || d === last}
          class:between={d > first && d < last} class:used={days.has(d)} class:today={d === today}
          tabindex={d === cursor ? 0 : -1} aria-label={d} aria-pressed={d >= first && d <= last}
          disabled={d > today || d < "1970-01-01"} onclick={() => pick(d)} onkeydown={e => move(e, d)}>
          {Number(d.slice(-2))}
        </button>
      {/each}
    </div>
    <div class="fields">
      <input type="date" min="1970-01-01" max={today} aria-label={msg("开始日期")} bind:value={first}
        onchange={() => { anchor = ""; focusDay(first); }} />
      <Icon name="arrow" size={14} />
      <input type="date" min={first || "1970-01-01"} max={today} aria-label={msg("结束日期")} bind:value={last}
        onchange={() => { anchor = ""; focusDay(last); }} />
      {#if timed}
        <input type="time" aria-label={msg("开始时间")} bind:value={from} />
        <Icon name="arrow" size={14} />
        <input type="time" aria-label={msg("结束时间")} bind:value={to} />
      {/if}
    </div>
    <small class:invalid={!draft} aria-live="polite">{!draft ? msg("请检查起止时间") : timed ? msg("包含结束分钟") : msg("点选一天，再点选结束日期可选多天")}</small>
    <div class="actions">
      {#if !daysOnly}<label><input type="checkbox" bind:checked={timed} />{msg("指定时间")}</label>{/if}
      <button onclick={close}>{msg("取消")}</button>
      <button class="apply" disabled={!draft} onclick={() => { if (draft) { onApply(draft); close(); } }}>{msg("应用")}</button>
    </div>
  {/if}
</div>

<style>
  .trigger, .calendar button {
    display: inline-flex; align-items: center; justify-content: center; gap: 7px;
    font: 500 12.5px/1.3 var(--tide-font); font-variant-numeric: tabular-nums;
    color: var(--tide-ink); cursor: var(--cursor-action); background: none;
    border: 0; border-radius: var(--tide-control); height: 28px; padding: 0 8px;
    transition: background var(--t-fast), color var(--t-fast);
  }
  .trigger { min-width: 0; height: 30px; white-space: nowrap; }
  .trigger span { text-overflow: ellipsis; overflow: hidden; }
  .trigger :global(svg) { flex-shrink: 0; color: var(--tide-muted); }
  .trigger.compact { flex: none; width: 30px; padding: 0; background: var(--tide-panel); box-shadow: inset 0 0 0 1px var(--tide-line); }
  .trigger:hover, .calendar button:enabled:hover { background: var(--tide-well); }
  .trigger.chosen, .trigger:has(+ :popover-open) { background: var(--tide-soft); color: var(--tide); }
  .trigger.chosen :global(svg) { color: inherit; }
  .calendar {
    position: fixed; inset: auto; margin: 0; width: 344px; max-height: calc(100vh - 16px);
    color: var(--tide-ink); background: var(--tide-panel); box-shadow: var(--tide-overlay);
    padding: 13px; border: 1px solid var(--tide-line); border-radius: 13px;
    font: 400 12px/1.35 var(--tide-font); text-align: left; scrollbar-width: thin;
  }
  @media (prefers-reduced-motion: no-preference) {
    .calendar:popover-open { animation: menu-enter var(--t-fast) var(--ease-out); }
  }
  .shortcuts, .heading, .actions, .actions label { display: flex; align-items: center; gap: 5px; }
  .shortcuts button { flex: auto; font-size: 12px; padding: 0 5px; background: var(--tide-canvas); color: var(--tide-secondary); }
  .heading { justify-content: space-between; margin: 8px 0 3px; font-size: 13px; }
  .calendar button:disabled { opacity: .32; cursor: default; }
  .calendar button:focus-visible { outline: 2px solid var(--tide); outline-offset: 1px; z-index: 1; }
  .grid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); row-gap: 2px; text-align: center; }
  .grid span { font-size: 11px; color: var(--tide-muted); line-height: 22px; }
  .grid button { position: relative; }
  .grid .outside { color: var(--tide-muted); }
  .grid .today { font-weight: 700; color: var(--tide); }
  .grid .between { border-radius: 3px; background: var(--tide-soft); }
  .grid .used::after { content: ""; position: absolute; bottom: 2px; width: 3px; height: 3px; background: var(--tide); border-radius: 50%; }
  .grid .edge, .actions .apply, .grid .edge:enabled:hover, .actions .apply:enabled:hover { background: var(--tide); color: var(--tide-on); }
  .grid .edge::after { background: currentColor; }
  .grid .edge:focus-visible { outline-color: var(--tide-ink); }
  .fields { display: grid; align-items: center; grid-template-columns: 1fr auto 1fr; gap: 6px; margin-top: 11px; color: var(--tide-muted); }
  .fields input { min-width: 0; width: 100%; height: 29px; padding: 0 7px; background: var(--tide-canvas); border-radius: 6px; color: var(--tide-ink); border: 1px solid var(--tide-line); font: inherit; }
  .fields input:focus-visible { outline: var(--focus-ring); }
  small { display: block; margin-block: 7px 10px; font-size: 11.5px; color: var(--tide-muted); }
  small.invalid { color: var(--tide-danger); }
  .actions { justify-content: flex-end; }
  .actions label { margin-right: auto; cursor: var(--cursor-action); }
  .actions input { margin: 0; accent-color: var(--tide); }
  .actions .apply { padding-inline: 16px; }
</style>
