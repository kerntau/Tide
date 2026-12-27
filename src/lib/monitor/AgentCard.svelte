<script lang="ts">
  import Mark from "./Mark.svelte";
  import Icon from "./Icon.svelte";
  import LiveTrends from "./LiveTrends.svelte";
  import type { LiveAgent } from "./agentOverview";
  import { hitRatio, hitRate, modelName, displayModel, requestModel, priceBand, formatChineseNumber } from "./requestLog";
  import {
    activityLabels, fmtAgo, fmtCost, fmtDuration, fmtInt, fmtLatency, fmtMemory, fmtPercent,
    totalTokens, type Currency, type Snapshot,
  } from "./types";

  let { card, snapshot, currency, minutes, single, fullWidth, openAgent, openSession }: {
    card: LiveAgent;
    snapshot: Snapshot;
    currency: Currency;
    minutes: number;
    single: boolean;
    fullWidth: boolean;
    openAgent: (agent: string) => void;
    openSession: (session: string, agent: string) => void;
  } = $props();

  let { agent, current, recent, last, waiting } = $derived(card);
  let request = $derived(last?.last_request);
  let primary = $derived(current.find(s => s.activity === "waiting") ?? current.find(s => ["working", "tool"].includes(s.activity)) ?? current[0]);
  let status = $derived(primary ? activityLabels[primary.activity] : "空闲");
  let warning = $derived(waiting || ["limited", "retry", "error", "timeout", "interrupted"].includes(primary?.activity));
  let idle = $derived(!current.length);
  let showIdle = $state(false);
  let expanded = $derived(!idle || showIdle);
  let showSessions = $state<boolean | undefined>(undefined);
  let sessionsOpen = $derived(showSessions ?? single);
  let sessions = $derived(idle ? recent : current);
  let context = $derived(last?.context);
  let ratio = $derived(context ? context.used / context.limit : 0);
  let model = $derived(request && requestModel(request) ? displayModel(request) : last?.model || primary?.model);
  let cacheWindow = $state<"last" | "minute">("last");
  let cache = $derived(cacheWindow === "last" ? request?.usage : agent.minute);
  let hit = $derived(cache ? hitRatio(cache) : null);
  let input = $derived(cache ? cache.input + cache.cache_read + cache.cache_write : 0);
  let processes = $derived(agent.process_details);
  let cpu = $derived(processes.length && processes.every(p => p.cpu_percent != null)
    ? processes.reduce((total, process) => total + (process.cpu_percent ?? 0), 0).toFixed(1) + "%" : "—");
  let memory = $derived(processes.reduce((sum, process) => sum + process.memory_bytes, 0));
  let start = $derived(Math.min(...processes.map(p => p.started_at).filter(ts => ts > 0)));
  let estimated = $derived(request?.estimated ? "≈" : "");
  let lastLabel = $derived(request?.turn_summary ? "最近轮次" : "最近请求");
</script>

