<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { agentName, fmtInt, fmtCompact, fmtCost, totalTokens, type AgentSnapshot, type Currency, type Snapshot } from "./types";
  import { isEnglish, intlLocale } from "../i18n/language.js";
  import Mark from "./Mark.svelte";
  import ChartTooltip from "../components/ChartTooltip.svelte";

  let { snapshot, agents, currency, selected = $bindable(), period = $bindable(), openHistory }: {
    snapshot: Snapshot;
    currency: Currency;
    agents: AgentSnapshot[];
    selected: string;
    period: string;
    openHistory: (day: string) => void;
  } = $props();

  type Day = {
    tokens: number; records: number; sessions: number;
    cost: number | null; lead: string; max: number; sources: number;
  };
  const blank: Day = { tokens: 0, records: 0, sessions: 0, cost: null, lead: "", max: 0, sources: 0 };
  const weekdays = $derived(isEnglish()
    ? ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] : ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]);
  const monthFormat = $derived(new Intl.DateTimeFormat(intlLocale(), { month: "short", timeZone: "UTC" }));
  const dayMs = 86400000;
  let hovered = $state("");
  let keyboardDay = $state("");
  let weeks = $derived(period === "recent" ? 13 : period === "half" ? 26 : 0);
  let periodName = $derived(weeks ? msg("近 {0} 周", weeks) : msg("{0} 年", period));
  let today = $derived(new Date(snapshot.now * 1000).toLocaleDateString("sv-SE"));
  let years = $derived([...new Set([today, ...snapshot.daily.map(d => d.day)].map(d => d.slice(0, 4)))].sort().reverse());
  let days = $derived.by(() => {
    const result = new Map<string, Day>();
    for (const row of snapshot.daily) {
      if (selected && selected !== row.agent) continue;
      const day = result.get(row.day) ?? { ...blank };
      const tokens = totalTokens(row.usage);
      day.tokens += tokens;
      day.sources++;
      if (tokens > day.max) {
        day.lead = row.agent;
        day.max = tokens;
      }
      if (row.usage.cost != null) day.cost = (day.cost ?? 0) + row.usage.cost;
      day.records += row.usage.messages;
      day.sessions += row.sessions;
      result.set(row.day, day);
    }
    return result;
  });

  // 输入是本地日历日期。用 UTC 日期做整数日运算，避开夏令时切换产生的 23 或 25 小时日。
  let calendar = $derived.by(() => {
    const recent = weeks > 0;
    const end = recent ? Date.parse(today) : Date.UTC(Number(period), 11, 31);
    const first = recent ? end - (weeks - 1) * 7 * dayMs : Date.UTC(Number(period), 0, 1);
    const start = first - ((new Date(first).getUTCDay() + 6) % 7) * dayMs;
    const cells: { day: string; week: number; row: number; outside: boolean; }[] = [];
    const months = [];
    const columns = Math.floor((end - start) / (7 * dayMs)) + 1;
    for (let stamp = start; stamp <= end; stamp += dayMs) {
      const day = new Date(stamp).toISOString().slice(0, 10);
      const index = cells.length;
      const week = Math.floor(index / 7) + 1;
      const outside = (!recent && stamp < first) || day > today;
      if ((day.endsWith("-01") || (recent && !index)) && week < columns) {
        if (months.length && week - months[months.length - 1].week < 2) months.pop();
        months.push({ week, label: monthFormat.format(stamp) });
      }
      cells.push({ day, week, row: index % 7 + 2, outside });
    }
    return { cells, months, weeks: columns };
  });
  let active = $derived(calendar.cells.filter(cell => !cell.outside && days.has(cell.day)));
  let periodTotal = $derived(active.reduce((sum, cell) => sum + days.get(cell.day)!.tokens, 0));
  let sorted = $derived(active.map(cell => days.get(cell.day)!.tokens).sort((a, b) => a - b));
  let peak = $derived(sorted.at(-1) ?? 0);
  let peakDay = $derived(active.find(cell => days.get(cell.day)?.tokens === peak)?.day ?? "");
  let focusDay = $derived(hovered || keyboardDay || peakDay);
  let firstTab = $derived(peakDay || active.at(-1)?.day);
  let focus = $derived(days.get(focusDay) ?? blank);

  function level(day: string) {
    const value = days.get(day)?.tokens;
    if (!value) return 0;
    if (value === peak) return 5;
    return 1 + [1, 2, 3, 4].filter(i => value > sorted[Math.floor(i * sorted.length / 5)]).length;
  }

  function description(day: string) {
    const stats = days.get(day) ?? blank;
    return day + " · " + fmtInt(stats.tokens) + msg(" Token") + " · " + msg("{0} 个会话", stats.sessions) + " · " + msg("{0} 条记录", fmtInt(stats.records));
  }

  function move(event: KeyboardEvent, index: number) {
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, ArrowRight: 7, ArrowLeft: -7 };
    const step = steps[event.key];
    if (!step) return;
    event.preventDefault();
    const cell = calendar.cells[index + step];
    if (!cell || cell.outside) return;
    hovered = "";
    (event.currentTarget as HTMLElement).parentElement
      ?.querySelector<HTMLButtonElement>('[data-day="' + cell.day + '"]')?.focus();
  }
