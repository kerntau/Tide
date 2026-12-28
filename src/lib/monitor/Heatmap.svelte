<script lang="ts">
  import { areaPath, chartScaleMax, smoothPath } from "../components/chartLines.js";
  import { formatAxisTokens } from "../utils/format.js";
  import ChartTooltip from "../components/ChartTooltip.svelte";
  import { windowFields, windowLabel, type TimeWindow } from "../components/timeWindow.js";
  import DateRangePicker from "../components/DateRangePicker.svelte";
  import ToolbarChoice from "../components/ToolbarChoice.svelte";
  import { msg } from "../i18n/desktop.js";
  import { isEnglish, intlLocale } from "../i18n/language.js";
  import AgentFilter from "./AgentFilter.svelte";
  import Mark from "./Mark.svelte";
  import RequestLink from "./RequestLink.svelte";
  import { agentName, fmtInt, fmtCompact, fmtCost, type AgentSnapshot, type Currency, type Snapshot, type RequestWindow } from "./types";
  import { usageCalendar, weekWindow } from "./usageCalendar";

  let { snapshot, agents, currency, selected = $bindable(), period = $bindable(), calendarWindow, setDates, openHistory, openWindow }: {
    snapshot: Snapshot;
    currency: Currency;
    agents: AgentSnapshot[];
    selected: string;
    period: string;
    calendarWindow: TimeWindow | null;
    setDates: (value: TimeWindow | null) => void;
    openHistory: (day: string) => void;
    openWindow: (scope: RequestWindow) => void;
  } = $props();

  const today = $derived(new Date(snapshot.now * 1000).toLocaleDateString("sv-SE"));
  const years = $derived([...new Set([today, ...snapshot.daily.map(d => d.day)].map(d => d.slice(0, 4)))].sort().reverse());
  const bounds = $derived(calendarWindow ? windowFields(calendarWindow) : null);
  const calendar = $derived(usageCalendar(snapshot.daily, selected, period, today, bounds));
  const weeks = $derived(calendar.weeks);
  const days = $derived(bounds ? calendar.cells.filter(d => !d.outside) : []);
  const daily = $derived(days.length > 0 && days.length <= 31);
  const single = $derived(daily && days.length === 1 ? days[0].stats : null);
  const caption = $derived(daily ? msg("每日用量") : msg("每周用量"));
  const series = $derived(daily ? days.map(({ day, stats }) => ({
    start: day, end: day, tokens: stats.tokens, records: stats.records, active: Number(stats.tokens > 0),
  })) : weeks);
  const annual = $derived(weeks.length > 26);
  const weekdays = $derived(isEnglish() ? ["Mon", "Wed", "Fri", "Sun"] : ["周一", "周三", "周五", "周日"]);
  const monthFormat = $derived(new Intl.DateTimeFormat(intlLocale(), { month: "short", timeZone: "UTC" }));
  const dates = $derived(new Intl.DateTimeFormat(intlLocale(), { month: "short", day: "numeric", timeZone: "UTC" }));
  const ticks = $derived(new Intl.DateTimeFormat(intlLocale(), { month: "numeric", day: "numeric", timeZone: "UTC" }));
  const maximum = $derived(Math.max(...series.map(week => week.tokens)));
  const scale = $derived(chartScaleMax(maximum, true));
  const lastIndex = $derived(series.findLastIndex(week => !!week.end));
  const firstTab = $derived(calendar.peakDay || series[lastIndex]?.end);
  const points = $derived(series.slice(0, lastIndex + 1).map((week, index) => ({
    x: (index + 0.5) / series.length * 1000,
    y: 100 - week.tokens / scale * 94,
  })));
  type Target = { week: number; cell?: number };
  let pointer = $state<Target | null>(null);
  let keyboard = $state<Target | null>(null);
  let tip: ChartTooltip;
  let plot = $state<HTMLDivElement>();
  const tickStep = $derived(Math.max(1, Math.ceil(series.length / (annual ? 7 : 6))));
  const focus = $derived(pointer ?? keyboard);
  const cell = $derived(focus && daily ? days[focus.week] : focus?.cell == null ? null : calendar.cells[focus.cell]);
  const week = $derived(focus && series[focus.week]);

  function dateRange(start: string, end: string) {
    return dates.formatRange(Date.parse(start), Date.parse(end));
  }

  function hover(week: number, cell?: number) {
    if (pointer?.week !== week || pointer.cell !== cell) pointer = { week, cell };
  }

  function showFocus(event: FocusEvent, target: Target) {
    const button = event.currentTarget as HTMLElement;
    if (!button.matches(":focus-visible")) return;
    pointer = null;
    keyboard = target;
    const box = button.closest(".body")!.getBoundingClientRect();
    const rect = button.getBoundingClientRect();
    tip.aim((rect.x + rect.width / 2 - box.x) / box.width);
  }

  function move(event: KeyboardEvent, index: number, day: boolean) {
    const delta = event.key === "ArrowRight" ? (day ? 7 : 1) : event.key === "ArrowLeft" ? (day ? -7 : -1)
      : day && event.key === "ArrowUp" ? -1 : day && event.key === "ArrowDown" ? 1 : 0;
    if (!delta) return;
    event.preventDefault();
    const parent = (event.currentTarget as HTMLElement).parentElement;
    parent?.querySelector<HTMLButtonElement>('button[data-index="' + (index + delta) + '"]')?.focus({ preventScroll: true });
  }
