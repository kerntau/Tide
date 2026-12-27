<script lang="ts">
  import "./monitor.css";
  import { modelColor } from "../utils/format";
  import RequestLog from "./RequestLog.svelte";
  import AgentOverview from "./AgentOverview.svelte";
  import LiveMonitor from "./LiveMonitor.svelte";
  import { hitRate, modelName } from "./requestLog";
  import Heatmap from "./Heatmap.svelte";
  import Trend from "./Trend.svelte";
  import {
    agentName,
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
  let selected = $state("");
  let liveAgent = $state("");
  let period = $state("recent");
  let requestLog: ReturnType<typeof RequestLog>;

  /** 在明细中展示指定 Agent 的完整会话。 */
  export function openSession(id: string, agent: string) {
    requestLog.filterSession(id, agent);
    navigate("requests");
  }

  function openHistory(day: string, agent = selected) {
    requestLog.filterDay(day, agent);
    navigate("requests");
  }

  function openModel(name: string, source?: string | null) {
    requestLog.filterModel(source ? name + " · " + source : name, selected, range);
    navigate("requests");
  }

  function openWindow(scope: RequestWindow) {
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
  let models = $derived.by(() => {
    const source = selected ? snapshot.agents.find((agent) => agent.id === selected) : snapshot;
    return (source?.models ?? [])
      .map((m) => ({ ...m, usage: m[range] }))
      .filter((m) => m.usage.messages > 0 || totalTokens(m.usage) > 0)
      .sort(
        (a, b) =>
          totalTokens(b.usage) - totalTokens(a.usage) || a.model.localeCompare(b.model),
      );
  });
  let rangeTotal = $derived(models.reduce((sum, m) => sum + totalTokens(m.usage), 0));
  let alerts = $derived(
    agents.flatMap((a) =>
      a.alerts.map((text) => ({ agent: a.name, text })),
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
  const ranges = [["hour", "近 1 小时"], ["today", "今日"], ["all", "全部"]] as const;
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
        <summary>查看 {alerts.length} 条运行提示</summary>
        <ul>
          {#each alerts as alert}
            <li><b>{alert.agent}</b> · {alert.text}</li>
          {/each}
        </ul>
      </details>
    {/if}
    <section class="panel readings overview" aria-label="总览">
      <div>
        <span>运行中 Agent</span>
        <strong>{agents.filter((agent) => agent.running).length}<small> / {agents.length}</small></strong>
        <p>{processes.length} 个进程 · CPU {cpu} · {fmtMemory(memory)}</p>
      </div>
      <div>
        <span title="近 60 秒有活动的会话">活跃会话
          {#if issues}<span class="issues">近 10 分钟 {issues} 条异常</span>{/if}
        </span>
        <strong>{snapshot.totals.sessions}</strong>
        <p>{working} 个处理中 · {waiting} 个待确认</p>
      </div>
      <div>
        <span>输出吞吐量</span>
        <strong>{snapshot.totals.throughput.toFixed(1)}<small> tok/s</small></strong>
        <p>近 60 秒平均，含推理</p>
      </div>
      <div>
        <span>今日 Token</span>
        <strong title={fmtInt(todayTokens) + " Token"}>
          {fmtCompact(todayTokens)}
          {#if snapshot.totals.today.cost != null}<small>约 {fmtCost(snapshot.totals.today.cost, currency)}</small>{/if}
        </strong>
        <p>输入 {fmtCompact(snapshot.totals.today.input)} · 输出 {fmtCompact(snapshot.totals.today.output)}<span class="cache-read"> · 缓存读 {fmtCompact(snapshot.totals.today.cache_read)}</span></p>
      </div>
    </section>

    <LiveMonitor {snapshot} {agents} {currency} {openSession} {openWindow} bind:selected={liveAgent} />
    <Trend {agents} {openMinute} agent={liveAgent} buckets={liveAgent ? agents.find((a) => a.id === liveAgent)?.trend ?? [] : snapshot.trend} />
  {:else if page === 'history'}
    <Heatmap {snapshot} {agents} bind:selected bind:period {openHistory} />
    <section class="panel history-models">
      <div class="panel-head">
        <div>
          <h2>模型用量</h2>
          <p class="small muted">
            {selected ? agentName(selected) + ' · ' : ''}{models.length} {splitProviders ? "个分组" : "个模型"} · {fmtInt(rangeTotal)} Token · 按官方单价估算
          </p>
        </div>
        <div class="seg" role="group" aria-label="模型用量时间范围">
          {#each ranges as [value, label]}
            <button class:on={range === value} aria-pressed={range === value} onclick={() => range = value}>{label}</button>
          {/each}
        </div>
      </div>
      {#if models.length > 0}
        <div class="table-wrap">
          <table>
            <thead>
              <tr>
                <th>{splitProviders ? "模型 / 供应商" : "模型"}</th>
                {#if !selected && agents.length > 1}<th>Agent</th>{/if}
                <th class="num">总 Token</th>
                <th class="num">用量记录</th>
                <th class="num">输入</th>
                <th class="num">输出</th>
                <th class="num">缓存读</th>
                <th class="num">缓存写</th>
                <th class="num">推理</th>
                <th class="num">命中率</th>
                <th class="num">预估费用</th>
              </tr>
            </thead>
            <tbody>
              {#each models as m (JSON.stringify([m.model, m.provider]))}
                {@const total = totalTokens(m.usage)}
                {@const share = rangeTotal ? total / rangeTotal * 100 : 0}
                <tr>
                  <td>
                    <div class="model-name" title={m.model + " · 占总量 " + share.toFixed(2) + "%"}>
                      <button class="model-link" title={"查看 " + modelName(m.model) + " 的请求"}
                        onclick={() => openModel(m.model, m.provider)}>{modelName(m.model)}</button>
                      {#if m.usage.cost == null && m.agents.includes("claude-desktop") && snapshot.model_hints?.[m.model]}
                        <div class="row-sub" title="本机其他同名请求的返回型号，仅供参考，未计入费用">参考 · {modelName(snapshot.model_hints[m.model])}</div>
                      {/if}
                      {#if m.provider}<div class="row-sub" title={m.provider}>{m.provider}</div>{/if}
                      <span class="bar"><i style:background={modelColor(m.model)} style:width={share + "%"}></i></span>
                    </div>
                  </td>
                  {#if !selected && agents.length > 1}
                    <td>
                      <div class="agent-tags">
                        {#each m.agents as id (id)}<span class="tag">{agentName(id)}</span>{/each}
                      </div>
                    </td>
                  {/if}
                  <td class="num" title={fmtInt(total)}><b>{fmtCompact(total)}</b></td>
                  <td class="num">{fmtInt(m.usage.messages)}</td>
                  <td class="num" title={fmtInt(m.usage.input)}>{fmtCompact(m.usage.input)}</td>
                  <td class="num" title={fmtInt(m.usage.output)}>{fmtCompact(m.usage.output)}</td>
                  <td class="num" title={fmtInt(m.usage.cache_read)}>{fmtCompact(m.usage.cache_read)}</td>
                  <td class="num" title={fmtInt(m.usage.cache_write)}>{fmtCompact(m.usage.cache_write)}</td>
                  <td class="num" title={fmtInt(m.usage.reasoning)}>{fmtCompact(m.usage.reasoning)}</td>
                  <td class="num">{hitRate(m.usage)}</td>
                  <td class="num">{m.usage.cost == null ? "未计价" : fmtCost(m.usage.cost, currency)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <div class="empty">
          <b>{snapshot.backfill.done ? "此时段暂无模型用量" : "正在读取历史会话…"}</b>
          {#if range !== "all"}
            <button class="session-link" onclick={() => range = "all"}>查看全部时段</button>
          {/if}
        </div>
      {/if}
    </section>
  {/if}
</div>

<style>
  .model-link { max-width: 100%; text-align: left; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; color: var(--ink); font-weight: 600; }
  .model-link:hover { color: var(--accent); text-decoration: underline; text-underline-offset: 3px; }
</style>
