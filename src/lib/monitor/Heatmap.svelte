<script lang="ts">
  import { fmtInt, totalTokens, type AgentSnapshot, type Snapshot } from "./types";
  import { formatChineseNumber } from "./requestLog";

  let { snapshot, agents, selected = $bindable(), period = $bindable(), openHistory }: {
    snapshot: Snapshot;
    agents: AgentSnapshot[];
    selected: string;
    period: string;
    openHistory: (day: string) => void;
  } = $props();

  type Day = { tokens: number; records: number; sessions: number; };
  const blank: Day = { tokens: 0, records: 0, sessions: 0 };
  const weekdays = ["一", "二", "三", "四", "五", "六", "日"];
  const dayMs = 86400000;
  let hovered = $state("");
  let today = $derived(new Date(snapshot.now * 1000).toLocaleDateString("sv-SE"));
  let years = $derived([...new Set([today, ...snapshot.daily.map(d => d.day)].map(d => d.slice(0, 4)))].sort().reverse());
  let days = $derived.by(() => {
    const result = new Map<string, Day>();
    for (const row of snapshot.daily) {
      if (selected && selected !== row.agent) continue;
      const day = result.get(row.day) ?? { ...blank };
      day.tokens += totalTokens(row.usage);
      day.records += row.usage.messages;
      day.sessions += row.sessions;
      result.set(row.day, day);
    }
    return result;
  });
  let all = $derived([...days.values()].reduce((sum, day) => sum + day.tokens, 0));

  // 输入是本地日历日期。用 UTC 日期做整数日运算，避开夏令时切换产生的 23 或 25 小时日。
  let calendar = $derived.by(() => {
    const recent = period === "recent";
    const end = recent ? Date.parse(today) : Date.UTC(Number(period), 11, 31);
    const first = recent ? end - 25 * 7 * dayMs : Date.UTC(Number(period), 0, 1);
    const start = first - ((new Date(first).getUTCDay() + 6) % 7) * dayMs;
    const cells: { day: string; week: number; row: number; outside: boolean; }[] = [];
    const months = [];
    const weeks = Math.floor((end - start) / (7 * dayMs)) + 1;
    for (let stamp = start; stamp <= end; stamp += dayMs) {
      const day = new Date(stamp).toISOString().slice(0, 10);
      const index = cells.length;
      const week = Math.floor(index / 7) + 1;
      const outside = (!recent && stamp < first) || day > today;
      if ((day.endsWith("-01") || (recent && !index)) && week < weeks) {
        if (months.length && week - months[months.length - 1].week < 2) months.pop();
        months.push({ week, label: Number(day.slice(5, 7)) + "月" });
      }
      cells.push({ day, week, row: index % 7 + 2, outside });
    }
    return { cells, months, weeks };
  });
  let active = $derived(calendar.cells.filter(cell => !cell.outside && days.has(cell.day)));
  let periodTotal = $derived(active.reduce((sum, cell) => sum + days.get(cell.day)!.tokens, 0));
  let sorted = $derived(active.map(cell => days.get(cell.day)!.tokens).sort((a, b) => a - b));
  let peak = $derived(sorted.at(-1) ?? 0);
  let peakDay = $derived(active.find(cell => days.get(cell.day)?.tokens === peak)?.day ?? "");
  let focusDay = $derived(hovered || peakDay);
  let focus = $derived(days.get(focusDay) ?? blank);

  function level(day: string) {
    const value = days.get(day)?.tokens;
    if (!value) return 0;
    if (value === peak) return 5;
    return 1 + [1, 2, 3, 4].filter(i => value > sorted[Math.floor(i * sorted.length / 5)]).length;
  }

  function description(day: string) {
    const stats = days.get(day) ?? blank;
    return day + " · " + fmtInt(stats.tokens) + " Token · " + stats.sessions + " 个会话 · " + fmtInt(stats.records) + " 条用量记录";
  }
</script>

<section class="panel heatmap" data-agent={selected} aria-label="用量热力图">
  <div class="panel-head">
    <h2>用量热力图</h2>
    <div class="filters">
      <select bind:value={selected} aria-label="按 Agent 筛选用量" onchange={() => hovered = ''}>
        <option value="">全部 Agent</option>
        {#each agents as agent}<option value={agent.id}>{agent.name}</option>{/each}
      </select>
      <select bind:value={period} aria-label="热力图时间范围" onchange={() => hovered = ''}>
        <option value="recent">近 26 周</option>
        {#each years as year}<option value={year}>{year} 年</option>{/each}
      </select>
      <button class="session-link" onclick={() => openHistory('')}>全部历史 →</button>
    </div>
  </div>
  <div class="body">
    <div class="stats">
      <span>累计 Token</span>
      <strong>{formatChineseNumber(all, { decimals: 2 })}</strong>
      <small>{fmtInt(all)} Token</small>
      <dl>
        <dt>{period === 'recent' ? '近 26 周' : period + ' 年'}</dt>
        <dd title={fmtInt(periodTotal) + ' Token'}>{formatChineseNumber(periodTotal, { decimals: 2 })}</dd>
        <dt>活跃天数</dt><dd>{active.length} 天</dd>
        <dt>单日峰值</dt><dd title={peakDay + ' · ' + fmtInt(peak) + ' Token'}>{formatChineseNumber(peak, { decimals: 2 })}</dd>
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
          {#each calendar.cells as cell (cell.day)}
            {#if !cell.outside}
              <button class={['cell', 'l' + level(cell.day), { current: cell.day === focusDay && focus.records }]}
                style:grid-row={cell.row} style:grid-column={cell.week + 1}
                aria-label={description(cell.day)} aria-disabled={!days.has(cell.day)} tabindex={days.has(cell.day) ? 0 : -1}
                onmouseenter={() => hovered = cell.day} onmouseleave={() => hovered = ''}
                onfocus={() => hovered = cell.day} onblur={() => hovered = ''}
                onclick={() => days.has(cell.day) && openHistory(cell.day)}></button>
            {/if}
          {/each}
        </div>
      </div>
      <footer>
        {#if focusDay}
          <button class="detail" disabled={!focus.records} onclick={() => openHistory(focusDay)}>
            <b>{focusDay === peakDay ? '峰值日 · ' : ''}{focusDay}</b>　{fmtInt(focus.tokens)} Token · {focus.sessions} 个会话 · {fmtInt(focus.records)} 条用量记录{focus.records ? ' →' : ''}
          </button>
        {:else}<span>{snapshot.backfill.done ? '此范围内暂无用量' : '正在读取历史用量…'}</span>{/if}
        <div class="legend">少 {#each [0, 1, 2, 3, 4, 5] as i}<i class={'l' + i}></i>{/each} 多</div>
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
  .chart { min-width: 0 }
  .viewport { overflow-x: auto; padding: 3px; scrollbar-width: thin }
  .grid {
    display: grid;
    grid-template-columns: 19px repeat(var(--weeks), minmax(8px, 1fr));
    grid-template-rows: 18px repeat(7, clamp(14px, 1.45cqw, 19px));
    gap: clamp(3px, .3cqw, 5px);
  }
  .month { white-space: nowrap }
  .weekday { grid-column: 1; align-self: center; font-size: 11px }
  .cell, i { border-radius: 3px }
  .cell { transition: none }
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
    dl { display: flex; margin: 0 0 0 auto; flex-wrap: wrap }
    dd { margin-right: 8px }
  }
</style>
