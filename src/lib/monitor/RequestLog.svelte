<script lang="ts">
  import DateRangePicker from "../components/DateRangePicker.svelte";
  import { localWindow, windowLabel, type TimeWindow } from "../components/timeWindow.js";
  import AgentFilter from "./AgentFilter.svelte";
  import ToolbarChoice from "../components/ToolbarChoice.svelte";
  import PriceTier from "./PriceTier.svelte";
  import EffortBadge from "./EffortBadge.svelte";
  import { localNotice, msg } from "../i18n/desktop.js";
  import { intlLocale, isEnglish } from "../i18n/language.js";
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type { HistoryPage, HistoryQuery } from "./types";
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";
  import { activityLabels, agentName, fmtInt, fmtCost, fmtLatency, fmtTime, totalTokens, type Currency, type Snapshot, type RequestRow, type RequestWindow } from "./types";
  import {
    REQUEST_LOG_COLUMNS, resolveRequestLogColumns, requestLogPinnedStart, setRequestLogColumn,
    TOGGLEABLE_REQUEST_LOG_COLUMNS, formatCompact, hitRate, failed, modelName,
    statusText, requestModel, displayModel, modelWithoutEffort, effortLabel, providerName, modelRoute, feeLines, priceBand, priceRule, priceIssue, referenceNote, type RequestLogColumnId,
  } from "./requestLog";

  let { snapshot: live, currency, visible, splitProviders }: {
    visible: boolean;
    splitProviders: boolean;
    snapshot: Snapshot;
    currency: Currency;
  } = $props();

  // 翻页时保留一份不可变的快照，避免新记录把当前页面的行挤走。
  let frozen = $state.raw<Snapshot | null>(null);
  let snapshot = $derived(frozen ?? live);

  const pageSize = 50;
  const info = $derived({
    failed: msg("包括错误、中断、重试、限流与超时"),
    retry: msg("会话中明确记录的重试事件"),
    slow: msg("请求耗时至少 30 秒，含本地估算"),
    limited: msg("本地限流事件或 HTTP 429"),
    timeout: msg("本地超时事件或 HTTP 408、504"),
    reference: msg("含参考价估算，点击费用查看依据"),
    unpriced: msg("已记录用量，暂未匹配到官方价格"),
  });
  const labels = $derived(Object.fromEntries(REQUEST_LOG_COLUMNS.map((column) => [column.id, msg(column.label)])));
  const localDate = $derived(new Intl.DateTimeFormat(intlLocale(), { dateStyle: "medium", timeStyle: "medium" }));
  const sortable = new Set(["time", "total", "input", "output", "cache_read", "cache_write", "hitRate", "cost", "duration_ms", "first_ms", "speed", "status"]);
  let filter = $state("");
  let agent = $state("");
  let issue = $state("");
  let interval = $state<RequestWindow | null>(null);
  const intervalLabel = $derived.by(() => {
    if (!interval) return "";
    if (interval.bucket === "period" || interval.bucket === "custom") return windowLabel([interval.since, interval.until]);
    if (interval.bucket === "week") {
      return new Intl.DateTimeFormat(intlLocale(), { month: "short", day: "numeric" })
        .formatRange(new Date(interval.since * 1000), new Date((interval.until - 1) * 1000));
    }
    if (interval.bucket) {
      const date = new Date(interval.since * 1000);
      const month = interval.bucket.length === 7;
      const day = date.toLocaleDateString(intlLocale(), month
        ? { year: "numeric", month: "short" }
        : { month: "short", day: "numeric" });
      return interval.bucket.includes("T") ? day + " · " + fmtTime(interval.since).slice(0, 5) : day;
    }
    const span = interval.until - interval.since;
    const start = fmtTime(interval.since);
    if (span === 60 && interval.since % 60 === 0) return msg("{0} 计入", start.slice(0, 5));
    if (span >= 60) return msg("{0} 起 {1} 分钟", start.slice(0, 5), span / 60);
    return msg("{0} 起 {1} 秒", start, span);
  });
  let searchInput: HTMLInputElement;
  let anchor = $state<number | null>(null);
  let search = $state("");
  const issues = $derived([
    ["failed", msg("异常")], ["slow", msg("慢请求")], ["retry", msg("重试")], ["limited", msg("限流")], ["timeout", msg("超时")], ["reference", msg("参考价")], ["unpriced", msg("未计价")],
  ] as const);
  $effect(() => {
    const value = filter.trim();
    if (!value) { search = ""; return; }
    const timer = window.setTimeout(() => { search = value; }, 130);
    return () => window.clearTimeout(timer);
  });
  let model = $state("");
  // 分组关闭后保留型号筛选，避免使用已经消失的供应商选项。
  $effect.pre(() => {
    if (!splitProviders && model.includes(" · ")) model = model.split(" · ")[0];
  });
  let range = $state("recent");
  let picker: ReturnType<typeof DateRangePicker>;
  let exactSession = $state("");
  let pending = $state(false);
  let historyError = $state("");
  let retry = $state(0);
  let result = $state.raw<HistoryPage | null>(null);
  let count = $derived(result?.count ?? 0);
  let shown = $derived(result?.rows ?? []);
  let totals = $derived(result?.totals ?? {
    total: 0, input: 0, read: 0, output: 0, cost: null, priced: 0, billable: 0,
    speed: null, burn: null, first: null, last: null, top: [], byTier: [],
  });
  let trace = $derived(result?.trace ?? []);
  let firstTime = $derived(totals.first == null ? "" : localDate.format(totals.first));
  let lastTime = $derived(totals.last == null ? "" : localDate.format(totals.last));
  let tracePeak = $derived(Math.max(1, ...trace.map((point) => point.tokens)));
  let current = $derived(result?.page ?? 0);
  let last = $derived(Math.max(0, Math.ceil(count / pageSize) - 1));
  let compact = $state(localStorage.getItem("tokenmonitor.density") === "compact");
  const day = $derived(new Intl.DateTimeFormat(intlLocale(), { year: "2-digit", month: "2-digit", day: "2-digit" }));
  let today = $derived(new Date(snapshot.now * 1000).setHours(0, 0, 0, 0));
  let todayKey = $derived(new Date(today).toLocaleDateString("sv-SE"));
  let since = $derived(Number(range) ? snapshot.now - Number(range) + 1 : interval?.since ?? 0);
  let models = $derived([...new Set([...(result?.models ?? []), model])].filter(Boolean));
  let page = $state(0);
  let preferredSort = $state<RequestLogColumnId>("time");
  let descending = $state(true);
  let scroll: HTMLDivElement;
  let dialog: HTMLDialogElement;
  let selected = $state.raw<RequestRow | null>(null);
  let showFees = $state(false);
  function aliasHint(row: RequestRow) {
    if (row.reference_model) return row.reference_model;
    if (!row.turn_summary || row.price_issue !== "unknown_model") return "";
    return snapshot.model_hints?.[requestModel(row)] ?? "";
  }
  let overrides = $state<Record<string, boolean>>(loadColumns());
  let tableWidth = $state(840);
  let columns = $derived(resolveRequestLogColumns(overrides, tableWidth));
  let sort = $derived<RequestLogColumnId>(columns.includes(preferredSort) ? preferredSort : "time");
  let pinned = $derived(requestLogPinnedStart(columns));
  let agents = $derived([...new Set([...(result?.agents ?? []), agent])].filter(Boolean));
  let filtering = $derived(Boolean(filter || agent || issue || model || range !== "recent" || exactSession));
  let scopeDay = $derived(range === "today" ? todayKey : "");
  let useRecordedTime = $derived(Boolean(interval || scopeDay));
  // 相同查询在时钟跳动时不重发。时间窗、补写的计时和新增记录会单独使查询失效。
  let historyCount = $derived(snapshot.history_count);
  let query = $derived<HistoryQuery>({
    end: historyCount, recent: range === "recent", since, until: interval?.until ?? 0,
    day: scopeDay, band: interval?.band, agent, session: exactSession, model, split: splitProviders, search, issue, sort, descending,
  });
  let revision = $derived(snapshot.history_revision);
  $effect(() => {
    if (!visible) return;
    const args = { query, page, anchor };
    revision;
    retry;
    let cancelled = false;
    pending = true;
    historyError = "";
    void invoke<HistoryPage>("history", args).then(async (data) => {
      if (cancelled) return;
      result = data;
      if (args.anchor == null) return;
      await tick();
      if (!cancelled) scroll.querySelector("tr.located")?.scrollIntoView({ block: "center" });
    }).catch((error) => {
      if (!cancelled) { historyError = String(error); result = null; }
    }).finally(() => { if (!cancelled) pending = false; });
    return () => { cancelled = true; };
  });

  function fmtPreciseCost(cost: number | null, symbol = "$") {
    if (cost == null) return "—";
    if (cost > 0 && cost < 0.00000001) return "<" + symbol + "0.00000001";
    return symbol + cost.toFixed(8).replace(/0+$/, "").replace(/[.]$/, "");
  }

  function changeSort(id: RequestLogColumnId) {
    descending = id !== sort || !descending;
    preferredSort = id;
    changePage(0);
  }

  /** 翻页时固定当前快照，恢复实时后返回第一页。 */
  function changePage(next: number) {
    if (next && !frozen) frozen = snapshot;
    anchor = null;
    page = next;
    scroll.scrollTop = 0;
  }

  function togglePause() {
    if (frozen) {
      frozen = null;
      changePage(0);
    } else {
      frozen = snapshot;
    }
  }

  function resetFilters() {
    frozen = null;
    scroll.scrollLeft = 0;
    filter = "";
    issue = "";
    interval = null;
    search = "";
    agent = "";
    model = "";
    range = "recent";
    exactSession = "";
    preferredSort = "time";
    descending = true;
    changePage(0);
  }

  /** 定位指定来源的会话，清除冲突的筛选条件。 */
  export function filterSession(id: string, source: string, index: number | null = null) {
    resetFilters();
    agent = source;
    exactSession = id;
    // 悬浮球和实时视图跟随最新响应。由某条请求回看时按发生顺序定位原行。
    descending = index == null;
    if (index != null) locate(index);
    range = "all";
    dialog.close();
  }

  /** 从热力图打开某个自然日或所选 Agent 的全部历史。 */
  export function filterDay(day: string, source: string) {
    resetFilters();
    agent = source;
    const selected = day && localWindow(day, day);
    if (selected) setWindow(selected);
    else range = "all";
    preferredSort = "time";
    descending = true;
  }

  function setWindow([since, until]: TimeWindow) {
    range = "interval";
    interval = { since, until, agent, bucket: "custom", band: interval?.band };
    changePage(0);
  }

  /** 重用点击时的精确范围，避免实时刷新移动查询边界。 */
  export function filterWindow(scope: RequestWindow) {
    resetFilters();
    range = "interval";
    interval = scope;
    agent = scope.agent;
    model = scope.model ?? "";
    exactSession = scope.session ?? "";
    issue = scope.issue ?? "";
  }

  function clearBand() {
    if (interval?.band) interval = { ...interval, band: undefined };
    changePage(0);
  }

  /** 从快捷操作打开全局搜索或最近的异常事件。 */
  export function inspect(kind = "", term = "") {
    resetFilters();
    range = kind ? "3600" : "all";
    issue = kind;
    filter = search = term;
    if (!kind) void tick().then(() => {
      searchInput.focus();
      searchInput.select();
    });
  }

  /** 按历史分析使用的模型和供应商维度打开明细。 */
  export function filterModel(name: string, source: string, period: string) {
    filterDay("", source);
    range = period === "hour" ? "3600" : period;
    model = name;
  }

  function locate(index: number) {
    frozen ??= snapshot;
    anchor = index;
  }

  function showRequest(row: RequestRow, fees = false) {
    showFees = fees;
    selected = row;
    dialog.showModal();
    dialog.scrollTop = 0;
  }

  function loadColumns() {
    try {
      return JSON.parse(localStorage.getItem("tokenmonitor.columns") ?? "{}") ?? {};
    } catch {
      return {};
    }
  }

  function updateColumns(next: Record<string, boolean>) {
    overrides = next;
    if (!resolveRequestLogColumns(next, tableWidth).includes(preferredSort)) changeSort("time");
    localStorage.setItem("tokenmonitor.columns", JSON.stringify(next));
  }

  function traceRange(start: number, end: number) {
    const startDate = new Date(start);
    const endDate = new Date(end);
    const format = (value: number) => fmtTime(value / 1000).slice(0, 5);
    const minutes = Math.floor((end - start) / 60_000);
    if (startDate.toDateString() !== endDate.toDateString()) {
      return [startDate, endDate].map(d => d.toLocaleDateString(intlLocale(), { month: "short", day: "numeric" }) + " " + format(d.getTime())).join(" – ");
    }
    if (!minutes) return fmtTime(start / 1000) + " · " + duration(end - start, false);
    const hours = Math.floor(minutes / 60);
    return format(start) + " – " + format(end) + " · " + (hours ? hours + msg(" 小时 ") : "") + (minutes % 60 ? minutes % 60 + msg(" 分") : "");
  }

  function duration(ms: number | null, estimated: boolean) {
    if (ms == null) return "—";
    return (estimated ? "≈" : "") + fmtLatency(ms, true);
  }

