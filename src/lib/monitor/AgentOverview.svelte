<script lang="ts">
  import ToolbarChoice from "../components/ToolbarChoice.svelte";
  import { msg } from "../i18n/desktop.js";
  import AgentCard from "./AgentCard.svelte";
  import { liveAgents } from "./agentOverview";
  import { formatCompact, hitRate } from "./requestLog";
  import { fmtCost, fmtInt, totalTokens, type AgentSnapshot, type Currency, type RequestWindow, type Snapshot } from "./types";

  let { agents, snapshot, currency, openAgent, openSession, openWindow }: {
    agents: AgentSnapshot[];
    snapshot: Snapshot;
    currency: Currency;
    openWindow: (scope: RequestWindow) => void;
    openAgent: (agent: string) => void;
    openSession: (session: string, agent: string) => void;
  } = $props();

  let minutes = $state(15);
  let focus = $state("");
  let allCards = $derived(liveAgents(agents, snapshot));
  let focused = $derived(allCards.find((item) => item.agent.id === focus));
  let cards = $derived(focused ? [focused] : allCards);
  let activeCards = $derived(cards.filter(card => card.current.length).length);
  let idleCards = $derived(cards.length - activeCards);
  let active = $derived(allCards.reduce((sum, card) => sum + card.agent.sessions, 0));
  let waiting = $derived(allCards.reduce((sum, card) => sum + card.waiting, 0));
  let usage = $derived.by(() => {
    const combined = { input: 0, output: 0, cache_read: 0, cache_write: 0, messages: 0, cost: null as number | null, reasoning: 0 };
    for (const { agent } of allCards) {
      const row = agent.minute;
      combined.input += row.input;
      combined.output += row.output;
      combined.cache_read += row.cache_read;
      combined.cache_write += row.cache_write;
      combined.messages += row.messages;
      if (row.cost != null) combined.cost = (combined.cost ?? 0) + row.cost;
    }
    return combined;
  });
</script>

<section class="panel readings" aria-label={msg("实时指标")}>
  <div>
    <span>{msg("活跃会话")}</span>
    <strong>{active}</strong>
    <p>{msg("{0} 个 Agent", allCards.length)}{#if waiting} · {msg("{0} 个待确认", waiting)}{/if}</p>
  </div>
  <div title={msg("近 60 秒的输出 Token 总数除以 60，包含推理和等待时间")}>
    <span>{msg("输出吞吐量")}</span>
    <strong>{(usage.output / 60).toFixed(1)}<small>tok/s</small></strong>
    <p>{msg("近 60 秒输出")} {fmtInt(usage.output)}</p>
  </div>
  <div title={msg("缓存读取量除以新输入、缓存读取与缓存写入之和")}>
    <span>{msg("缓存命中率")}</span>
    <strong class:cache-hit={usage.cache_read > 0}>{hitRate(usage)}</strong>
    <p>{msg("近 60 秒读取")} {formatCompact(usage.cache_read)}</p>
  </div>
  <div title={msg("近 60 秒共 ") + fmtInt(totalTokens(usage)) + msg(" Token，包含缓存读写")}>
    <span>{msg("近 60 秒用量")}</span>
    <strong>{formatCompact(totalTokens(usage), { decimals: 2 })}<small>{msg(" Token")}</small></strong>
    <p>{msg("{0} 条记录", fmtInt(usage.messages))}{#if usage.cost != null} · {fmtCost(usage.cost, currency)}{/if}</p>
  </div>
  <div title={msg("当前展示范围的今日用量，费用仅按有价格的模型估算")}>
    <span>{msg("今日预估费用")}</span>
    <strong>{fmtCost(snapshot.totals.today.cost, currency)}</strong>
    <p>{msg("今日")} {formatCompact(totalTokens(snapshot.totals.today))}{msg(" Token")}</p>
  </div>
</section>

<section class="board" aria-label={msg("运行中的 Agent")}>
  {#if cards.length}
    <div class="tools">
      {#if allCards.length > 1}
        <ToolbarChoice id="active-agent" filter="agent" title={msg("聚焦运行中的 Agent")} value={focused?.agent.id ?? ""}
          options={[{ id: "", label: msg("全部运行中的 Agent") }, ...allCards.map(({ agent }) => ({
            id: agent.id, label: agent.name + " · " + msg("{0} 个活跃会话", agent.sessions),
          }))]}
          onSelect={id => focus = id} />
      {:else}<h2>{msg("会话动态")}</h2>{/if}
      <div class="seg" role="group" aria-label={msg("趋势时间范围")}>
        {#each [1, 5, 15, 60] as value}
          <button class={{ on: minutes === value }} aria-pressed={minutes === value} onclick={() => minutes = value}>{value} {msg("分钟")}</button>
        {/each}
      </div>
    </div>
  {/if}
  <div class={['cards', { multiple: cards.length > 1, solo: cards.length === 1 && activeCards === 1 }]}>
    {#each cards as card, index (card.agent.id)}
      {@const activeCard = card.current.length > 0}
      {@const groupSize = activeCard ? activeCards : idleCards}
      {@const lastInGroup = index + 1 === (activeCard ? activeCards : cards.length)}
      <AgentCard
        {card} {snapshot} {currency} {minutes} {openAgent} {openSession} {openWindow}
        fullWidth={lastInGroup && groupSize % 2 === 1}
        single={cards.length === 1 || (activeCards === 1 && activeCard)}
      />
    {:else}
      <div class="empty panel">
        <b>{msg("当前没有运行中的 Agent")}</b>
        <p>{msg("启动 Agent 或继续本机会话后，实时指标会自动更新。")}</p>
      </div>
    {/each}
  </div>
</section>

<style>
  .board { display: flex; flex-direction: column }
  .cards.solo { flex: 1; align-items: stretch }
  .tools { display: flex; align-items: center; justify-content: space-between; margin-bottom: 8px }
  h2 { font-size: var(--fs-strong); font-weight: 600 }
  .cards {
    display: grid;
    gap: var(--gap);
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
  }
  @container monitor (min-width: 1050px) {
    .multiple { grid-template-columns: repeat(2, minmax(0, 1fr)) }
  }
</style>
