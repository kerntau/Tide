<script lang="ts">
  import ToolbarChoice from "../components/ToolbarChoice.svelte";
  import EffortBadge from "./EffortBadge.svelte";
  import PriceTier from "./PriceTier.svelte";
  import RequestLink from "./RequestLink.svelte";
  import { msg } from "../i18n/desktop.js";
  import Mark from "./Mark.svelte";
  import Icon from "./Icon.svelte";
  import LiveTrends from "./LiveTrends.svelte";
  import type { LiveAgent } from "./agentOverview";
  import { hitRatio, hitRate, modelName, displayModel, requestModel, modelWithoutEffort } from "./requestLog";
  import {
    activityLabels, fmtAgo, fmtCost, fmtDuration, fmtInt, fmtLatency, fmtMemory, fmtPercent,
    totalTokens, type Currency, type Snapshot, type RequestWindow,
  } from "./types";

  let { card, snapshot, currency, minutes, single, fullWidth, openAgent, openSession, openWindow }: {
    card: LiveAgent;
    snapshot: Snapshot;
    currency: Currency;
    minutes: number;
    single: boolean;
    fullWidth: boolean;
    openWindow: (scope: RequestWindow) => void;
    openAgent: (agent: string) => void;
    openSession: (session: string, agent: string) => void;
  } = $props();

  let { agent, current, recent } = $derived(card);
  let pinnedId = $state("");
  let pinned = $derived(recent.find(row => row.id === pinnedId));
  let last = $derived(pinned ?? card.last);
  let request = $derived(last?.last_request);
  let status = $derived(last ? msg(activityLabels[last.activity]) : msg("空闲"));
  let warning = $derived(last && ["waiting", "limited", "retry", "error", "timeout", "interrupted"].includes(last.activity));
  let idle = $derived(!current.length && !pinned);
  let scope = $derived(pinned ?? agent);
  let choices = $derived([...recent].sort((a, b) => a.first_activity - b.first_activity || a.id.localeCompare(b.id)));
  let lastName = $derived(last ? [last.project, last.id.slice(0, 8)].filter(Boolean).join(" · ") : "");

  function openSamples(since: number, until: number) {
    openWindow({ since, until, agent: agent.id, session: pinned?.id });
  }
  let showIdle = $state(false);
  let expanded = $derived(!idle || showIdle);
  let showSessions = $state<boolean | undefined>(undefined);
  let sessionsOpen = $derived(showSessions ?? single);
  let sessions = $derived.by(() => {
    if (idle) return choices;
    const visible = new Set(current);
    return choices.filter(row => visible.has(row) || row === pinned);
  });
  let context = $derived(last?.context);
  let ratio = $derived(context ? context.used / context.limit : 0);
  let model = $derived(request && requestModel(request) ? displayModel(request) : last?.model);
  let cacheWindow = $state<"last" | "minute">("last");
  let cache = $derived(cacheWindow === "last" ? request?.usage : scope.minute);
  let hit = $derived(cache ? hitRatio(cache) : null);
  let input = $derived(cache ? cache.input + cache.cache_read + cache.cache_write : 0);
  let processes = $derived(agent.process_details);
  let cpu = $derived(processes.length && processes.every(p => p.cpu_percent != null)
    ? processes.reduce((total, process) => total + (process.cpu_percent ?? 0), 0).toFixed(1) + "%" : "—");
  let memory = $derived(processes.reduce((sum, process) => sum + process.memory_bytes, 0));
  let start = $derived(Math.min(...processes.map(p => p.started_at).filter(ts => ts > 0)));
  let estimated = $derived(request?.estimated ? "≈" : "");
  let lastLabel = $derived(request?.turn_summary ? msg("最近轮次") : msg("最近请求"));
</script>

