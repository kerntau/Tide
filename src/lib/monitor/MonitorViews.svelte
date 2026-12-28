<script lang="ts">
  import Mark from "./Mark.svelte";
  import { alertText, msg } from "../i18n/desktop.js";
  import "./monitor.css";
  import type { TimeWindow } from "../components/timeWindow.js";
  import HistoryModels from "./HistoryModels.svelte";
  import RequestLog from "./RequestLog.svelte";
  import AgentOverview from "./AgentOverview.svelte";
  import LiveMonitor from "./LiveMonitor.svelte";
  import Heatmap from "./Heatmap.svelte";
  import Trend from "./Trend.svelte";
  import {
    fmtMemory,
    fmtCompact,
    fmtCost,
    fmtInt,
    type Currency,
    type RequestWindow,
    totalTokens,
    type Snapshot,
  } from "./types";

  type MonitorPage = "agents" | "live" | "requests" | "history";
  type Range = "hour" | "today" | "all";

  let { snapshot, currency, page, navigate, custom, splitProviders, background }: {
    background: boolean;
    custom: boolean;
    splitProviders: boolean;
    snapshot: Snapshot;
    currency: Currency;
    page: MonitorPage | "dashboard";
    navigate: (page: MonitorPage) => void;
  } = $props();

  let range = $state<Range>("all");
  let historyWindow = $state<TimeWindow | null>(null);
  let calendarWindow = $state<TimeWindow | null>(null);

  // 从热力图选自然日时同步模型表，模型表仍可单独缩小到分钟。
  function setDates(window: TimeWindow | null) {
    calendarWindow = historyWindow = window;
    range = "all";
  }
  let selected = $state("");
  let liveAgent = $state("");
  let period = $state("recent");
  let requestLog: ReturnType<typeof RequestLog>;

  /** 从悬浮球的总吞吐量进入，清除之前的单一来源筛选。 */
  export function showAllLive() {
    liveAgent = "";
    navigate("live");
  }

  /** 在明细中展示指定 Agent 的完整会话。 */
  export function openSession(id: string, agent: string) {
    requestLog.filterSession(id, agent);
    navigate("requests");
  }

  function openHistory(day: string, agent = selected) {
    requestLog.filterDay(day, agent);
    navigate("requests");
  }

  function openModel(name: string, provider?: string | null, agent = selected) {
    const model = provider ? name + " · " + provider : name;
    if (historyWindow) {
      const [since, until] = historyWindow;
      requestLog.filterWindow({ since, until, agent, model, bucket: "custom" });
    } else {
      requestLog.filterModel(model, agent, range);
    }
    navigate("requests");
  }

  /** 将看板或实时图表选中的精确时段传给请求明细。 */
  export function openWindow(scope: RequestWindow) {
    requestLog.filterWindow(scope);
    navigate("requests");
  }

  function openMinute(minute: number) {
    openWindow({ since: minute, until: minute + 60, agent: liveAgent });
  }

  /** 快捷操作可直接定位异常或等待搜索输入。 */
  export function inspectRequests(issue = "", term = "") {
    requestLog.inspect(issue, term);
    navigate("requests");
  }

  let agents = $derived(
    snapshot.agents.filter((agent) =>
      agent.parser && (custom || agent.running || agent.all.messages > 0 || agent.last_activity != null),
    ).sort(
      (a, b) =>
        Number(b.running) - Number(a.running) ||
        totalTokens(b.today) - totalTokens(a.today) ||
        totalTokens(b.all) - totalTokens(a.all),
    ),
  );
  let alerts = $derived(
    agents.flatMap((a) =>
      a.alerts.map((item) => ({ agent: a.name, id: a.id, text: alertText(item) })),
    ),
  );
  let processes = $derived(agents.flatMap((agent) => agent.process_details));
  let memory = $derived(processes.reduce((sum, row) => sum + row.memory_bytes, 0));
  let cpu = $derived(processes.length && processes.every((row) => row.cpu_percent != null)
    ? processes.reduce((sum, row) => sum + (row.cpu_percent ?? 0), 0).toFixed(1) + "%"
    : "—");
  let working = $derived(snapshot.active_sessions.filter((row) => ["working", "tool"].includes(row.activity)).length);
  let issues = $derived(snapshot.performance.reduce((sum, row) => sum + row.errors, 0));
  let waiting = $derived([...snapshot.active_sessions, ...snapshot.inactive_sessions].filter(
    (row) => row.activity === "waiting",
  ).length);
  let todayTokens = $derived(totalTokens(snapshot.totals.today));
