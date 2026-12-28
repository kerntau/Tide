<script lang="ts">
  import EffortBadge from "./EffortBadge.svelte";
  import RequestLink from "./RequestLink.svelte";
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";
  import { displayModel, hitRate, modelName, modelWithoutEffort } from "./requestLog";
  import {
    activityLabels, agentName, fmtAgo, fmtCompact, fmtCost, fmtDuration, fmtLatency,
    fmtMemory, fmtPercent, totalTokens, type AgentSnapshot, type Snapshot, type Timing, type Currency, type RequestWindow, type PerformanceRow,
  } from "./types";

  let { snapshot, agents, currency, openSession, openWindow, selected = $bindable() }: {
    selected: string;
    snapshot: Snapshot;
    agents: AgentSnapshot[];
    currency: Currency;
    openSession: (session: string, agent: string) => void;
    openWindow: (scope: RequestWindow) => void;
  } = $props();
  const tabs = $derived([
    ["sessions", msg("会话列表")],
    ["processes", msg("进程")],
    ["performance", msg("性能")],
    ["agents", msg("Agent 列表")],
  ] as const);
  let tab = $state<(typeof tabs)[number][0]>("sessions");
  let showHistory = $state(false);
  let selectedAgents = $derived(agents.filter((agent) => !selected || agent.id === selected));
  let recent = $derived(snapshot.inactive_sessions.filter((row) =>
    showHistory || ["waiting", "quiet", "working", "tool"].includes(row.activity),
  ));
  let sessions = $derived([...snapshot.active_sessions, ...recent].filter((row) => !selected || row.agent === selected));
  let processes = $derived(selectedAgents.flatMap((agent) => agent.process_details.map((row) => ({ ...row, agent: agent.id }))));
  let performance = $derived(snapshot.performance.filter((row) => !selected || row.agent === selected));

  const diagnostics = $derived([
    ["errors", "failed", msg("异常")], ["retries", "retry", msg("重试")], ["limited", "limited", msg("限流")],
    ["timeouts", "timeout", msg("超时")], ["slow", "slow", msg("慢请求")],
  ] as const);

  function inspect(row: PerformanceRow, issue = "", seconds = 600) {
    openWindow({
      since: snapshot.now - seconds + 1, until: snapshot.now + 1, agent: row.agent,
      model: row.provider ? row.model + " · " + row.provider : row.model, issue,
    });
  }

  function samples(value: Timing) {
    if (!value.samples) return msg("日志未提供此项耗时");
    return msg("{0} 个样本，其中 {1} 个按会话时间估算", value.samples, value.estimated ?? 0);
  }
</script>