<article class="panel" class:fullWidth data-agent={agent.id} aria-label={agent.name + msg(" 实时指标")}>
  <header>
    <Mark id={agent.id} size="tile" />
    <div class="grow">
      <div class="identity">
        <h3>{agent.name}</h3>
        <span class="status" class:ok={!idle && !warning} class:caution={!!warning}>{status}</span>
      </div>
      <p class="subtitle">
        {#if model}{modelWithoutEffort(modelName(model), request?.effort)}{/if}
        {#if request?.effort}<EffortBadge value={request.effort} compact />{/if}
        {#if request?.rate} · <PriceTier rate={request.rate} />{/if}
        {#if model || request?.rate} · {/if}
        {#if last}{lastName} · {msg("{0}更新", fmtAgo(last.last_activity, snapshot.now))}{:else}{msg("暂无会话活动")}{/if}
      </p>
    </div>
    {#if choices.length > 1 || pinned}
      <ToolbarChoice id={"session-" + agent.id} filter="session" title={agent.name + msg(" 固定会话")} value={pinned?.id ?? ""}
        hint={pinned ? msg("固定展示该会话的请求、缓存和趋势") : msg("跟随最新会话，趋势统计该 Agent 全部会话")}
        options={[{ id: "", label: msg("跟随最新会话") }, ...choices.map(row => ({
          id: row.id, label: (row.project || modelName(row.model) || msg("会话")) + " · " + row.id.slice(0, 8),
        }))]}
        onSelect={id => pinnedId = id} />
    {/if}
    {#if idle}
      <button class="action" aria-expanded={expanded} onclick={() => showIdle = !showIdle}>{expanded ? msg("收起") : msg("展开")}<Icon name="down" size={14} /></button>
    {/if}
    <RequestLink scope={pinned ? agent.name + " · " + pinned.id.slice(0, 8) : agent.name}
      onclick={() => pinned ? openSession(pinned.id, pinned.agent) : openAgent(agent.id)} />
  </header>

  {#if expanded}
    <div class="indicators" role="group" aria-label={lastName + " · " + lastLabel}>
      <div title={request ? lastLabel + msg("的估算费用") : msg("暂无响应记录")}>
        <span>{msg("{0}费用", lastLabel)}</span><strong>{request ? fmtCost(request.usage.cost, currency) : "—"}</strong>
      </div>
      <div title={msg("最近一次响应的输出速度，≈ 表示来自会话时间估算")}>
        <span>{msg("生成速度")}</span><strong class="accent">{#if request?.speed != null}{estimated}{request.speed.toFixed(1)} <small>tok/s</small>{:else}—{/if}</strong>
      </div>
      <div><span>{msg("首 Token")}</span><strong title={request?.first_ms == null ? undefined : request.first_ms + " ms"}>{request?.first_ms != null ? estimated + fmtLatency(request.first_ms) : '—'}</strong></div>
      <div><span>{msg("请求耗时")}</span><strong title={request?.duration_ms == null ? undefined : request.duration_ms + " ms"} class={{ caution: (request?.duration_ms ?? 0) >= 30000 }}>{request?.duration_ms != null ? estimated + fmtLatency(request.duration_ms) : '—'}</strong></div>
      <div><span>{msg("本次输出")}</span><strong>{#if request}{fmtInt(request.usage.output)} <small>{msg(" Token")}</small>{:else}—{/if}</strong></div>

    </div>
    <div class="visuals">
      <div class="meters">
        <div class="label">
          <h4>{msg("缓存命中")}</h4>
          <div class="seg" role="group" aria-label={msg("缓存统计范围")}>
            <button class={{ on: cacheWindow === 'last' }} aria-pressed={cacheWindow === 'last'} onclick={() => cacheWindow = 'last'}>{lastLabel}</button>
            <button class={{ on: cacheWindow === 'minute' }} aria-pressed={cacheWindow === 'minute'} onclick={() => cacheWindow = 'minute'}>{msg("近 60 秒")}</button>
          </div>
        </div>
        <div class="gauge" title={msg("缓存读取量占全部输入的比例，包含缓存写入")}>
          <div class="track">
            <i class="read" style:width={(hit ?? 0) * 100 + '%'}></i>
            <i class="fresh" style:width={input ? (cache!.input / input) * 100 + '%' : '0%'}></i>
            <i class="write" style:width={input ? (cache!.cache_write / input) * 100 + '%' : '0%'}></i>
          </div>
          <b class:cache-hit={hit != null}>{cache ? hitRate(cache) : '—'}</b>
        </div>
        <div class="breakdown">
          <span><i class="read"></i>{msg("缓存读取")} <b>{cache?.messages ? fmtInt(cache.cache_read) : '—'}</b></span>
          <span><i class="fresh"></i>{msg("新输入")} <b>{cache?.messages ? fmtInt(cache.input) : '—'}</b></span>
          <span><i class="write"></i>{msg("缓存写入")} <b>{cache?.messages ? fmtInt(cache.cache_write) : '—'}</b></span>
        </div>
        <div class="label context">
          <h4>{agent.id === "antigravity" && context ? msg("上下文估计") : msg("上下文占用")}</h4>
          <span>{#if context}{fmtInt(context.used)} / {fmtInt(context.limit)}{msg(" Token")}{:else}{msg("会话未提供窗口用量")}{/if}</span>
        </div>
        {#if context}
          <div class="gauge">
            <div class="track"><i class="context-fill" class:near-limit={ratio >= .9} style:width={Math.min(100, ratio * 100) + '%'}></i></div>
            <b>{fmtPercent(ratio)}</b>
          </div>
          <p class="remaining">{msg("剩余 {0} Token", fmtInt(Math.max(0, context.limit - context.used)))} · {last?.project || last?.id.slice(0, 8)}</p>
        {/if}
      </div>
      <LiveTrends samples={agent.samples}
        stream={pinned ? pinned.stream ?? -1 : undefined} now={snapshot.now} {minutes} open={openSamples} />
    </div>
  {/if}

  <footer>
    <span>{msg("{0} 个进程", agent.processes)}</span>
    {#if processes.length}
      <span>CPU <b>{cpu}</b></span><span>{msg("内存")} <b>{fmtMemory(memory)}</b></span>
      {#if Number.isFinite(start)}<span>{msg("已运行")} <b>{fmtDuration(snapshot.now - start)}</b></span>{/if}
    {/if}
    <span>{agent.name} {msg("今日")} <b>{fmtCost(agent.today.cost, currency)}</b></span>
    {#if sessions.length && expanded}
      <button class="action" aria-expanded={sessionsOpen} onclick={() => showSessions = !sessionsOpen}>
        {idle ? msg("近期会话") : sessions.length === agent.sessions ? msg("活跃会话") : msg("会话列表")} · {sessions.length} <Icon name="down" size={14} />
      </button>
    {/if}
  </footer>
  {#if sessionsOpen && expanded && sessions.length}
    <div class="table-wrap">
      <table>
        <thead><tr><th>{msg("项目 / 会话")}</th><th>{msg("状态")}</th><th>{msg("模型")}</th><th class="num">{msg("吞吐量")}</th><th class="num">{msg("缓存命中")}</th><th class="num">{msg("近 60 秒用量")}</th><th class="num">{msg("今日费用")}</th><th></th></tr></thead>
        <tbody>
          {#each sessions as row (row.id)}
            <tr class:focused={pinned === row}>
              <td title={row.id}>
                <button class="pin" aria-pressed={pinned === row} title={pinned === row ? msg("恢复跟随最新会话") : msg("固定查看该会话")}
                  onclick={() => pinnedId = row === pinned ? "" : row.id}>
                  <b>{row.project || row.id.slice(0, 8)}</b>{#if row.project}<small>{row.id.slice(0, 8)}</small>{/if}
                </button>
              </td>
              <td>{msg(activityLabels[row.activity])}</td>
              <td title={row.last_request?.actual ?? row.model ?? ""}>
                {row.last_request ? modelWithoutEffort(displayModel(row.last_request), row.last_request.effort) : modelName(row.model)}
                {#if row.last_request?.effort}<EffortBadge value={row.last_request.effort} compact />{/if}
              </td>
              <td class="num">{row.throughput.toFixed(1)} tok/s</td>
              <td class="num" title={msg("近 60 秒读取 ") + fmtInt(row.minute.cache_read) + msg(" · 写入 ") + fmtInt(row.minute.cache_write)}>{hitRate(row.minute)}</td>
              <td class="num">{fmtInt(totalTokens(row.minute))}</td>
              <td class="num">{fmtCost(row.today.cost, currency)}</td>
              <td class="num">{#if row.has_requests ?? row.last_request}<RequestLink scope={(row.project || agent.name) + " · " + row.id.slice(0, 8)} onclick={() => openSession(row.id, row.agent)} />{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</article>

<style>
  article { display: flex; flex-direction: column; container-type: inline-size; --pad: clamp(11px, 1.2cqw, 16px); font-size: 13px }
  article.fullWidth { grid-column: 1 / -1 }
  header, footer, .identity, .action, .label, .gauge, .track, .breakdown, .breakdown span { display: flex; align-items: center }
  header { --filter-width: min(230px, 31cqw); gap: 9px; padding: 9px var(--pad); position: relative }
  h3, h4 { margin: 0; font-weight: 620 }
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
  }
  .pin { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pin:hover, .pin[aria-pressed="true"] { color: var(--accent); }
  .indicators { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); background: var(--subtle); padding: 8px 0; border-block: var(--hairline) }
  .indicators > div { padding: 0 var(--pad) }
  .indicators > div + div { border-left: var(--hairline) }
  .indicators span, .label span, .breakdown, footer { color: var(--secondary); font-size: 12px }
  strong { display: block; font-size: clamp(15px, 1.35cqw, 18px); font-weight: 600; margin-top: 2px; letter-spacing: -.025em; white-space: nowrap }
  small { color: var(--muted); font-size: 12px; font-weight: 400; letter-spacing: normal }
  .accent { color: var(--accent) }
  .cache-hit { color: var(--tide-cache-read) }
  .caution { color: var(--tide-warning) }
  .visuals { flex: 1; display: grid; grid-template-columns: minmax(370px, .78fr) minmax(0, 1.22fr); gap: var(--pad); padding: 9px var(--pad) }
  .meters { padding-right: var(--pad); border-right: var(--hairline); min-width: 0; display: flex; flex-direction: column; justify-content: center; row-gap: clamp(0px, 4vh - 28px, 12px) }
  .label { justify-content: space-between; gap: 10px }
  .seg button { padding: 4px 10px }
  .gauge { gap: 10px; margin: 7px 0 5px }
  .gauge b { min-width: 61px; font-size: 15px; font-weight: 600; line-height: 1.2; text-align: right }
  .track { flex: 1; height: 6px; border-radius: 8px; background: var(--soft); overflow: hidden }
  i { display: block; height: 100% }
  .read { background: var(--tide-cache-read) }
  .write { background: var(--tide-cache-write) }
  .fresh { background: var(--tide-input) }
  .context-fill { background: var(--tide) }
  .context-fill.near-limit { background: var(--tide-warning) }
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
    .indicators > div { padding-inline: 7px; }
    .indicators strong { font-size: 14px; }
    .indicators span { font-size: 11px; }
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
  @container (max-width: 880px) {
    .table-wrap :is(th, td) { padding-inline: 5px; font-size: 12px; }
    .table-wrap td:nth-child(3) { max-width: 22cqw; }
    .table-wrap td:nth-child(3) :global(.effort-badge) { display: flex; width: fit-content; margin-top: 2px; }
    .table-wrap :is(th, td):nth-child(7) { display: none; }
  }
  @container (max-width: 705px) {
    .table-wrap :is(th, td):nth-child(6) { display: none; }
    .table-wrap td:first-child { max-width: 20cqw; }
  }
  @container (max-width: 570px) {
    .indicators strong { font-size: 13px; }
    .indicators strong small { display: block; }
    .indicators > div { padding-inline: 5px; }
  }
  @container (max-width: 515px) {
    .visuals { grid-template-columns: minmax(0, 1fr) }
    .meters { border-right: none; padding: 0 0 9px; border-bottom: 1px solid var(--line) }
  }
</style>
