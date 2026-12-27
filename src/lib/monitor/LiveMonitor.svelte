<script lang="ts">
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";
  import {
    activityLabels, agentName, fmtAgo, fmtCompact, fmtCost, fmtDuration, fmtLatency,
    fmtMemory, fmtPercent, totalTokens, type AgentSnapshot, type Snapshot, type Timing, type Currency,
  } from "./types";

  let { snapshot, agents, currency, openSession, selected = $bindable() }: {
    selected: string;
    snapshot: Snapshot;
    agents: AgentSnapshot[];
    currency: Currency;
    openSession: (session: string, agent: string) => void;
  } = $props();
  const tabs = ["会话", "进程", "性能", "Agent"] as const;
  let tab = $state<(typeof tabs)[number]>("会话");
  let showHistory = $state(false);
  let selectedAgents = $derived(agents.filter((agent) => !selected || agent.id === selected));
  let recent = $derived(snapshot.inactive_sessions.filter((row) =>
    showHistory || ["waiting", "quiet", "working", "tool"].includes(row.activity),
  ));
  let sessions = $derived([...snapshot.active_sessions, ...recent].filter((row) => !selected || row.agent === selected));
  let processes = $derived(selectedAgents.flatMap((agent) => agent.process_details.map((row) => ({ ...row, agent: agent.id }))));
  let performance = $derived(snapshot.performance.filter((row) => !selected || row.agent === selected));

  function samples(value: Timing) {
    if (!value.samples) return "日志未提供此项耗时";
    return value.samples + " 个样本，其中 " + (value.estimated ?? 0) + " 个按会话时间估算";
  }
</script>