</script>

<section class="panel heatmap" data-agent={selected} aria-label={msg("用量热力图")}>
  <div class="panel-head">
    <h2>{msg("用量热力图")}</h2>
    <div class="filters">
      <select bind:value={selected} aria-label={msg("按 Agent 筛选用量")} onchange={() => { hovered = ""; keyboardDay = ""; }}>
        <option value="">{msg("全部 Agent")}</option>
        {#each agents as agent}<option value={agent.id}>{agent.name}</option>{/each}
      </select>
      <select bind:value={period} aria-label={msg("热力图时间范围")} onchange={() => { hovered = ""; keyboardDay = ""; }}>
        <option value="recent">{msg("近 13 周")}</option>
        <option value="half">{msg("近 26 周")}</option>
        {#each years as year}<option value={year}>{msg("{0} 年", year)}</option>{/each}
      </select>
      <button class="session-link" onclick={() => openHistory('')}>{msg("全部历史 →")}</button>
    </div>
  </div>
  <div class="body">
    <div class="stats">
      <span>{msg("{0}用量", periodName)}</span>
      <strong>{fmtCompact(periodTotal)}</strong>
      <small>{fmtInt(periodTotal)}{msg(" Token")}</small>
      <dl>
        <dt>{msg("活跃天数")}</dt><dd>{msg("{0} 天", active.length)}</dd>
        <dt>{msg("活跃日均")}</dt><dd>{active.length ? fmtCompact(periodTotal / active.length) : "—"}</dd>
        <dt>{msg("单日峰值")}</dt><dd title={peakDay ? peakDay + ' · ' + fmtInt(peak) + msg(" Token") : undefined}>{peakDay ? fmtCompact(peak) : "—"}</dd>
      </dl>
    </div>
    <div class="chart">
      <div class="viewport">
        <div class="grid" style:--weeks={calendar.weeks}>
          {#each calendar.months as month}
            <span class="month" style:grid-column={month.week + 1 + " / span 2"} style:grid-row="1">{month.label}</span>
          {/each}
          {#each weekdays as weekday, i}
            <span class="weekday" style:grid-row={i + 2}>{weekday}</span>
          {/each}
          {#each calendar.cells as cell, index (cell.day)}
            {#if !cell.outside}
              <button class={['cell', 'l' + level(cell.day), { current: cell.day === focusDay && focus.records }]}
                style:grid-row={cell.row} style:grid-column={cell.week + 1}
                data-day={cell.day} aria-label={description(cell.day)}
                aria-disabled={!days.has(cell.day)} tabindex={cell.day === firstTab ? 0 : -1}
                onpointerenter={() => hovered = cell.day} onpointerleave={() => hovered = ""}
                onfocus={() => keyboardDay = cell.day} onblur={() => keyboardDay = ""}
                onkeydown={event => move(event, index)}
                onclick={() => days.has(cell.day) && openHistory(cell.day)}></button>
            {/if}
          {/each}
        </div>
      </div>
      <ChartTooltip width={204}>
        {#if hovered && focus.records}
          <div class="tip">
            <b>{hovered}</b><strong>{fmtCompact(focus.tokens)}{msg(" Token")}</strong>
            <span>{msg("{0} 条记录", fmtInt(focus.records))} · {msg("{0} 个会话", focus.sessions)}</span>
            {#if focus.cost != null}<span>{msg("估算费用")} <b>{fmtCost(focus.cost, currency)}</b></span>{/if}
            {#if !selected && focus.lead}
              <span>{focus.sources > 1 ? msg("用量最高") : msg("Agent")} <b class="lead"><Mark id={focus.lead} size={14} />{agentName(focus.lead)}</b></span>
            {/if}
          </div>
        {/if}
      </ChartTooltip>
      <footer>
        {#if focusDay}
          <button class="detail" disabled={!focus.records} onclick={() => openHistory(focusDay)}>
            <b>{focusDay === peakDay ? msg("峰值日 · ") : ''}{focusDay}</b>　{fmtInt(focus.tokens)}{msg(" Token")} · {msg("{0} 个会话", focus.sessions)} · {msg("{0} 条记录", fmtInt(focus.records))}{focus.records ? ' →' : ''}
          </button>
        {:else}<span>{snapshot.backfill.done ? msg("此范围内暂无用量") : msg("正在读取历史用量…")}</span>{/if}
        <div class="legend">{msg("少")} {#each [0, 1, 2, 3, 4, 5] as i}<i class={'l' + i}></i>{/each} {msg("多")}</div>
      </footer>
    </div>
  </div>
</section>

<style>
  .heatmap { --accent: var(--agent-color, var(--tide)) }
  .heatmap { font-size: 13px; color: var(--secondary) }
  .panel-head { color: var(--ink); padding-bottom: 6px }
  .session-link { margin-left: 8px }
  .body {
    display: grid;
    grid-template-columns: clamp(185px, 18cqw, 245px) minmax(0, 1fr);
    padding: 4px var(--pad) 12px;
    gap: var(--pad);
  }
  .stats { border-right: var(--hairline); padding: 4px var(--pad) 0 0 }
  strong { display: block; font-size: clamp(21px, 1.65vw, 26px); font-weight: 600; letter-spacing: -.04em; color: var(--ink); margin-top: 3px }
  small, .legend, .grid { color: var(--muted); font-size: 12px }
  dl { display: grid; grid-template-columns: 1fr auto; gap: 6px; margin: 12px 0 0 }
  dd { text-align: right; margin: 0; font-weight: 600; color: var(--ink) }
  .chart { min-width: 0; position: relative; }
  .tip { display: grid; gap: 3px; }
  .tip span { display: flex; justify-content: space-between; }
  .tip .lead { display: inline-flex; gap: 5px; align-items: center; }
  .tip strong { font-size: 17px; margin: 0; letter-spacing: -.02em; }
  .viewport { overflow-x: auto; padding: 3px; scrollbar-width: thin }
  .grid {
    display: grid;
    grid-template-columns: 29px repeat(var(--weeks), minmax(8px, 1fr));
    grid-template-rows: 18px repeat(7, clamp(14px, 1.45cqw, 19px));
    gap: clamp(3px, .3cqw, 5px);
  }
  .month { white-space: nowrap }
  .weekday { grid-column: 1; align-self: center; font-size: 11px }
  .cell, i { border-radius: 3px }
  .cell { transition: outline-color 90ms ease; }
  .cell:enabled { min-width: 0; min-height: 0; }
  .cell[aria-disabled=true] { cursor: default }
  .cell.current, .cell:focus-visible { outline: 1.5px solid var(--ink); outline-offset: 1px }
  .cell[aria-disabled=true]:hover { outline: 1px solid var(--muted) }
  .l0 { background: var(--soft) }
  .l1 { background: color-mix(in srgb, var(--accent) 22%, var(--paper)) }
  .l2 { background: color-mix(in srgb, var(--accent) 43%, var(--paper)) }
  .l3 { background: color-mix(in srgb, var(--accent) 66%, var(--paper)) }
  .l4 { background: var(--accent) }
  .l5 { background: color-mix(in srgb, var(--accent) 64%, var(--ink)) }
  footer, .legend { display: flex; align-items: center; gap: 5px }
  footer { flex-wrap: wrap; padding: 8px 3px 0; font-size: 12px }
  .legend { margin-left: auto }
  i { width: 12px; height: 12px; border-radius: 3px }
  b { color: var(--ink) }
  .detail:enabled:hover { color: var(--accent) }
  @container monitor (max-width: 900px) {
    .body { grid-template-columns: minmax(0, 1fr); gap: 8px }
    .stats { border: 0; padding: 0; display: flex; gap: 10px; align-items: center; flex-wrap: wrap }
    .stats small { display: none; }
    dl { display: flex; margin: 0 0 0 auto; flex-wrap: wrap }
    dd { margin-right: 8px }
  }
</style>