<article class="panel" class:fullWidth data-agent={agent.id} aria-label={agent.name + ' 实时指标'}>
  <header>
    <Mark id={agent.id} name={agent.name} />
    <div class="grow">
      <div class="identity">
        <h3>{agent.name}</h3>
        <span class="status" class:ok={!idle && !warning} class:caution={!!warning}>{status}</span>
      </div>
      <p class="subtitle">
        {#if last?.project || primary?.project}{last?.project || primary?.project} · {/if}
        {#if model}{modelName(model)} · {/if}{#if request?.rate}{priceBand(request.rate)} · {/if}{agent.sessions} 个活跃会话
        {#if agent.last_activity} · {fmtAgo(agent.last_activity, snapshot.now)}更新{/if}
      </p>
    </div>
    {#if idle}
      <button class="action" aria-expanded={expanded} onclick={() => showIdle = !showIdle}>{expanded ? '收起' : '展开'}<Icon name="down" size={14} /></button>
    {/if}
    <button class="action detail-link" onclick={() => openAgent(agent.id)}>请求明细 <Icon name="arrow" size={15} /></button>
  </header>

  {#if expanded}
    <div class="indicators">
      <div title="近 60 秒所有会话的输出量除以 60">
        <span>输出吞吐量</span><strong class="accent">{agent.throughput.toFixed(1)} <small>tok/s</small></strong>
      </div>
      <div title="最近一次响应的输出速度，≈ 表示来自会话时间估算">
        <span>生成速度</span><strong>{#if request?.speed != null}{estimated}{request.speed.toFixed(1)} <small>tok/s</small>{:else}—{/if}</strong>
      </div>
      <div><span>首 Token</span><strong>{request?.first_ms != null ? estimated + fmtLatency(request.first_ms) : '—'}</strong></div>
      <div><span>请求耗时</span><strong class={{ caution: (request?.duration_ms ?? 0) >= 30000 }}>{request?.duration_ms != null ? estimated + fmtLatency(request.duration_ms) : '—'}</strong></div>
      <div><span>最近输出</span><strong>{request ? fmtInt(request.usage.output) : '—'} <small>Token</small></strong></div>
      <div title={'近 60 秒估算费用 ' + fmtCost(agent.minute.cost, currency)}><span>每分钟消耗</span><strong>{formatChineseNumber(totalTokens(agent.minute), { decimals: 2 })} <small>Token</small></strong></div>
    </div>
    <div class="visuals">
      <div class="meters">
        <div class="label">
          <h4>缓存命中</h4>
          <div class="seg" role="group" aria-label="缓存统计范围">
            <button class={{ on: cacheWindow === 'last' }} aria-pressed={cacheWindow === 'last'} onclick={() => cacheWindow = 'last'}>{lastLabel}</button>
            <button class={{ on: cacheWindow === 'minute' }} aria-pressed={cacheWindow === 'minute'} onclick={() => cacheWindow = 'minute'}>近 60 秒</button>
          </div>
        </div>
        <div class="gauge" title="缓存读取量占全部输入的比例，包含缓存写入">
          <div class="track">
            <i class="read" style:width={(hit ?? 0) * 100 + '%'}></i>
            <i class="fresh" style:width={input ? (cache!.input / input) * 100 + '%' : '0%'}></i>
            <i class="write" style:width={input ? (cache!.cache_write / input) * 100 + '%' : '0%'}></i>
          </div>
          <b class={{ green: hit != null }}>{cache ? hitRate(cache) : '—'}</b>
        </div>
        <div class="breakdown">
          <span><i class="read"></i>缓存读取 <b>{cache?.messages ? fmtInt(cache.cache_read) : '—'}</b></span>
          <span><i class="fresh"></i>新输入 <b>{cache?.messages ? fmtInt(cache.input) : '—'}</b></span>
          <span><i class="write"></i>缓存写入 <b>{cache?.messages ? fmtInt(cache.cache_write) : '—'}</b></span>
        </div>
        <div class="label context">
          <h4>{agent.id === "antigravity" && context ? "上下文估计" : "上下文占用"}</h4>
          <span>{#if context}{fmtInt(context.used)} / {fmtInt(context.limit)} Token{:else}会话未提供窗口用量{/if}</span>
        </div>
        {#if context}
          <div class="gauge">
            <div class="track"><i class={ratio >= .9 ? 'write' : 'fresh'} style:width={Math.min(100, ratio * 100) + '%'}></i></div>
            <b>{fmtPercent(ratio)}</b>
          </div>
          <p class="remaining">剩余 {fmtInt(Math.max(0, context.limit - context.used))} Token · {last?.project || last?.id.slice(0, 8)}</p>
        {/if}
      </div>
      <LiveTrends samples={agent.samples} now={snapshot.now} {minutes} />
    </div>
  {/if}

  <footer>
    <span>{agent.processes} 个进程</span>
    {#if processes.length}
      <span>CPU <b>{cpu}</b></span><span>内存 <b>{fmtMemory(memory)}</b></span>
      {#if Number.isFinite(start)}<span>已运行 <b>{fmtDuration(snapshot.now - start)}</b></span>{/if}
    {/if}
    <span>今日 <b>{fmtCost(agent.today.cost, currency)}</b></span>
    {#if sessions.length && expanded}
      <button class="action" aria-expanded={sessionsOpen} onclick={() => showSessions = !sessionsOpen}>
        {idle ? '近期会话' : '当前会话'} · {sessions.length} <Icon name="down" size={14} />
      </button>
    {/if}
  </footer>
  {#if sessionsOpen && expanded && sessions.length}
    <div class="table-wrap">
      <table>
        <thead><tr><th>项目 / 会话</th><th>状态</th><th>模型</th><th class="num">吞吐量</th><th class="num">缓存命中</th><th class="num">近 60 秒用量</th><th class="num">今日费用</th><th></th></tr></thead>
        <tbody>
          {#each sessions as row (row.id)}
            <tr>
              <td title={row.id}><b>{row.project || row.id.slice(0, 8)}</b>{#if row.project}<small>{row.id.slice(0, 8)}</small>{/if}</td>
              <td>{activityLabels[row.activity]}</td>
              <td title={row.last_request?.actual ?? row.model ?? ""}>{row.last_request ? displayModel(row.last_request) : modelName(row.model)}</td>
              <td class="num">{row.throughput.toFixed(1)} tok/s</td>
              <td class="num" title={'近 60 秒读取 ' + fmtInt(row.minute.cache_read) + ' · 写入 ' + fmtInt(row.minute.cache_write)}>{hitRate(row.minute)}</td>
              <td class="num">{fmtInt(totalTokens(row.minute))}</td>
              <td class="num">{fmtCost(row.today.cost, currency)}</td>
              <td class="num">{#if row.has_requests ?? row.last_request}<button class="session-link" onclick={() => openSession(row.id, row.agent)}>查看请求 →</button>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</article>

<style>
  article { --accent: var(--agent-color, var(--tide)); display: flex; flex-direction: column; container-type: inline-size; --pad: clamp(11px, 1.2cqw, 16px); font-size: 13px }
  article.fullWidth { grid-column: 1 / -1 }
  header, footer, .identity, .action, .label, .gauge, .track, .breakdown, .breakdown span { display: flex; align-items: center }
  header { gap: 9px; padding: 9px var(--pad); position: relative }
  h3, h4 { margin: 0; font-weight: 620 }
  header :global(.mark) { width: 28px; height: 28px }
  header :global(.mark svg) { width: 24px; height: 24px }
  h3 { font-size: 14px; min-width: 0; overflow: hidden; text-overflow: ellipsis }
  h4 { font-size: 13px }
  .identity { gap: 8px; white-space: nowrap }
  .identity .status { flex-shrink: 0 }
  .subtitle, td { text-overflow: ellipsis; white-space: nowrap; overflow: hidden }
  .subtitle { margin-top: 3px; font-size: 12px; color: var(--muted) }
  .action { gap: 6px; color: var(--accent); font-weight: 550; white-space: nowrap }
  .action:hover { text-decoration: underline }
  .action[aria-expanded=true] :global(svg) { transform: rotate(180deg) }
  @media (prefers-reduced-motion: no-preference) {
    .action :global(svg) { transition: transform var(--t-fast) var(--ease-out) }
    .detail-link:hover :global(svg) { transform: translateX(2px) }
  }
  .detail-link { border-radius: 6px; padding: 5px 7px; color: var(--secondary); font-size: 12px }
  .detail-link:hover { color: var(--tide); background: var(--soft); text-decoration: none }
  .indicators { display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); background: var(--subtle); padding: 8px 0; border-block: var(--hairline) }
  .indicators > div { padding: 0 var(--pad) }
  .indicators > div + div { border-left: var(--hairline) }
  .indicators span, .label span, .breakdown, footer { color: var(--secondary); font-size: 12px }
  strong { display: block; font-size: clamp(15px, 1.35cqw, 18px); font-weight: 600; margin-top: 2px; letter-spacing: -.025em; white-space: nowrap }
  small { color: var(--muted); font-size: 12px; font-weight: 400; letter-spacing: normal }
  .accent { color: var(--accent) }
  .green { color: var(--green) }
  .caution { color: var(--amber) }
  .visuals { flex: 1; display: grid; grid-template-columns: minmax(370px, .78fr) minmax(0, 1.22fr); gap: var(--pad); padding: 9px var(--pad) }
  .meters { padding-right: var(--pad); border-right: var(--hairline); min-width: 0; display: flex; flex-direction: column; justify-content: center; row-gap: clamp(0px, 4vh - 28px, 12px) }
  .label { justify-content: space-between; gap: 10px }
  .seg button { padding: 4px 10px }
  .gauge { gap: 10px; margin: 7px 0 5px }
  .gauge b { min-width: 61px; font-size: 15px; font-weight: 600; line-height: 1.2; text-align: right }
  .track { flex: 1; height: 6px; border-radius: 8px; background: var(--soft); overflow: hidden }
  i { display: block; height: 100% }
  .read { background: var(--green) }
  .write { background: var(--amber) }
  .fresh { background: var(--accent) }
  .breakdown { gap: 4px 16px; flex-wrap: wrap }
  .breakdown span { gap: 6px }
  .breakdown i { height: 7px; width: 7px; border-radius: 2px }
  .breakdown b, footer b { font-weight: 550; color: var(--ink) }
  .context { margin-top: 10px; padding-top: 9px; border-top: 1px solid var(--line) }
  .remaining { color: var(--muted); font-size: 12px; overflow-wrap: anywhere }
  footer { border-top: 1px solid var(--line); padding: 8px var(--pad); gap: 4px 14px; flex-wrap: wrap }
  footer button { margin-left: auto }
  td { max-width: 18em }
  td:first-child { max-width: min(18em, 25cqw) }
  td small { margin-left: 9px; font-size: 11px }
  @media (min-height: 790px) {
    @container (min-width: 820px) {
      .meters .breakdown { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 7px }
      .breakdown span { display: grid; grid-template-columns: auto 1fr; gap: 4px 6px }
      .breakdown b { grid-column: 1 / -1; font-size: 14px }
      .context { margin-top: 18px; padding-top: 24px }
    }
  }
  @media (max-height: 700px) {
    header, footer { padding-block: 6px }
    .indicators, .visuals { padding-block: 5px }
    .context { margin-top: 6px; padding-top: 6px }
    .gauge { margin-block: 4px }
  }
  @container (max-width: 1060px) {
    .indicators > div { padding: 0 10px }
    .indicators strong small { font-size: 11px }
    .visuals { gap: 14px }
    .breakdown { column-gap: 11px }
    .label { gap: 6px }
    .gauge { gap: 6px }
  }
  @container (max-width: 800px) {
    .indicators { grid-template-columns: repeat(3, minmax(0, 1fr)); row-gap: 5px }
    .indicators > div { padding: 0 var(--pad) }
    .indicators > div:nth-child(4) { border: none }
    .visuals { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px }
    .visuals :global(.trend .legend) { gap: 4px 8px; font-size: 11px }
    .visuals :global(.trend .legend span) { gap: 4px }
    .visuals :global(.trend .legend small) { font-size: 11px }
    .breakdown { font-size: 11px; column-gap: 9px }
    .breakdown span { gap: 4px }
    .seg button { padding: 3px 6px }
    footer { gap: 4px 10px; font-size: 11.5px }
    footer span { white-space: nowrap }
  }
  @container (max-width: 515px) {
    .visuals { grid-template-columns: minmax(0, 1fr) }
    .meters { border-right: none; padding: 0 0 9px; border-bottom: 1px solid var(--line) }
  }
</style>