</script>

<div hidden={page === "dashboard"} class="monitor-views"
  class:log-view={page === "requests"} class:live-view={page === "live"}
  class:agent-view={page === "agents"} class:history-view={page === "history"}>
  <section class="requests" hidden={page !== "requests"}>
    <RequestLog {splitProviders} bind:this={requestLog} visible={!background && page === "requests"} {snapshot} {currency} />
  </section>
  {#if page === 'agents'}
    <AgentOverview {snapshot} {agents} {currency} {openSession} {openWindow} openAgent={(id) => openHistory('', id)} />
  {:else if page === 'live'}
    {#if alerts.length}
      <details class="alerts panel">
        <summary>{msg("查看 {0} 条运行提示", alerts.length)}</summary>
        <ul>
          {#each alerts as alert}
            <li><Mark id={alert.id} size={14} /> <b>{alert.agent}</b> · {alert.text}</li>
          {/each}
        </ul>
      </details>
    {/if}
    <section class="panel readings overview" aria-label={msg("总览")}>
      <div>
        <span>{msg("运行中 Agent")}</span>
        <strong>{agents.filter((agent) => agent.running).length}<small> / {agents.length}</small></strong>
        <p>{msg("{0} 个进程", processes.length)} · CPU {cpu} · <span>{fmtMemory(memory)}</span></p>
      </div>
      <div>
        <span title={msg("近 60 秒有活动的会话")}>{msg("活跃会话")}
          {#if issues}<span class="issues">{msg("近 10 分钟 {0} 条异常", issues)}</span>{/if}
        </span>
        <strong>{snapshot.totals.sessions}</strong>
        <p>{msg("{0} 个处理中", working)} · {msg("{0} 个待确认", waiting)}</p>
      </div>
      <div>
        <span>{msg("输出吞吐量")}</span>
        <strong>{snapshot.totals.throughput.toFixed(1)}<small> tok/s</small></strong>
        <p>{msg("近 60 秒平均，含推理")}</p>
      </div>
      <div>
        <span>{msg("今日 Token")}</span>
        <strong title={fmtInt(todayTokens) + msg(" Token")}>
          {fmtCompact(todayTokens)}
          {#if snapshot.totals.today.cost != null}<small>{msg("约")} {fmtCost(snapshot.totals.today.cost, currency)}</small>{/if}
        </strong>
        <p>{msg("输入")} {fmtCompact(snapshot.totals.today.input)} {msg("· 输出")} {fmtCompact(snapshot.totals.today.output)}<span class="cache-read"> {msg("· 缓存读")} {fmtCompact(snapshot.totals.today.cache_read)}</span></p>
      </div>
    </section>

    <LiveMonitor {snapshot} {agents} {currency} {openSession} {openWindow} bind:selected={liveAgent} />
    <Trend {agents} {openMinute} agent={liveAgent} buckets={liveAgent ? agents.find((a) => a.id === liveAgent)?.trend ?? [] : snapshot.trend} />
  {:else if page === 'history'}
    <Heatmap {snapshot} {agents} {currency} bind:selected bind:period {calendarWindow} {setDates} {openHistory} {openWindow} />
    <HistoryModels {snapshot} {agents} {currency} {selected} {openModel} {splitProviders} bind:range bind:historyWindow />
  {/if}
</div>