</script>

<section class="panel heatmap" class:daily class:annual class:half={weeks.length > 13 && !annual} class:wide={weeks.length > 54}
  style:--weeks={weeks.length} aria-label={msg("用量热力图")}>
  <div class="panel-head">
    <div class="heading">
      <h2>{msg("用量趋势")}</h2>
      {#if lastIndex >= 0 && !calendarWindow}<span>{dateRange(weeks[0].start, series[lastIndex].end)}</span>{/if}
    </div>
    <div class="filters">
      <AgentFilter id="history-agent" {agents} bind:value={selected} />
      <ToolbarChoice id="history-period" filter="period" title={msg("热力图时间范围")} value={calendarWindow ? "custom" : period}
        options={[
          ...(calendarWindow ? [{ id: "custom", label: windowLabel(calendarWindow) }] : []),
          { id: "recent", label: msg("近 13 周") }, { id: "half", label: msg("近 26 周") },
          ...years.map(id => ({ id, label: msg("{0} 年", id) })),
        ]}
        onSelect={next => { if (calendarWindow) setDates(null); period = next; }} />
      <DateRangePicker daysOnly compact {today} daily={snapshot.daily} agent={selected} value={calendarWindow} onApply={setDates} />
      <RequestLink text={calendarWindow ? msg("查看请求") : msg("全部历史")} scope={selected ? agentName(selected) : msg("全部 Agent")}
        onclick={() => calendarWindow ? openWindow({ since: calendarWindow[0], until: calendarWindow[1], agent: selected, bucket: "custom" }) : openHistory("")} />
    </div>
  </div>
  <div class="body">
    <div class="overview">
      <div class="stats">
        <div><span>{msg("Token 总量")}</span><strong title={fmtInt(calendar.total) + msg(" Token")}>{fmtCompact(calendar.total)}</strong></div>
        {#if single}
          <div><span>{msg("记录数")}</span><strong>{fmtInt(single.records)}</strong></div>
          <div><span>{msg("估算费用")}</span><strong>{single.cost == null ? "—" : fmtCost(single.cost, currency)}</strong></div>
        {:else}
          <div><span>{msg("活跃天数")}</span><strong>{calendar.active}</strong></div>
          <div><span>{msg("活跃日均")}</span><strong>{calendar.active ? fmtCompact(calendar.total / calendar.active) : "—"}</strong></div>
        {/if}
      </div>
      {#if !single}
        <div class="trend">
          <div class="caption">{caption}</div>
          {#if maximum && lastIndex >= 0}
            <div class="plot" style:--buckets={series.length} bind:this={plot} role="group" aria-label={caption} onpointerleave={() => pointer = null}>
              <div class="axis" aria-hidden="true">
                <span>{formatAxisTokens(scale)}</span><span>{formatAxisTokens(scale / 2)}</span><span>0</span>
              </div>
              <svg viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true">
                <defs><linearGradient id="weekly-wash" x1="0" y1="0" x2="0" y2="1">
                  <stop stop-color="currentColor" stop-opacity=".21" />
                  <stop offset="1" stop-color="currentColor" stop-opacity=".015" />
                </linearGradient></defs>
                <path d={areaPath(points, 100)} fill="url(#weekly-wash)" />
                <path d={smoothPath(points)} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" vector-effect="non-scaling-stroke" />
              </svg>
              {#each series as w, i}
                {#if w.end}
                  <button class="week" class:chosen={focus?.week === i} class:latest={i === lastIndex}
                    data-index={i} style:--point={points[i].y + "%"} aria-disabled={!w.records}
                    tabindex={i === lastIndex ? 0 : -1}
                    aria-label={dateRange(w.start, w.end) + " · " + fmtInt(w.tokens) + msg(" Token")}
                    onpointermove={() => hover(i)}
                    onfocus={event => showFocus(event, { week: i })} onblur={() => keyboard = null}
                    onkeydown={event => move(event, i, false)}
                    onclick={() => w.records && (daily ? openHistory(w.start) : openWindow(weekWindow(w, selected)))}>
                    <i></i>
                    {#if daily}<span class={"band level-" + days[i].level}></span>{/if}
                  </button>
                  {#if i % tickStep === 0}
                    <span class="tick" class:alternate={i % (tickStep * 2) !== 0}
                      style:--tick={points[i].x / 10 + "%"}>{ticks.format(Date.parse(w.start))}</span>
                  {/if}
                {/if}
              {/each}
            </div>
          {:else}
            <div class="no-data">{snapshot.backfill.done ? msg("此范围内暂无用量") : msg("正在读取历史用量…")}</div>
          {/if}
        </div>
      {/if}
    </div>

    {#if !daily}
      <div class="calendar">
        <div class="grid" onpointerleave={() => pointer = null} role="group" aria-label={msg("用量热力图")}>
          {#each calendar.months as month}
            <span class="month" style:grid-column={month.column + 2 + " / span 2"}>{monthFormat.format(month.stamp)}</span>
          {/each}
          {#each weekdays as weekday, i}
            <span class="weekday" style:grid-row={i * 2 + 2}>{weekday}</span>
          {/each}
          {#each calendar.cells as d, i (d.day)}
            {#if d.outside}
              <span class="cell outside" onpointermove={() => pointer = null} aria-hidden="true"></span>
            {:else}
              <button class={"cell level-" + d.level} class:related={focus?.week === d.column && focus.cell == null}
                data-day={d.day} data-index={i} tabindex={d.day === firstTab ? 0 : -1}
                aria-disabled={!d.stats.records}
                aria-label={d.day + " · " + fmtInt(d.stats.tokens) + msg(" Token") + " · " + msg("{0} 条记录", fmtInt(d.stats.records))}
                onpointermove={() => d.stats.records ? hover(d.column, i) : pointer = null}
                onfocus={event => showFocus(event, { week: d.column, cell: i })} onblur={() => keyboard = null}
                onkeydown={event => move(event, i, true)}
                onclick={() => d.stats.records && openHistory(d.day)}></button>
            {/if}
          {/each}
        </div>
        <footer>
          {#if calendar.peakDay}
            <button class="peak" title={msg("单日峰值") + " · " + calendar.peakDay + " · " + msg("查看请求")}
              onclick={() => openHistory(calendar.peakDay)}>
              {msg("峰值")} · {dates.format(Date.parse(calendar.peakDay))} <b>{fmtCompact(calendar.peak)}</b>
            </button>
          {/if}
          <div class="legend">{msg("少")}{#each [0, 1, 2, 3, 4, 5] as i}<i class={"level-" + i}></i>{/each}{msg("多")}</div>
        </footer>
      </div>
    {/if}
    <ChartTooltip bind:this={tip} width={222} {plot} marker={cell && !daily ? points[cell.column]?.x / 1000 : undefined}>
      {#if week && (cell || week.records || keyboard)}
        {@const stats = cell?.stats ?? week}
        <div class="tip">
          <b>{cell ? cell.day : dateRange(week.start, week.end)}</b>
          <strong>{fmtInt(stats.tokens)}{msg(" Token")}</strong>
          <span>{msg("{0} 条记录", fmtInt(stats.records))} · {cell ? msg("{0} 个会话", cell.stats.sessions) : msg("活跃 {0} 天", week.active)}</span>
          {#if cell?.stats.cost != null}<span>{msg("估算费用")} <b>{fmtCost(cell.stats.cost, currency)}</b></span>{/if}
          {#if !selected && cell?.stats.lead}
            <span>{cell.stats.sources > 1 ? msg("用量最高") : msg("Agent")} <b><Mark id={cell.stats.lead} size={14} />{agentName(cell.stats.lead)}</b></span>
          {/if}
          {#if stats.records}<RequestLink />{/if}
        </div>
      {/if}
    </ChartTooltip>
  </div>
</section>

<style>
  .heatmap {
    --zero: var(--tide-well);
    --side: clamp(15px, 1.75cqw, 21px);
    --space: clamp(3px, .4cqw, 5px);
    --gutter: clamp(16px, 2.5cqw, 36px);
  }
  .heatmap.half { --side: clamp(10px, 1.44cqw, 18px); --space: clamp(2px, .3cqw, 4px); }
  .heatmap.annual { --side: clamp(14px, 1.03cqw, 20px); --space: clamp(2px, .21cqw, 4px); }
  footer, .legend, .tip span, .tip b, .peak { display: flex; align-items: center; }
  .stats span, .caption, .grid, .no-data, footer { color: var(--muted); font-size: 12px; }
  .body {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    padding: 6px calc(var(--pad) + 4px) var(--pad);
    gap: var(--gutter);
  }
  .overview { min-width: 0; display: grid; grid-template-rows: auto 1fr; gap: 15px; }
  .stats { display: grid; grid-template-columns: repeat(3, 1fr); }
  .stats > div { padding-inline: 3px; white-space: nowrap; }
  .stats > div + div { padding-left: clamp(12px, 2cqw, 32px); border-left: var(--hairline); }
  .stats strong {
    display: block; color: var(--ink); font-size: var(--number); font-weight: 600;
    line-height: 1.22; letter-spacing: -.025em; margin-top: 3px;
  }
  .trend { display: flex; flex-direction: column; min-width: 0; }
  .caption { margin: 0 0 7px 3px; }
  .no-data { margin: auto; }
  .plot {
    color: var(--tide);
    display: grid;
    flex: auto;
    grid-template-columns: repeat(var(--buckets), minmax(0, 1fr));
    position: relative;
    min-height: 54px;
    margin: 0 10px 23px 58px;
    border-bottom: var(--hairline);
  }
  .plot::before, .plot::after {
    content: ""; position: absolute; top: 6%; width: 100%; border-top: 1px dashed var(--line);
  }
  .plot::after { top: 53%; }
  .axis {
    position: absolute; inset: 6% calc(100% + 9px) 0 auto;
    display: flex; flex-direction: column; justify-content: space-between;
    line-height: 0; text-align: right; color: var(--muted); font-size: 11px; white-space: nowrap;
  }
  .plot svg { position: absolute; width: 100%; height: 100%; overflow: visible; z-index: 1; pointer-events: none; }
  .week { display: block; position: relative; min-width: 0; color: inherit; border-radius: 5px; z-index: 1; }
  .week.chosen { background: color-mix(in srgb, var(--tide) 8%, transparent); }
  .week i {
    position: absolute; top: var(--point); left: 50%; width: 7px; height: 7px; border-radius: 50%;
    transform: translate(-50%, -50%); background: var(--tide); border: 1.5px solid var(--paper);
    opacity: 0; transition: opacity var(--t-fast), box-shadow var(--t-fast);
  }
  .week.chosen i, .week.latest i { opacity: 1; box-shadow: 0 0 0 3px color-mix(in srgb, var(--tide) 16%, transparent); }
  .tick {
    position: absolute; top: calc(100% + 7px); left: clamp(15px, var(--tick), 100% - 15px); transform: translateX(-50%);
    color: var(--muted); white-space: nowrap; font-size: 11px;
  }
  .calendar {
    display: flex; flex-direction: column; justify-content: space-between; gap: 11px;
    border-left: var(--hairline); padding-left: var(--gutter);
  }
  .grid {
    display: grid;
    grid-auto-flow: column;
    grid-template-columns: 28px repeat(var(--weeks), var(--side));
    grid-template-rows: 17px repeat(7, var(--side));
    gap: var(--space);
    align-items: center;
    font-size: 11px;
  }
  .grid::before, .grid::after { content: ""; }
  .grid::before { grid-area: 1 / 1 / 2 / -1; }
  .grid::after { grid-area: 2 / 1 / -1 / 2; }
  .month { grid-row: 1; white-space: nowrap; }
  .weekday { grid-column: 1; }
  .cell, .legend i { display: block; width: 100%; aspect-ratio: 1; border-radius: min(4px, 20%); }
  .level-0 { background: var(--zero); }
  .level-1 { background: color-mix(in srgb, var(--tide) 21%, var(--zero)); }
  .level-2 { background: color-mix(in srgb, var(--tide) 39%, var(--zero)); }
  .level-3 { background: color-mix(in srgb, var(--tide) 59%, var(--zero)); }
  .level-4 { background: color-mix(in srgb, var(--tide) 79%, var(--zero)); }
  .level-5 { background: var(--tide); }
  .outside { box-shadow: inset 0 0 0 1px var(--line); opacity: .55; }
  .cell.related { box-shadow: 0 0 0 1px color-mix(in srgb, var(--tide) 45%, var(--paper)); }
  .cell[aria-disabled="false"]:hover, .cell:focus-visible, .week:focus-visible { outline: 1.5px solid var(--tide); outline-offset: 1px; }
  button[aria-disabled="true"] { cursor: default; }
  footer { justify-content: space-between; gap: 8px; font-size: 11px; }
  .peak { gap: 6px; font-size: 12px; }
  .peak b { font-weight: 600; color: var(--ink); }
  .peak:hover, .peak:hover b { color: var(--tide); }
  .legend { gap: 3px; margin-left: auto; }
  .legend i { width: 10px; border-radius: 2px; }
  .legend i:first-child { margin-left: 3px; }
  .legend i:last-child { margin-right: 3px; }
  .tip { display: grid; gap: 4px; }
  .tip span { justify-content: space-between; }
  .tip b, .tip strong { color: var(--ink); font-weight: 600; gap: 5px; }
  .tip strong { font-size: 14px; }
  .tip :global(.requests-link) { justify-self: end; margin-bottom: -4px; padding: 0; }
  .heatmap .panel-head { flex-wrap: wrap; }
  .heatmap .filters { flex-wrap: wrap; }
  .wide .body { grid-template-columns: minmax(0, 1fr); overflow-x: auto; }
  .wide .overview, .wide .calendar { min-width: calc(var(--weeks) * 15px + 48px); }
  .wide .calendar { border: 0; padding: 0; }
  .wide .calendar .grid { grid-template-columns: 28px repeat(var(--weeks), 1fr); grid-template-rows: 17px repeat(7, auto); }
  .daily .body { grid-template-columns: minmax(0, 1fr); }
  .daily .overview { grid-template-rows: auto; }
  .daily .plot { min-height: clamp(72px, 9cqw, 114px); margin-bottom: 32px; }
  .daily .tick { top: calc(100% + 14px); }
  .band { position: absolute; inset: calc(100% + 4px) 2px auto; height: 6px; border-radius: 2px; }
  .annual .plot, .half .plot { margin-right: 15px; }
  @container monitor (max-width: 1459px) {
    .heatmap.annual { --space: clamp(2px, .28cqw, 5px); }
    .annual .body { grid-template-columns: minmax(0, 1fr); gap: 12px; }
    .annual .overview { grid-template: auto / minmax(330px, 42%) 1fr; align-items: center; }
    .annual .calendar { border: 0; padding: 0; gap: 8px; }
    .annual .grid {
      grid-template-columns: 28px repeat(var(--weeks), 1fr);
      grid-template-rows: 17px repeat(7, auto);
    }
  }
  @container monitor (max-width: 920px) {
    .annual .tick.alternate, .half .tick.alternate { display: none; }
    .annual .axis, .half .axis { display: none; }
    .annual .plot, .half .plot { margin-left: 14px; }
    .stats strong { font-size: 17px; }
    .stats > div + div { padding-left: 10px; }
    .stats span { font-size: 11.5px; }
    .legend i { width: 8px; }
    .peak { font-size: 11px; }
    .annual .overview { grid-template-columns: 290px 1fr; }
    .half .calendar { justify-content: center; gap: 13px; }
  }
  @container monitor (max-width: 730px) {
    .heatmap .heading span { display: none; }
    .body { padding-inline: var(--pad); }
    .heatmap { --gutter: 12px; }
    .overview { gap: 11px; }
    .half .stats strong { font-size: 15px; }
  }
  @media (max-height: 700px) {
    .heatmap { --side: 15px; --space: 3px; }
    .overview { gap: 10px; }
    .calendar { gap: 7px; }
    .body { padding-block: 3px 10px; }
    .annual .body { gap: 5px; }
    .annual .plot { min-height: 37px; }
  }
</style>