<section class="panel live" aria-label="实时监控">
  <div class="panel-head">
    <div class="seg" role="group" aria-label="监控视图">
      {#each tabs as name}
        <button class={{ on: tab === name }} aria-pressed={tab === name} onclick={() => (tab = name)}>{name}</button>
      {/each}
    </div>
    <div class="filters">
      {#if tab === '会话'}
        <label><input type="checkbox" bind:checked={showHistory} />包含近 1 小时会话</label>
      {/if}
      <select bind:value={selected} aria-label="筛选 Agent">
        <option value="">全部 Agent</option>
        {#each agents as agent (agent.id)}
          <option value={agent.id}>{agent.name}</option>
        {/each}
      </select>
    </div>
  </div>

  {#if tab === '会话'}
    <div class="session-list">
      {#each sessions as row (row.agent + ':' + row.id)}
        <details>
          <summary>
            <Mark id={row.agent} name={agentName(row.agent)} />
            <div class="grow">
              <div class="row-title">
                <b>{row.project || agentName(row.agent)}</b>
                <span class={['status', {
                  warning: ['quiet', 'waiting', 'retry', 'limited'].includes(row.activity),
                  failed: ['error', 'timeout', 'interrupted'].includes(row.activity),
                  ok: ['tool', 'working', 'active'].includes(row.activity),
                }]}>
                  {activityLabels[row.activity]}
                </span>
              </div>
              <div class="row-sub" title={row.id}>
                {row.project ? agentName(row.agent) + ' · ' : ''}{row.model || '未知模型'} · {row.id.slice(0, 8)}
              </div>
            </div>
            <div class="session-stats pid">
              <span>PID {row.pid ?? '—'}</span><small>{row.provider ?? '未知供应商'}</small>
            </div>
            <div class="session-stats">
              <b>{row.throughput.toFixed(1)} tok/s</b><small>{fmtAgo(row.last_activity, snapshot.now)}</small>
            </div>
            <div class="session-stats cost">
              <span>{fmtCompact(totalTokens(row.today))} tok</span><small>今日 {fmtCost(row.today.cost, currency)}</small>
            </div>
            <span class="chevron" aria-hidden="true"><Icon name="right" size={15} /></span>
          </summary>
          <div class="detail">
            <span class="wide">会话 <code>{row.id}</code>
              {#if row.has_requests ?? snapshot.requests.some((request) => request.agent === row.agent && request.session === row.id)}
                <button class="session-link" onclick={() => openSession(row.id, row.agent)}>查看会话请求 →</button>
              {/if}
            </span>
            <span>供应商 {row.provider ?? '—'}</span>
            <span>{row.pid ? '日志持有进程 ' + row.pid : '未确认关联进程'}</span>
            <span>会话活动跨度 {fmtDuration(row.last_activity - row.first_activity)}</span>
            <span>最近首 Token {fmtLatency(row.first_token_ms)}</span>
            <span>最近请求 {fmtLatency(row.latency_ms)}</span>
            <span>最近整轮 {fmtLatency(row.turn_ms)}</span>
            <span class="wide">今日输入 {fmtCompact(row.today.input)} · 输出 {fmtCompact(row.today.output)} · 缓存读 {fmtCompact(row.today.cache_read)} · 缓存写 {fmtCompact(row.today.cache_write)}</span>
          </div>
        </details>
      {:else}
        <div class="empty">
          <b>当前范围内没有会话</b>
          {#if !showHistory && snapshot.inactive_sessions.some(row => !selected || row.agent === selected)}
            <button class="session-link" onclick={() => showHistory = true}>查看近 1 小时的会话</button>
          {:else if selected}
            <button class="session-link" onclick={() => selected = ""}>查看全部 Agent</button>
          {:else}
            <p>本机会话有新活动时会自动显示。</p>
          {/if}
        </div>
      {/each}
    </div>
    {#if sessions.length}
      <p class="note">会话状态取自本地日志。处理或工具调用超过 2 分钟无新事件时，会标为长时间无更新。</p>
    {/if}
  {:else if tab === '进程'}
    <div class="table-wrap">
      <table>
        <thead><tr><th>Agent</th><th>PID</th><th>父 PID</th><th class="num">子进程</th><th class="num">CPU</th><th class="num">内存</th><th class="num">TCP 连接</th><th class="num">运行时长</th></tr></thead>
        <tbody>
          {#each processes as row (row.pid)}
            <tr>
              <td>{agentName(row.agent)}</td><td>{row.pid}</td><td>{row.parent_pid ?? '—'}</td><td class="num">{row.child_count}</td>
              <td class="num">{row.cpu_percent == null ? '—' : row.cpu_percent.toFixed(1) + '%'}</td>
              <td class="num">{fmtMemory(row.memory_bytes)}</td><td class="num">{row.tcp_connections ?? '—'}</td>
              <td class="num">{row.started_at ? fmtDuration(snapshot.now - row.started_at) : '—'}</td>
            </tr>
          {:else}
            <tr><td colspan="8" class="empty">未检测到匹配的进程</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="note">CPU 按整机占比计算，首次采样后显示。TCP 统计已建立的 IPv4 和 IPv6 连接。</p>
  {:else if tab === '性能'}
    <div class="table-wrap">
      <table>
        <thead><tr><th>{performance.some((row) => row.provider) ? "模型 / 供应商" : "模型"}</th><th>Agent</th><th class="num">tok/s</th><th class="num">费用/分</th><th class="num">首 Token</th><th class="num">请求</th><th class="num">整轮</th><th class="num">成功率</th><th class="num">错误</th><th class="num">重试</th><th class="num">限流</th><th class="num">超时</th><th class="num" title="耗时达到 30 秒的请求">慢请求</th></tr></thead>
        <tbody>
          {#each performance as row}
            <tr>
              <td><b>{row.model || '未知模型'}</b>{#if row.provider}<div class="row-sub">{row.provider}</div>{/if}</td>
              <td>{agentName(row.agent)}</td><td class="num">{row.throughput.toFixed(1)}</td>
              <td class={['num', { warning: row.cost_spike }]} title={'此前 9 分钟平均每分钟 ' + fmtCost(row.prior_cost_per_minute, currency)}>
                {fmtCost(row.cost_per_minute, currency)}{row.cost_spike ? ' ↑' : ''}
              </td>
              {#each [row.first_token, row.latency, row.turn] as timing}
                <td class="num" title={samples(timing)}>{timing.estimated ? '≈' : ''}{fmtLatency(timing.mean_ms)}</td>
              {/each}
              <td class="num" title={'明确报告结果的请求数 ' + row.outcomes}>{fmtPercent(row.success_rate)}</td>
              {#each [row.errors, row.retries, row.limited, row.timeouts, row.slow] as count}
                <td class={['num', { failed: count > 0 }]}>{count}</td>
              {/each}
            </tr>
          {:else}
            <tr><td colspan="13" class="empty">近 10 分钟没有性能样本</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="note">吞吐量与费用取近 60 秒，其他指标取近 10 分钟。悬停查看样本量。</p>
  {:else}
    <div class="agent-list">
      {#each selectedAgents as agent (agent.id)}
        <div class={['agent-row', { off: !agent.running }]}>
          <Mark id={agent.id} name={agent.name} />
          <div class="grow">
            <div class="row-title"><b>{agent.name}</b>
              <span class={['status', { ok: agent.running }]}>{agent.processes ? '运行中' : agent.sessions ? '近期活跃' : '未运行'}</span>
            </div>
            <div class="row-sub">{agent.processes} 个进程 · {agent.sessions} 个活跃会话 · {agent.throughput.toFixed(1)} tok/s</div>
            <div class="chips">
              {#each agent.models.slice(0, 4) as model (JSON.stringify([model.model, model.provider]))}
                <span class="chip" title={'今日 ' + fmtCompact(totalTokens(model.today)) + ' tok'}>{model.model}{model.provider ? " · " + model.provider : ""}</span>
              {/each}
            </div>
          </div>
          <div class="agent-stats">
            <b>{fmtCompact(totalTokens(agent.today))}</b>
            <small>今日 · {fmtCost(agent.today.cost, currency)}</small>
            <small>累计 {fmtCompact(totalTokens(agent.all))}</small>
          </div>
        </div>
      {:else}
        <div class="empty">等待本地 Agent 启动或写入会话</div>
      {/each}
    </div>
  {/if}
</section>