<section class="panel live" aria-label={msg("实时监控")}>
  <div class="panel-head">
    <div class="seg" role="group" aria-label={msg("监控视图")}>
      {#each tabs as [name, label] (name)}
        <button class={{ on: tab === name }} aria-pressed={tab === name} onclick={() => (tab = name)}>{label}</button>
      {/each}
    </div>
    <div class="filters">
      {#if tab === 'sessions'}
        <label><input type="checkbox" bind:checked={showHistory} />{msg("包含近 1 小时会话")}</label>
      {/if}
      <select bind:value={selected} aria-label={msg("筛选 Agent")}>
        <option value="">{msg("全部 Agent")}</option>
        {#each agents as agent (agent.id)}
          <option value={agent.id}>{agent.name}</option>
        {/each}
      </select>
    </div>
  </div>

  {#if tab === 'sessions'}
    <div class="session-list">
      {#each sessions as row (row.agent + ':' + row.id)}
        <div class="session-entry">
          <details ontoggle={(event) => {
            if (event.currentTarget.open) event.currentTarget.scrollIntoView({ block: "nearest" });
          }}>
            <summary>
              <span class="session-start">
                <span class="chevron" aria-hidden="true"><Icon name="right" size={14} /></span>
                <Mark id={row.agent} size="tile" />
              </span>
              <div class="grow">
                <div class="row-title">
                  <b>{row.project || agentName(row.agent)}</b>
                  <span class={['status', {
                    warning: ['quiet', 'waiting', 'retry', 'limited'].includes(row.activity),
                    failed: ['error', 'timeout', 'interrupted'].includes(row.activity),
                    ok: ['tool', 'working', 'active'].includes(row.activity),
                  }]}>
                    {msg(activityLabels[row.activity])}
                  </span>
                </div>
                <div class="row-sub" title={row.id}>
                  {row.project ? agentName(row.agent) + ' · ' : ''}{row.last_request ? modelWithoutEffort(displayModel(row.last_request), row.last_request.effort) : modelName(row.model) || msg("未知模型")}
                  {#if row.last_request?.effort}<EffortBadge value={row.last_request.effort} compact />{/if}
                  · {row.id.slice(0, 8)}
                </div>
              </div>
              <div class="session-stats pid">
                {#if row.pid}<span>PID {row.pid}</span>{/if}
                {#if row.provider}<span title={row.provider}>{localModelLabel(row.provider)}</span>{/if}
              </div>
              <div class="session-stats cache" title={msg("近 60 秒，缓存读取量占全部输入的比例")}>
                <b>{hitRate(row.minute)}</b><small>{msg("缓存命中")}</small>
              </div>
              <div class="session-stats context" title={row.context ? fmtCompact(row.context.used) + " / " + fmtCompact(row.context.limit) + msg(" Token") : msg("会话未提供上下文窗口信息")}>
                <b>{row.context ? fmtPercent(row.context.used / row.context.limit) : "—"}</b>
                <small>{row.context && row.agent === "antigravity" ? msg("上下文估计") : msg("上下文")}</small>
              </div>
              <div class="session-stats" title={msg("近 60 秒平均输出速度")}>
                <b>{row.throughput.toFixed(1)} tok/s</b><small>{fmtAgo(row.last_activity, snapshot.now)}</small>
              </div>
              <div class="session-stats cost">
                <span>{fmtCompact(totalTokens(row.today))} tok</span><small>{msg("今日")} {fmtCost(row.today.cost, currency)}</small>
              </div>
            </summary>
            <div class="detail">
              <span class="wide">{msg("会话")} <code>{row.id}</code></span>
              <span>{msg("供应商")} {row.provider ? localModelLabel(row.provider) : "—"}</span>
              <span>{row.pid ? msg("日志持有进程 ") + row.pid : msg("未确认关联进程")}</span>
              <span>{msg("会话活动跨度")} <b>{fmtDuration(row.last_activity - row.first_activity)}</b></span>
              <span>{msg("最近首 Token")} <b title={row.first_token_ms == null ? undefined : row.first_token_ms + " ms"}>{fmtLatency(row.first_token_ms)}</b></span>
              <span>{msg("最近请求")} <b title={row.latency_ms == null ? undefined : row.latency_ms + " ms"}>{fmtLatency(row.latency_ms)}</b></span>
              <span>{msg("最近整轮")} <b title={row.turn_ms == null ? undefined : row.turn_ms + " ms"}>{fmtLatency(row.turn_ms)}</b></span>
              <div class="wide session-usage">
                <span>{msg("今日输入")} <b>{fmtCompact(row.today.input)}</b></span>
                <span>{msg("输出")} <b>{fmtCompact(row.today.output)}</b></span>
                <span>{msg("缓存读取")} <b>{fmtCompact(row.today.cache_read)}</b></span>
                <span>{msg("缓存写入")} <b>{fmtCompact(row.today.cache_write)}</b></span>
              </div>
            </div>
          </details>
          {#if row.has_requests}
            <RequestLink scope={(row.project || agentName(row.agent)) + " · " + row.id.slice(0, 8)}
              onclick={() => openSession(row.id, row.agent)} />
          {/if}
        </div>
      {:else}
        <div class="empty">
          <b>{msg("当前范围内没有会话")}</b>
          {#if !showHistory && snapshot.inactive_sessions.some(row => !selected || row.agent === selected)}
            <button class="session-link" onclick={() => showHistory = true}>{msg("查看近 1 小时的会话")}</button>
          {:else if selected}
            <button class="session-link" onclick={() => selected = ""}>{msg("查看全部 Agent")}</button>
          {:else}
            <p>{msg("本机会话有新活动时会自动显示。")}</p>
          {/if}
        </div>
      {/each}
    </div>
    {#if sessions.length}
      <p class="note">{msg("会话状态取自本地日志。处理或工具调用超过 2 分钟无新事件时，会标为长时间无更新。")}</p>
    {/if}
  {:else if tab === 'processes'}
    <div class="table-wrap">
      <table>
        <thead><tr><th>Agent</th><th>PID</th><th>{msg("父 PID")}</th><th class="num">{msg("子进程")}</th><th class="num">CPU</th><th class="num">{msg("内存")}</th><th class="num">{msg("TCP 连接")}</th><th class="num">{msg("运行时长")}</th></tr></thead>
        <tbody>
          {#each processes as row (row.pid)}
            <tr>
              <td><span class="agent-label"><Mark id={row.agent} />{agentName(row.agent)}</span></td><td>{row.pid}</td><td>{row.parent_pid ?? '—'}</td><td class="num">{row.child_count}</td>
              <td class="num">{row.cpu_percent == null ? '—' : row.cpu_percent.toFixed(1) + '%'}</td>
              <td class="num">{fmtMemory(row.memory_bytes)}</td><td class="num">{row.tcp_connections ?? '—'}</td>
              <td class="num">{row.started_at ? fmtDuration(snapshot.now - row.started_at) : '—'}</td>
            </tr>
          {:else}
            <tr><td colspan="8" class="empty">{msg("未检测到匹配的进程")}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="note">{msg("CPU 按整机占比计算，首次采样后显示。TCP 统计已建立的 IPv4 和 IPv6 连接。")}</p>
  {:else if tab === 'performance'}
    <div class="table-wrap">
      <table>
        <thead><tr><th>{performance.some((row) => row.provider) ? msg("模型 / 供应商") : msg("模型")}</th><th>Agent</th><th class="num">tok/s</th><th class="num">{msg("费用/分")}</th><th class="num">{msg("首 Token")}</th><th class="num">{msg("请求")}</th><th class="num">{msg("整轮")}</th><th class="num">{msg("成功率")}</th>{#each diagnostics as [,,label]}<th class="num">{label}</th>{/each}</tr></thead>
        <tbody>
          {#each performance as row}
            <tr>
              <td><button class="session-link" title={msg("查看近 10 分钟的请求")} onclick={() => inspect(row)}>{modelName(row.model) || msg("未知模型")}</button>{#if row.provider}<div class="row-sub">{localModelLabel(row.provider)}</div>{/if}</td>
              <td><span class="agent-label"><Mark id={row.agent} />{agentName(row.agent)}</span></td><td class="num">{row.throughput.toFixed(1)}</td>
              <td class={['num', { warning: row.cost_spike }]} title={msg("此前 9 分钟平均每分钟 ") + fmtCost(row.prior_cost_per_minute, currency)}>
                {#if row.cost_spike}
                  <button title={msg("查看费用突增时段的请求")} onclick={() => inspect(row, "", 60)}>{fmtCost(row.cost_per_minute, currency)} ↑</button>
                {:else}{fmtCost(row.cost_per_minute, currency)}{/if}
              </td>
              {#each [row.first_token, row.latency, row.turn] as timing}
                <td class="num" title={samples(timing)}>{timing.estimated ? '≈' : ''}{fmtLatency(timing.mean_ms)}</td>
              {/each}
              <td class="num" title={msg("明确报告结果的请求数 ") + row.outcomes}>{fmtPercent(row.success_rate)}</td>
              {#each diagnostics as [field, kind, label]}
                <td class="num">
                  {#if row[field]}
                    <button class="issue-count" class:slow={kind === "slow"}
                      aria-label={msg("{0} · 查看 {1} 条{2}", row.model, row[field], label)}
                      onclick={() => inspect(row, kind)}>{row[field]}</button>
                  {:else}<span class="zero">0</span>{/if}
                </td>
              {/each}
            </tr>
          {:else}
            <tr><td colspan="13" class="empty">{msg("近 10 分钟没有性能样本")}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="note">{msg("吞吐量和费用为近 60 秒数据，其余指标取近 10 分钟。点击模型或异常次数可查看请求。")}</p>
  {:else}
    <div class="agent-list">
      {#each selectedAgents as agent (agent.id)}
        <div class={['agent-row', { off: !agent.running }]}>
          <Mark id={agent.id} size="tile" />
          <div class="grow">
            <div class="row-title"><b>{agent.name}</b>
              <span class={['status', { ok: agent.running }]}>{agent.processes ? msg("运行中") : agent.sessions ? msg("近期活跃") : msg("未运行")}</span>
            </div>
            <div class="row-sub">{msg("{0} 个进程", agent.processes)} · {msg("{0} 个活跃会话", agent.sessions)} · {agent.throughput.toFixed(1)} tok/s</div>
            <div class="chips">
              {#each agent.models.slice(0, 4) as model (JSON.stringify([model.model, model.provider]))}
                <span class="chip" title={msg("今日 ") + fmtCompact(totalTokens(model.today)) + ' tok'}>{localModelLabel(model.model)}{model.provider ? " · " + localModelLabel(model.provider) : ""}</span>
              {/each}
            </div>
          </div>
          <div class="agent-stats">
            <b>{fmtCompact(totalTokens(agent.today))}</b>
            <small>{msg("今日 ·")} {fmtCost(agent.today.cost, currency)}</small>
            <small>{msg("累计")} {fmtCompact(totalTokens(agent.all))}</small>
          </div>
        </div>
      {:else}
        <div class="empty">{msg("等待本地 Agent 启动或写入会话")}</div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .agent-label { display: inline-flex; align-items: center; gap: 7px; white-space: nowrap; vertical-align: middle }
  .pid span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
  .issue-count { min-width: 24px; padding: 2px 6px; font-weight: 600; border-radius: 5px; color: var(--red); background: color-mix(in srgb, currentColor 8%, transparent); }
  .issue-count.slow { color: var(--amber); }
  .issue-count:hover { background: color-mix(in srgb, currentColor 15%, transparent); }
  .zero { color: var(--muted); }
  @container monitor (max-width: 1000px) {
    .session-list .session-stats.pid { display: none; }
  }
  @container monitor (max-width: 790px) {
    .session-list .session-stats.cost { display: none; }
  }
</style>