</script>

<section class={['ledger', { compact }]} aria-label={msg("本地请求明细")}>
  <div class="panel readings summary">
    <div>
      <span>{filtering ? msg("匹配记录") : msg("最近记录")}</span>
      <strong>{fmtInt(count)}{#if !isEnglish()}<small>{msg("条")}</small>{/if}</strong>
    </div>
    <div title={fmtInt(totals.total) + msg(" Token")}>
      <span>{msg("Token 用量")}</span>
      <strong>{formatCompact(totals.total, { decimals: 2 })}</strong>
    </div>
    <div title={msg("仅统计有生成速度的记录，用输出 Token 总数除以对应的生成总时长")}>
      <span>{msg("平均生成速度")}</span>
      <strong>{totals.speed?.toFixed(1) ?? '—'}<small>tok/s</small></strong>
    </div>
    <div title={msg("按有计时的请求总耗时折算，包含缓存读写")}>
      <span>{msg("消耗率")}</span>
      <strong>{totals.burn == null ? '—' : formatCompact(Math.round(totals.burn))}<small>tok/min</small></strong>
    </div>
    <div class="spend">
      <button popovertarget="model-spend" title={splitProviders ? msg("查看各模型按供应商区分的费用") : msg("查看各模型费用")}>
        <span>{msg("预估费用")}<Icon name="down" size={13} /></span>
        <strong>{fmtCost(totals.cost, currency)}</strong>
      </button>
      <div class="menu" id="model-spend" popover="auto">
        <b>{msg("已计价 {0} / {1} 条用量记录", totals.priced, totals.billable)}</b>
        <small>{totals.byTier.some(([r]) => r.reference) ? msg("参考估算已计入合计，不代表实际扣款。") : msg("按模型官方单价估算，不含订阅和渠道优惠。")}</small>
        {#if totals.byTier.length}
          <div class="section-title">{msg("计费档位")}</div>
          {#each totals.byTier as [bandRate, bandCount, bandCost]}
            <div><span>{priceBand(bandRate)} <small>· {msg("{0} 条记录", fmtInt(bandCount))}</small></span><b>{fmtCost(bandCost, currency)}</b></div>
          {/each}
          <div class="section-title">{msg("模型费用")}</div>
        {/if}
        {#each totals.top as [name, cost]}
          <div><span title={name}>{modelName(name)}</span><b>{fmtCost(cost, currency)}</b></div>
        {:else}{msg("当前范围内没有可用价格")}{/each}
      </div>
    </div>
  </div>
  <div class="log-tools" class:dated={!!interval}>
    <div class="toolbar">
      <label class="search">
        <Icon name="search" size={15} />
        <input bind:this={searchInput} type="search" aria-label={msg("搜索请求")} placeholder={msg("搜索请求")} title={msg("搜索模型、供应商、项目或会话")} bind:value={filter} oninput={() => changePage(0)} />
      </label>
      <AgentFilter id="request-agent" {agents} bind:value={agent} onchange={() => { exactSession = ""; model = ""; clearBand(); }} />
      <ToolbarChoice id="request-model" filter="model" title={msg("筛选模型")} value={model}
        options={[{ id: "", label: msg("全部模型") }, ...models.map(id => ({ id, label: modelName(id) }))]}
        onSelect={next => { model = next; clearBand(); }} />
      <ToolbarChoice id="request-range" filter="period" title={msg("筛选记录时间范围")} value={range}
        hint={interval ? localDate.format(interval.since * 1000) + msg(" 至 ") + localDate.format((interval.until - 1) * 1000) : undefined}
        options={[
          ...(interval ? [{ id: "interval", label: intervalLabel }] : []),
          { id: "recent", label: msg("最近 500 条") }, { id: "all", label: msg("全部历史") },
          { id: "custom", label: msg("自选时段") }, { id: "600", label: msg("近 10 分钟") },
          { id: "3600", label: msg("近 1 小时") }, { id: "today", label: msg("今日") },
        ]}
        onSelect={next => {
          if (next === "custom") { picker.open(); return; }
          range = next;
          if (next !== "interval") interval = null;
          changePage(0);
        }} />
      <DateRangePicker compact bind:this={picker} today={todayKey} daily={snapshot.daily} {agent}
        value={interval ? [interval.since, interval.until] : null} onApply={setWindow} />
    </div>
    <div class="diagnostics" role="group" aria-label={msg("按记录状态筛选")}>
      {#if interval?.band}
        <button class="band-filter" onclick={clearBand} title={msg("取消强度与计费档筛选")}>
          {#if interval.band.effort}<EffortBadge value={interval.band.effort} />{:else}{msg("未记录强度")}{/if}
          {priceBand(interval.band.rate)}
          <Icon name="close" size={12} />
        </button>
      {/if}
      <button aria-pressed={!issue} onclick={() => { issue = ""; changePage(0); }}>{msg("全部状态")}</button>
      {#each issues as [key, label]}
        {@const amount = result?.issues[key] ?? 0}
        {#if amount || issue === key || key === "failed" || key === "slow"}
          <button class={key} aria-pressed={issue === key} title={info[key]} disabled={!amount && issue !== key}
            onclick={() => { issue = issue === key ? "" : key; changePage(0); }}>
            {label} <b>{fmtInt(amount)}</b>
          </button>
        {/if}
      {/each}
      {#if filtering}<button class="clear" onclick={resetFilters}><Icon name="close" size={13} />{msg("清除筛选")}</button>{/if}
    </div>
    <div class="presentation">
      <button class="tool-button density" aria-pressed={compact} title={compact ? msg("标准行高") : msg("紧凑行高")} onclick={() => {
        compact = !compact
        localStorage.setItem('tokenmonitor.density', compact ? 'compact' : 'normal')
      }}>{msg("紧凑行高")}</button>
      <button class="tool-button picker" popovertarget="log-columns"><Icon name="columns" size={15} />{msg("显示列")}<Icon name="down" size={14} /></button>
    </div>
    <div class="menu" id="log-columns" popover="auto">
      <header><b>{msg("显示列")}</b><button class="link" onclick={() => updateColumns({})}>{msg("恢复默认")}</button></header>
      {#each TOGGLEABLE_REQUEST_LOG_COLUMNS as column}
        <label class="check"><input type="checkbox" checked={columns.includes(column.id)}
          onchange={() => updateColumns(setRequestLogColumn(overrides, column.id, !columns.includes(column.id), tableWidth))} />{labels[column.id]}</label>
      {/each}
    </div>
  </div>
  {#if exactSession}
    <div class="trace panel">
      <div class="scope">
        <b><Mark id={agent} />{agentName(agent)} {msg("· 会话追溯")}</b>
        {#if firstTime && lastTime}
          <span title={firstTime + " – " + lastTime}>{traceRange(totals.first!, totals.last!)}</span>
        {/if}
      </div>
      {#if trace.length}
        <div class="segments" role="group" aria-label={msg("按顺序排列的请求用量，选择分段定位明细")}>
          {#each trace as point}
            {@const description = localDate.format(point.time) + " · " + msg("{0} 条记录", point.count) + " · " + fmtInt(point.tokens) + msg(" Token")
              + (point.errors ? " · " + msg("{0} 条异常", point.errors) : "") + (point.slow ? " · " + msg("{0} 条慢请求", point.slow) : "")}
            <button aria-label={description} title={description} aria-pressed={anchor === point.index}
              onclick={() => locate(point.index)} class:bad={point.errors > 0} class:delayed={point.slow > 0 && !point.errors}>
              <i style:height={Math.max(9, 100 * point.tokens / tracePeak) + "%"}></i>
            </button>
          {/each}
        </div>
        <div class="scope trace-summary">
          <span>{msg("输出")} <b>{formatCompact(totals.output)}</b></span>
          <span>{msg("缓存命中")} <b>{hitRate({ input: totals.input - totals.read, cache_read: totals.read, cache_write: 0 })}</b></span>
        </div>
      {/if}
      <button class="icon leave" aria-label={msg("退出会话追溯")} title={msg("退出会话追溯")} onclick={resetFilters}><Icon name="close" size={15} /></button>
    </div>
  {/if}
  {#if historyError}
    <div class="banner" role="alert">{msg("历史记录读取失败 ·")} {localNotice(historyError)} <button class="link" onclick={() => retry++}>{msg("重试")}</button></div>
  {/if}
  <div class="scroll" aria-busy={pending} bind:this={scroll} bind:clientWidth={tableWidth} role="region" aria-label={msg("请求表格")}>
    <table aria-label={msg("本地请求")}>
      <thead><tr>
        {#each columns as id (id)}
          <th scope="col" class={['col-' + id, { pinned: pinned.includes(id) }]}
            aria-sort={sort === id ? (descending ? 'descending' : 'ascending') : undefined}>
            {#if sortable.has(id)}
              <button onclick={() => changeSort(id)} title={msg("按{0}排序", labels[id])}>
                {id === "time" && useRecordedTime ? msg("计入时间") : labels[id]}{#if sort === id}<span class="direction">{descending ? '↓' : '↑'}</span>{/if}
              </button>
            {:else}{labels[id]}{/if}
          </th>
        {/each}
      </tr></thead>
      <tbody>
        {#each shown as row (row.index)}
          <tr class={{ problem: failed(row), located: row.index === anchor }}>
            {#each columns as id (id)}
              <td class={['col-' + id, { pinned: pinned.includes(id) }]}>
                {#if id === 'time'}
                  {@const displayTime = useRecordedTime && row.recorded_at ? row.recorded_at * 1000 : row.time_ms}
                  <button class="open" onclick={() => showRequest(row)} title={msg("请求时间 ") + localDate.format(row.time_ms) + (row.recorded_at ? msg(" · 计入时间 ") + localDate.format(row.recorded_at * 1000) : "")}>
                    {#if !columns.includes('status')}<span class={['result', { failed: failed(row) }]} title={statusText(row)}></span>{/if}
                    {fmtTime(displayTime / 1000)}
                    {#if displayTime < today && (!compact || range !== 'recent')}<small>{day.format(displayTime)}</small>{/if}
                  </button>
                {:else if id === 'app'}
                  <div class="agent" title={agentName(row.agent)}><Mark id={row.agent} size={17} /><span>{agentName(row.agent)}</span></div>
                {:else if id === "model"}
                  {@const name = requestModel(row)}
                  {@const nameOnly = modelWithoutEffort(displayModel(row), row.effort)}
                  {@const inlineEffort = !columns.includes("effort") && row.effort}
                  <button class="model" class:identified={!!row.display_model} class:with-effort={!!inlineEffort}
                    class:muted={!name} onclick={() => showRequest(row, true)}
                    title={[name ? nameOnly : msg("会话未提供模型"), row.effort && effortLabel(row.effort), row.actual !== nameOnly && row.actual, row.usage.messages && priceBand(row.rate), msg("查看明细")].filter(Boolean).join(" · ")}>
                    <span class="model-text">{nameOnly}</span>
                    {#if inlineEffort}<EffortBadge value={inlineEffort} compact />{/if}
                  </button>
                  {#if !compact && row.display_model && row.actual && row.actual !== nameOnly && !columns.includes("actual")}
                    <small class="response-model" title={msg("实际模型 · ") + row.actual}>{row.actual}</small>
                  {/if}
                  {#if !compact && aliasHint(row)}
                    <small title={row.rate?.reference ? referenceNote(row.rate, row.reference_model) : msg("同名请求曾返回 {0}，仅供参考", aliasHint(row) ?? "")}>{msg("参考 ·")} {modelName(aliasHint(row))}</small>
                  {/if}
                  {#if splitProviders && !columns.includes("provider")}
                    <small class="inline-provider" title={row.provider ?? msg("未知供应商")}>{providerName(row.provider) ?? msg("未知供应商")}</small>
                  {/if}
                {:else if id === "total"}
                  <b title={fmtInt(totalTokens(row.usage))}>{row.usage.messages ? formatCompact(totalTokens(row.usage)) : "—"}</b>
                {:else if id === 'provider'}
                  <div class="source" title={row.provider ?? msg("会话未记录供应商")}>
                    {providerName(row.provider) ?? (splitProviders ? msg("未知供应商") : '—')}
                  </div>
                  {#if !compact && (row.protocol || row.project)}
                    <div class="badges">
                      {#if row.protocol}<span class="protocol" title={msg("客户端请求协议")}>{row.protocol}</span>{/if}
                      {#if row.project}<span title={msg("项目 · ") + row.project}>{row.project}</span>{/if}
                    </div>
                  {/if}
                {:else if id === 'requested' || id === 'sent' || id === 'actual'}
                  <div class={['model', { muted: !row[id] }]} title={row[id] ?? msg("会话未提供{0}", labels[id])}>{modelName(row[id])}</div>
                {:else if id === 'effort'}<EffortBadge value={row.effort} />
                {:else if id === 'input' || id === 'output' || id === 'cache_read' || id === 'cache_write'}
                  <span class={{ muted: !row.usage[id] }} title={fmtInt(row.usage[id])}>{row.usage.messages ? formatCompact(row.usage[id]) : '—'}</span>
                {:else if id === 'hitRate'}{hitRate(row.usage)}
                {:else if id === "cost"}
                  {#if row.usage.messages}
                    <button class="fee" class:cost={row.usage.cost != null} onclick={() => showRequest(row, true)}
                      title={row.usage.cost == null ? priceIssue(row.price_issue) : priceBand(row.rate) + " · " + fmtPreciseCost(row.usage.cost) + msg(" · 查看计费明细")}>
                      {row.rate?.reference ? "≈" : ""}{row.usage.cost == null ? msg("未计价") : fmtCost(row.usage.cost, currency)}
                      {#if !compact && row.rate}<small><PriceTier rate={row.rate} /></small>{/if}
                    </button>
                  {:else}—{/if}
                {:else if id === 'duration_ms' || id === 'first_ms'}
                  <span class={{ slow: id === 'duration_ms' && (row.duration_ms ?? 0) >= 30000,
                    fast: id === 'duration_ms' && row.duration_ms != null && row.duration_ms < 30000 }}
                    title={row[id] == null ? '' : row[id] + ' ms'}>{duration(row[id], row.estimated)}</span>
                {:else if id === 'speed'}
                  <span title={row.first_ms == null || (row.estimated && row.usage.reasoning > 0) ? msg("含等待时间的平均生成速度") : msg("按输出 Token 和首字后时长计算")}>{row.speed == null ? '—' : (row.estimated ? '≈' : '') + Math.round(row.speed) + ' tok/s'}</span>
                {:else if id === 'status'}
                  <span class={['result', { failed: failed(row) }]} title={row.status == null ? msg("会话状态 · ") + msg(activityLabels[row.activity]) : 'HTTP ' + row.status}>
                    {statusText(row)}
                  </span>
                {/if}
              </td>
            {/each}
          </tr>
        {:else}
          <tr><td colspan={columns.length} class="empty">{pending ? msg("正在读取本地历史…") : historyCount ? msg("没有符合筛选条件的请求") : msg("等待本地会话写入用量记录")}
            {#if filtering && !pending}<button class="link" onclick={resetFilters}>{msg("清除筛选")}</button>{/if}</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
  <div class="pager">
    <span class="hint">{msg("点击时间查看详情 · ≈ 估算值 · — 数据不足")}</span>
    <button class="link" aria-pressed={!!frozen} onclick={togglePause}>
      {frozen ? fmtTime(frozen.now) + msg(" 已暂停 · 恢复实时") : msg("暂停刷新")}
    </button>
    <span>{count ? fmtInt(current * pageSize + 1) : 0}–{fmtInt(current * pageSize + shown.length)} / {msg("{0} 条记录", fmtInt(count))}</span>
    <button class="step" aria-label={msg("上一页")} disabled={current === 0} onclick={() => changePage(current - 1)}><Icon name="left" size={15} /></button>
    <label class="jump"><input type="number" min="1" max={last + 1} value={current + 1} aria-label={msg("跳至页码")}
      onchange={({ currentTarget }) => {
        const next = Math.max(0, Math.min(last, Math.floor(Number(currentTarget.value)) - 1))
        currentTarget.value = String(next + 1)
        changePage(next)
      }} /> / {last + 1}</label>
    <button class="step" aria-label={msg("下一页")} disabled={current === last} onclick={() => changePage(current + 1)}><Icon name="right" size={15} /></button>
  </div>
</section>

<dialog bind:this={dialog} class:with-usage={!!selected?.usage.messages} aria-label={msg("请求详情")} onclose={() => (selected = null)}>
  {#if selected}
    <header>
      <h2>{selected.turn_summary ? msg("轮次用量汇总") : msg("请求详情")}</h2>
      {#if selected.session}
        <button class="follow" onclick={() => filterSession(selected!.session, selected!.agent, selected!.index)}>{msg("追溯会话")}<Icon name="right" size={14} /></button>
      {/if}
      <button class="icon" aria-label={msg("关闭")} onclick={() => dialog.close()}><Icon name="close" /></button>
    </header>
    <div class="identity">
      <Mark id={selected.agent} size="tile" />
      <div><b>{agentName(selected.agent)}</b><div class="muted">{localDate.format(selected.time_ms)}</div></div>
      <span class={['result', { failed: failed(selected) }]}>{statusText(selected)}</span>
    </div>
    <dl>
      {#if selected.turn_summary}<dt>{msg("记录来源")}</dt><dd>{msg("Claude Desktop · 按轮次与模型汇总")}</dd>{/if}
      {#if selected.recorded_at && Math.floor(selected.time_ms / 1000) !== selected.recorded_at}
        <dt>{msg("计入时间")}</dt><dd>{localDate.format(selected.recorded_at * 1000)}</dd>
      {/if}
      <dt>{msg("项目")}</dt><dd>{selected.project ?? '—'}</dd>
      <dt>{msg("会话")}</dt><dd><button class="link" title={msg("筛选该会话的请求")} onclick={() => filterSession(selected!.session, selected!.agent, selected!.index)}>{selected.session}</button></dd>
      <dt>{msg("供应商")}</dt><dd>{providerName(selected.provider) ?? '—'}</dd>
      {#if selected.display_model}<dt>{msg("客户端型号")}</dt><dd>{selected.display_model}</dd>{/if}
      {#if selected.protocol}<dt>{msg("请求协议")}</dt><dd>{selected.protocol}</dd>{/if}
      {#each modelRoute(selected) as stage}
        <dt>{selected.turn_summary && !selected.actual ? msg("记录模型") : stage.label}</dt><dd>{stage.model}</dd>
      {:else}
        <dt>{msg("模型")}</dt><dd>—</dd>
      {/each}
      <dt>{selected.effort === "persistent" ? msg("推理模式") : msg("推理强度")}</dt>
      <dd>{#if selected.effort}<EffortBadge value={selected.effort} />{:else}{msg("会话未记录")}{/if}</dd>
    </dl>
    {#if selected.usage.messages}
      <dl>
        {#if selected.context}
          <dt>{msg("上下文估计")}</dt>
          <dd>{fmtInt(selected.context.used)} / {fmtInt(selected.context.limit)}{msg(" Token")} · {(selected.context.used / selected.context.limit * 100).toFixed(1)}%</dd>
        {/if}
        <dt>{msg("总 Token")}</dt><dd>{fmtInt(totalTokens(selected.usage))}</dd>
        <dt>{msg("输入 / 输出")}</dt><dd>{fmtInt(selected.usage.input)} / {fmtInt(selected.usage.output)}</dd>
        <dt>{msg("其中推理")}</dt><dd>{fmtInt(selected.usage.reasoning)}</dd>
        <dt>{msg("缓存写入 / 读取")}</dt><dd>{fmtInt(selected.usage.cache_write)} / {fmtInt(selected.usage.cache_read)}</dd>
        <dt>{msg("缓存命中率")}</dt><dd>{hitRate(selected.usage)}</dd>
        <dt>{msg("预估费用")}</dt><dd class="cost">{selected.usage.cost == null ? msg("未计价") : fmtCost(selected.usage.cost, currency)}</dd>
        {#if selected.rate}<dt>{msg("计费档位")}</dt><dd><PriceTier rate={selected.rate} /></dd>{/if}
      </dl>
      {#if selected.rate}
        {@const rate = selected.rate}
        {@const symbol = rate.cny ? "¥" : "$"}
        {@const rule = priceRule(rate, selected.usage.input + selected.usage.cache_read + selected.usage.cache_write, !!selected.turn_summary)}
        <details class="pricing" bind:open={showFees}>
          <summary>{msg("计费明细 ·")} {modelName(requestModel(selected))}</summary>
          {#if rate.reference}<p class="rate-rule">{referenceNote(rate, selected.reference_model)}</p>{/if}
          {#if rule}<p class="rate-rule">{rule}</p>{/if}
          {#if !rate.reference && rate.service === "standard"}<p class="rate-rule">{msg("未记录服务档时按标准服务估算，推理设置不决定服务档。")}</p>{/if}
          <div class="formula">
            <span>{msg("计费项")}</span><span>{msg("Token")}</span><span>{msg("单价 / 百万")}</span><span>{msg("小计")}</span>
            {#each feeLines(selected) as line}
              <span>{line.name}</span><span>{fmtInt(line.count)}</span><span>{symbol}{Number(line.price.toPrecision(9))}</span>
              <span>{fmtPreciseCost(line.count * line.price / 1_000_000, symbol)}</span>
            {/each}
          </div>
          <div class="sum"><span>{rate.cny ? msg("折合美元") : msg("美元合计")}</span><b>{fmtPreciseCost(selected.usage.cost)}</b></div>
        </details>
      {:else if selected.usage.cost == null}
        <p class="unpriced">
          {#if aliasHint(selected)}
            {msg("这轮仅记录了别名。本机其他同名请求返回过")} <b>{modelName(aliasHint(selected))}</b>{msg("，无法确认本轮型号，未计入费用。")}
          {:else}
            {priceIssue(selected.price_issue)}
          {/if}
        </p>
      {/if}
    {/if}
    <div class="latency">
      {#if selected.first_ms != null && selected.duration_ms}
        <div class="timing">
          <div class="track"><span style:width={100 * selected.first_ms / selected.duration_ms + '%'}></span></div>
          <div class="legend"><span>{msg("首字等待")} {duration(selected.first_ms, selected.estimated)}</span>
            <span>{msg("首字后")} {duration(selected.duration_ms - selected.first_ms, selected.estimated)}</span></div>
        </div>
      {/if}
      <dl>
        {#if selected.first_ms == null || !selected.duration_ms}<dt>{msg("首字耗时")}</dt><dd>{duration(selected.first_ms, selected.estimated)}</dd>{/if}
        <dt>{msg("总耗时")}</dt><dd>{duration(selected.duration_ms, selected.estimated)}</dd>
        <dt>{msg("输出速度")}</dt><dd>{selected.speed == null ? '—' : (selected.estimated ? '≈' : '') + selected.speed.toFixed(2) + ' tok/s'}</dd>
        <dt>{msg("HTTP 状态")}</dt><dd>{selected.status ?? msg("会话未记录")}</dd>
      </dl>
    </div>
  {/if}
</dialog>

<style>
  .ledger { display: flex; flex-direction: column; min-width: 0; height: 100%; font-size: 13px }
  .diagnostics, .diagnostics button, .trace, .segments, .follow { display: flex; align-items: center }
  .diagnostics { grid-area: status; gap: 4px; flex-wrap: wrap; white-space: nowrap }
  .diagnostics button, .follow { gap: 6px; padding: 4px 8px; font-weight: 500; border-radius: 6px; transition: background-color .14s, color .14s }
  .diagnostics b { font-size: 11px; font-weight: 600; color: var(--secondary) }
  .diagnostics .band-filter { background: var(--soft); color: var(--ink) }
  .diagnostics button:disabled { color: var(--secondary); cursor: default }
  .diagnostics button:disabled b { color: var(--muted) }
  .diagnostics button:enabled:hover { color: var(--ink); background: var(--soft) }
  .diagnostics button[aria-pressed="true"], .follow { background: var(--wash); color: var(--accent) }
  .diagnostics button[aria-pressed="false"]:not(:hover) { color: var(--secondary) }
  .diagnostics button[aria-pressed="true"] b { color: inherit }
  .diagnostics .clear, .follow, .leave { margin-left: auto }
  .follow:hover { background: color-mix(in srgb, var(--accent) 18%, var(--paper)) }
  .trace { gap: 18px; flex-shrink: 0; margin: 0 0 9px; padding: 9px 12px; font-size: 12px }
  .scope { display: grid; gap: 3px; color: var(--secondary); white-space: nowrap }
  .scope b { display: flex; align-items: center; gap: 6px; font-weight: 600; color: var(--ink) }
  .trace-summary { font-size: 11px; text-align: right }
  .segments { flex: 1; height: 37px; justify-content: center }
  .segments button { display: flex; align-items: end; justify-content: center; flex: 1; max-width: 32px; height: 100%; padding: 1px; border-radius: 4px; color: var(--accent) }
  .segments i { display: block; width: 100%; background: currentColor; opacity: .7; border-radius: 2px }
  .segments .bad { color: var(--tide-danger) }
  .segments .delayed { color: var(--tide-warning) }
  .segments button:is(:hover, [aria-pressed="true"]) { background: var(--wash); box-shadow: 0 1px var(--accent) }
  .segments button:is(:hover, [aria-pressed="true"]) i { opacity: 1 }
  tr.located td { background: color-mix(in srgb, var(--accent) 9%, var(--paper)) }
  tr.located td:first-child { box-shadow: inset 3px 0 var(--accent) }
  .summary { --number: clamp(17px, 1.4vw, 21px); flex-shrink: 0 }
  .summary .spend button { width: 100% }
  .spend button { text-align: left; anchor-name: --spend }
  .spend strong, .cost { color: var(--ink) }
  .spend button:hover span, .link, .open:hover, .direction { color: var(--accent) }
  .toolbar, .check, .picker, .pager, .agent, .step, header, .identity { display: flex; align-items: center; gap: 10px }
  .log-tools {
    display: grid;
    grid-template: "filters display" auto "status status" auto / minmax(0, 1fr) auto;
    flex: none;
    align-items: center;
    gap: 7px;
    padding-block: 9px;
    color: var(--secondary);
    font-size: var(--label);
  }
  .toolbar { grid-area: filters; gap: 7px; }
  .presentation { grid-area: display; display: flex; gap: 8px; white-space: nowrap; }
  .log-tools.dated { grid-template-areas: "filters filters" "status display"; }
  .step, .jump input { background: var(--paper); border: 1px solid var(--line); border-radius: var(--tabbar-radius); padding: 0 10px; font: inherit; cursor: var(--cursor-action); color: var(--secondary); height: 29px }
  .jump input { width: 62px; padding: 0 5px; text-align: center; height: 28px }
  .toolbar :global([data-filter="agent"]), .toolbar :global([data-filter="period"]) { flex: none; }
  .toolbar :global([data-filter="model"]) { width: clamp(164px, 16vw, 240px); }
  .dated .toolbar :global([data-filter="period"]) { max-width: min(33vw, 330px); }
  .picker { anchor-name: --columns; gap: 7px; white-space: nowrap }
  .picker :global(svg:last-child) { transition: transform var(--t-normal) var(--ease-out); }
  .log-tools:has(#log-columns:popover-open) .picker :global(svg:last-child) { transform: rotate(180deg); }
  .search { flex: 1; max-width: clamp(248px, 23vw, 390px); }
  .step:enabled:hover { color: var(--ink); border-color: var(--muted) }
  .check { gap: 7px; min-height: 24px; cursor: var(--cursor-action); white-space: nowrap }
  .check input { margin: 0; accent-color: var(--accent); cursor: pointer; width: 14px; height: 14px }
  .link { white-space: nowrap }
  .link:hover { text-decoration: underline }
  .menu, dialog { color: var(--ink); background: var(--paper); border: 1px solid var(--line); border-radius: var(--tide-radius); padding: 14px; box-shadow: 0 8px 28px #07152924 }
  .menu { position: fixed; inset: 25% 2vw auto auto; top: calc(anchor(bottom) + 7px); right: anchor(right); margin: 0; max-height: 55vh; overflow: auto; font-size: 13px; width: 300px }
  .menu:popover-open { display: grid; gap: 9px; position-try-fallbacks: flip-block }
  #log-columns { position-anchor: --columns; grid-template-columns: 1fr 1fr }
  #log-columns header { grid-column: 1 / -1; padding-bottom: 10px; border-bottom: 1px solid var(--line) }
  #model-spend { position-anchor: --spend; width: min(385px, 80vw) }
  #model-spend small, .unpriced { color: var(--secondary); font-size: 12px }
  .inline-provider { display: block; max-width: 145px; overflow: hidden; text-overflow: ellipsis }
  .pricing { border-top: 1px solid var(--line); font-variant-numeric: tabular-nums }
  .pricing summary { cursor: var(--cursor-action); color: var(--accent); padding: 10px 0; font-weight: 500 }
  button.model { text-align: left; white-space: nowrap; font: inherit }
  button.model.identified, td small.response-model { max-width: 174px; }
  button.model.with-effort { display: flex; align-items: center; gap: 5px; max-width: clamp(162px, 15vw, 224px); }
  .model-text { overflow: hidden; text-overflow: ellipsis; }
  .fee small { max-width: 88px; margin-inline-start: auto; font-size: 11px; line-height: 1.1 }
  .fee { color: var(--muted); text-align: right; font: inherit; font-variant-numeric: tabular-nums }
  .fee.cost { color: var(--ink) }
  button.model:hover, .fee:hover, .fee:hover small { color: var(--accent) }
  .section-title { border-top: 1px solid var(--line); padding-top: 9px; color: var(--secondary); font-size: 12px }
  .pricing summary { overflow-wrap: anywhere }
  .rate-rule, .unpriced { color: var(--secondary); font-size: 12px; line-height: 1.6; margin: 0 0 9px }
  .formula { display: grid; grid-template-columns: auto repeat(3, minmax(max-content, 1fr)); column-gap: 6px; row-gap: 6px; text-align: right; font-size: 12px; padding: 9px; background: var(--soft); border-radius: 8px; overflow-x: auto }
  .formula span:nth-child(4n+1) { text-align: left; white-space: nowrap }
  .formula span:nth-child(-n+4) { color: var(--secondary); font-size: 11px }
  .sum { display: flex; justify-content: space-between; align-items: center; padding: 9px; font-size: 12px }
  #model-spend div, header { display: flex; justify-content: space-between; gap: 12px }
  #model-spend span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis }
  .scroll { flex: 1; min-height: 130px; background: var(--paper); overflow: auto; border: 1px solid var(--line); border-radius: var(--tide-radius); scrollbar-color: var(--muted) transparent; scrollbar-width: thin }
  table { min-width: 100%; border-collapse: separate; border-spacing: 0; font-size: clamp(12px, .87vw, 13px); --time-width: 93px }
  th, td { padding: 0 clamp(6px, .6vw, 11px); text-align: right; background: var(--paper); border-bottom: 1px solid color-mix(in srgb, var(--line) 80%, transparent) }
  th { z-index: 3; position: sticky; top: 0; height: 32px; font-size: 12px; color: var(--secondary); font-weight: 500; background: var(--subtle) }
  th button { height: 100% }
  th[aria-sort] button { color: var(--accent); font-weight: 600 }
  .direction { padding-left: 4px }
  th button:hover { color: var(--ink) }
  td { height: 39px }
  td.empty { text-align: center; height: 160px }
  .empty button { margin-left: 12px }
  tr:hover td, tr:focus-within td { background: var(--soft) }
  .pinned { position: sticky; left: 0; z-index: 1 }
  th.pinned { z-index: 4 }
  .col-time, .col-app, .col-model, .col-requested, .col-sent, .col-actual, .col-provider, .col-effort { text-align: left }
  .col-time { width: var(--time-width); min-width: var(--time-width); max-width: var(--time-width); padding-left: 15px; color: var(--secondary) }
  .col-app { left: var(--time-width) }
  .col-total b { font-weight: 600 }
  .col-app.pinned { box-shadow: 1px 0 var(--line) }
  .open { text-align: left }
  .compact .open small { font-size: 10px; line-height: 1.15 }
  .open:hover { text-decoration: underline; text-underline-offset: 3px }
  .problem td:first-child { box-shadow: inset 3px 0 var(--tide-danger) }
  .compact td { height: 31px }
  .compact td.empty { height: 160px }
  .badges { display: flex; align-items: center; gap: 4px; margin-top: 2px; max-width: 11em }
  .badges span { font-size: 11px; color: var(--secondary); padding: 0 5px; background: var(--soft); border-radius: 4px; overflow: hidden; text-overflow: ellipsis }
  .badges .protocol { color: var(--accent); background: var(--wash); flex: none }
  .timing { padding: 14px 0 0; border-top: 1px solid var(--line) }
  .timing + dl { border: 0 }
  .track { border-radius: 6px; background: var(--tide-output); overflow: hidden; height: 6px }
  .track span { display: block; height: 100%; background: var(--accent) }
  .legend { display: flex; justify-content: space-between; font-size: 12px; margin-top: 8px; color: var(--tide-output) }
  .legend span:first-child { color: var(--accent) }
  .col-status { padding-right: 14px }
  .model, .source, td small { display: block; max-width: clamp(100px, 9vw, 165px); text-overflow: ellipsis; overflow: hidden }
  .agent { gap: 8px }
  .agent span { text-overflow: ellipsis; overflow: hidden }
  .col-provider, .col-sent, .col-actual, .col-status { color: var(--secondary) }
  td small { margin-top: 2px; color: var(--muted); font-size: .88em }
  .slow { color: var(--tide-warning) }
  .slow, .fast { font-weight: 550 }
  .result::before { content: ''; display: inline-block; vertical-align: 2px; width: 7px; height: 7px; border-radius: 50%; margin-right: 6px; background: var(--muted) }
  .failed { color: var(--tide-danger) }
  .failed::before { background: currentColor }
  .pager { justify-content: flex-end; padding-top: 7px; font-size: 12px; color: var(--secondary); gap: 14px }
  .pager .hint { margin-right: auto; color: var(--muted) }
  .step { height: 28px; padding: 0 7px; border-radius: 6px }
  .pager .link[aria-pressed=true] { color: var(--tide-warning) }
  dialog {
    margin: auto; width: min(460px, 94vw); max-height: 92vh; padding: 12px 20px;
    font-size: 13px; overflow: auto; scrollbar-width: thin; overscroll-behavior: contain;
  }
  @media (min-width: 780px) {
    dialog.with-usage[open] {
      display: grid; width: min(740px, 92vw); gap: 0 24px;
      grid-template-columns: minmax(0, .93fr) minmax(0, 1.07fr);
    }
    .with-usage > header, .with-usage .identity { grid-column: 1 / -1 }
    .with-usage .pricing, .with-usage .unpriced { grid-area: 4 / 2 }
    .with-usage .latency { grid-area: 4 / 1 }
    .with-usage > dl { grid-template-columns: 96px minmax(0, 1fr); column-gap: 9px; align-content: start }
    .with-usage .unpriced { padding: 12px 0; border-top: 1px solid var(--line) }
  }
  @media (max-height: 700px) {
    dialog dl { padding-block: 9px; row-gap: 5px }
    dialog .identity { padding-block: 6px }
  }
  dialog::backdrop { background: #09091275 }
  dialog > header { position: sticky; top: -12px; padding: 3px 0; background: var(--paper); z-index: 1 }
  h2 { font-size: var(--fs-title); margin: 0 }
  .identity { padding: 10px 0 }
  .identity .result { margin-left: auto }
  dl { display: grid; grid-template-columns: 112px minmax(0, 1fr); margin: 0; padding: 12px 0; row-gap: 7px; border-top: 1px solid var(--line) }
  :global(html:lang(en)) .with-usage > dl { grid-template-columns: 116px minmax(0, 1fr) }
  dt { color: var(--secondary) }
  dd { margin: 0; overflow-wrap: anywhere }
  dd .link { max-width: 100%; white-space: normal; text-align: left; overflow-wrap: anywhere }
  @container monitor (max-width: 1030px) {
    .log-tools { grid-template-areas: "filters filters" "status display"; padding-block: 8px; gap: 6px; }
    .toolbar { gap: 6px; }
    .toolbar .search { max-width: none; }
    .dated .toolbar :global([data-filter="model"]) { width: 130px; }
    .presentation { gap: 6px; }
    .pager { gap: 10px; font-size: 12px }
  }
  @container monitor (max-width: 885px) {
    .diagnostics { gap: 1px }
    .diagnostics button { padding-inline: 6px }
    .trace { gap: 9px }
    .trace-summary { display: none }
    .summary { --number: 17px }
    table { --time-width: 83px }
    .agent { max-width: 114px; gap: 5px; overflow: hidden }
    .model { max-width: 115px }
    button.model.with-effort { max-width: 119px; flex-direction: column; align-items: start; gap: 1px; }
    .model-text { max-width: 100%; line-height: 15px; }
    .compact button.model.with-effort { flex-direction: row; gap: 4px; }
    .compact .with-effort :global(.effort-badge:has(svg) > span) { display: none; }
    .with-effort + .response-model { display: none; }
    td, th { padding-inline: 5px }
    .col-time { padding-left: 10px }
    .picker { gap: 4px }
    .hint { display: none }
    .pager .link { margin-right: auto }
  }
  @media (max-height: 680px) {
    .summary { padding-block: 10px }
    .log-tools { padding-block: 7px }
    .pager { padding-top: 8px }
  }
</style>
