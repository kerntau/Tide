<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import DateRangePicker from "../components/DateRangePicker.svelte";
  import type { TimeWindow } from "../components/timeWindow.js";
  import { localModelLabel, localNotice, msg } from "../i18n/desktop.js";
  import Mark from "./Mark.svelte";
  import Icon from "./Icon.svelte";
  import { modelColor } from "../utils/format";
  import { hitRate, hitRatio, modelName } from "./requestLog";
  import {
    agentName, fmtCompact, fmtCost, fmtInt, fmtPercent, totalTokens,
    type Currency, type ModelUsage, type AgentSnapshot, type Snapshot, type Usage,
  } from "./types";

  type Range = "hour" | "today" | "all";
  let { snapshot, agents, currency, selected, splitProviders, openModel, historyWindow = $bindable(), range = $bindable() }: {
    snapshot: Snapshot;
    agents: AgentSnapshot[];
    currency: Currency;
    selected: string;
    splitProviders: boolean;
    openModel: (model: string, provider?: string | null, agent?: string) => void;
    range: Range;
    historyWindow: TimeWindow | null;
  } = $props();

  const today = $derived(new Date(snapshot.now * 1000).toLocaleDateString("sv-SE"));
  const revision = $derived(snapshot.history_count);
  let result = $state.raw<ModelUsage[] | null>(null);
  let error = $state("");
  $effect(() => {
    if (!historyWindow) { result = null; return; }
    let cancelled = false;
    error = "";
    void invoke<ModelUsage[]>("history_models", { timeWindow: historyWindow, agent: selected, splitProviders, historyCount: revision })
      .then(rows => { if (!cancelled) result = rows; })
      .catch(cause => { if (!cancelled) { error = localNotice(String(cause)); result = []; } });
    return () => { cancelled = true; };
  });

  const ranges = $derived([["hour", msg("近 1 小时")], ["today", msg("今日")], ["all", msg("全部")]] as const);
  const columns = $derived([
    ["total", msg("总 Token")], ["messages", msg("记录数")], ["input", msg("新输入")], ["output", msg("输出")],
    ["cache_read", msg("缓存读取")], ["cache_write", msg("缓存写入")], ["reasoning", msg("推理")],
    ["hit", msg("命中率")], ["cost", msg("估算费用")],
  ] as const);
  type Metric = (typeof columns)[number][0];
  let sort = $state<Metric>("total");
  let ascending = $state(false);
  let search = $state("");
  let expanded = $state(false);
  let table = $state<HTMLDivElement>();
  let grouped = $derived(!selected && agents.length > 1);

  function metric(usage: Usage, key: Metric) {
    if (key === "total") return totalTokens(usage);
    if (key === "hit") return hitRatio(usage);
    return usage[key];
  }

  function changeSort(key: Metric) {
    ascending = key === sort ? !ascending : false;
    sort = key;
    if (table) table.scrollTop = 0;
  }

  function groupId(item: ModelUsage) {
    return JSON.stringify([item.model, item.provider]);
  }

  // 原始汇总中的来源覆盖全部历史。缩短时段后只保留在该时段有用量的 Agent。
  let contributors = $derived.by(() => {
    const byGroup = new Map<string, string[]>();
    if (!grouped || historyWindow) return byGroup;
    for (const agent of agents) {
      for (const item of agent.models) {
        if (!item[range].messages && !totalTokens(item[range])) continue;
        const key = groupId(item);
        const list = byGroup.get(key) ?? [];
        list.push(agent.id);
        byGroup.set(key, list);
      }
    }
    for (const group of byGroup.values()) group.sort();
    return byGroup;
  });

  let models = $derived.by(() => {
    const source = selected ? agents.find(agent => agent.id === selected) : snapshot;
    const term = search.trim().toLowerCase();
    const field = historyWindow ? "all" : range;
    const list = (historyWindow ? result ?? [] : source?.models ?? [])
      .map(item => ({
        ...item, usage: item[field], key: groupId(item), value: metric(item[field], sort),
      }))
      .filter(item => item.usage.messages || totalTokens(item.usage))
      .filter(item => !term || [item.model, modelName(item.model), item.provider]
        .some(name => name?.toLowerCase().includes(term)));
    return list.sort((a, b) => {
      if (a.value == null || b.value == null) {
        if (a.value !== b.value) return a.value == null ? 1 : -1;
      } else if (a.value !== b.value) {
        return ascending ? a.value - b.value : b.value - a.value;
      }
      return a.key.localeCompare(b.key);
    });
  });
  let total = $derived(models.reduce((sum, item) => sum + totalTokens(item.usage), 0));
</script>

<section class="panel history-models">
  <div class="panel-head">
    <div class="heading">
      <h2>{msg("模型用量")}</h2>
      <span>{splitProviders ? msg("{0} 个分组", models.length) : msg("{0} 个模型", models.length)} · {fmtCompact(total)}{msg(" Token")}</span>
    </div>
    <div class="controls">
      <label class="search">
        <Icon name="search" size={15} />
        <input type="search" placeholder={splitProviders ? msg("模型或供应商") : msg("搜索模型")} aria-label={msg("搜索历史模型")}
          bind:value={search} oninput={() => { if (table) table.scrollTop = 0; }} />
      </label>
      <button class="tool-button more" aria-pressed={expanded} onclick={() => {
        if (table) table.scrollLeft = 0;
        expanded = !expanded;
        if (!expanded) { sort = "total"; ascending = false; }
      }}>{expanded ? msg("精简列") : msg("全部列")}</button>
      <div class="seg" role="group" aria-label={msg("模型用量时间范围")}>
        {#each ranges as [value, text]}
          <button class:on={!historyWindow && range === value} aria-pressed={!historyWindow && range === value}
            onclick={() => { historyWindow = null; range = value; if (table) table.scrollTop = 0; }}>{text}</button>
        {/each}
      </div>
      <DateRangePicker compact={!historyWindow} {today} daily={snapshot.daily} agent={selected}
        value={historyWindow} onApply={window => { result = null; historyWindow = window; if (table) table.scrollTop = 0; }} />
    </div>
  </div>
  {#if historyWindow && (!result || error)}
    <div class="empty" role="status">{error || msg("正在统计用量…")}</div>
  {:else if models.length}
    <div class="table-wrap" bind:this={table}>
      <table class:expanded>
        <thead>
          <tr>
            <th>{splitProviders ? msg("模型 / 供应商") : msg("模型")}</th>
            {#if grouped}<th>Agent</th>{/if}
            {#each columns as [key, text]}
              <th class="num" data-key={key} aria-sort={sort === key ? (ascending ? "ascending" : "descending") : "none"}>
                <button class="sort" class:current={sort === key} onclick={() => changeSort(key)}
                  title={text + (sort === key && !ascending ? msg("从低到高") : msg("从高到低"))}>
                  {text}{#if sort === key}<span aria-hidden="true">{ascending ? "↑" : "↓"}</span>{/if}
                </button>
              </th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each models as item (item.key)}
            {@const count = totalTokens(item.usage)}
            {@const share = total ? count / total : 0}
            {@const sources = historyWindow ? item.agents : contributors.get(item.key) ?? []}
            <tr>
              <td>
                <div class="model-name" title={localModelLabel(item.model) + msg(" · 用量占比 ") + fmtPercent(share, 2)}>
                  <button class="model-link" title={msg("查看 {0} 的请求", localModelLabel(item.model))}
                    onclick={() => openModel(item.model, item.provider)}>{modelName(item.model)}</button>
                  {#if item.usage.cost == null && item.agents.includes("claude-desktop") && snapshot.model_hints?.[item.model]}
                    <div class="row-sub" title={msg("其他同名请求的返回型号，仅作参考，未计入费用")}>{msg("参考 ·")} {modelName(snapshot.model_hints[item.model])}</div>
                  {/if}
                  {#if item.provider}<div class="row-sub" title={localModelLabel(item.provider)}>{localModelLabel(item.provider)}</div>{/if}
                  <span class="bar"><i style:background={modelColor(item.model)} style:width={share * 100 + "%"}></i></span>
                </div>
              </td>
              {#if grouped}
                <td>
                  <div class="sources">
                    {#each sources as id (id)}
                      <button title={agentName(id) + msg(" · 查看请求")} aria-label={msg("查看 {0} 的 {1} 请求", agentName(id), localModelLabel(item.model))}
                        onclick={() => openModel(item.model, item.provider, id)}>
                        <Mark {id} />
                        {#if sources.length === 1}<span>{agentName(id)}</span>{/if}
                      </button>
                    {/each}
                  </div>
                </td>
              {/if}
              {#each columns as [key]}
                {@const value = metric(item.usage, key)}
                <td class="num" data-key={key} class:unknown={value == null}
                  title={key === "cost" ? msg("按公开单价或参考价估算，可在请求明细查看依据。") : key === "hit" || value == null ? undefined : fmtInt(value)}>
                  {#if key === "hit"}{hitRate(item.usage)}
                  {:else if key === "cost"}{value == null ? msg("未计价") : fmtCost(value, currency)}
                  {:else if key === "total"}<b>{fmtCompact(count)}</b>
                  {:else if value != null}{key === "messages" ? fmtInt(value) : fmtCompact(value)}{/if}
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <div class="empty">
      <b>{!snapshot.backfill.done ? msg("正在读取历史会话…") : search ? msg("没有匹配的模型") : msg("此时段暂无模型用量")}</b>
      {#if search}<button class="session-link" onclick={() => search = ""}>{msg("清除搜索")}</button>
      {:else if historyWindow || range !== "all"}<button class="session-link" onclick={() => { historyWindow = null; range = "all"; }}>{msg("查看全部时段")}</button>{/if}
    </div>
  {/if}
</section>

<style>
  .controls, .sources, .sources button { display: flex; align-items: center; gap: 10px; }
  .controls { flex-wrap: wrap; justify-content: flex-end; }
  .history-models .panel-head { flex-wrap: wrap; }
  .search { width: 164px; }
  .more { display: none; }
  .sort { display: inline-flex; align-items: center; gap: 3px; }
  .sort:hover, .sort.current { color: var(--accent); }
  .sort.current { font-weight: 600; }
  .num.unknown { color: var(--muted); }
  .model-link { max-width: 100%; text-align: left; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; color: var(--ink); font-weight: 600; }
  .model-link:hover { color: var(--accent); text-decoration: underline; text-underline-offset: 3px; }
  .model-name .row-sub { max-width: 100%; overflow: hidden; text-overflow: ellipsis; }
  .sources { gap: 2px; max-width: 176px; flex-wrap: wrap; }
  .sources button { gap: 5px; padding: 2px; border-radius: 5px; font-size: 12px; color: var(--secondary); }
  .sources button:hover { color: var(--accent); background: var(--soft); }
  .history-models table:not(.expanded) { min-width: 0; }
  @container monitor (max-width: 1190px) {
    .history-models :is(th,td) { padding-inline: 6px; }
    .sources button span { display: none; }
    .sources { max-width: 154px; }
    .model-name { min-width: 150px; max-width: 184px; }
  }
  @container monitor (max-width: 1080px) {
    .more { display: block; }
    table:not(.expanded) [data-key="reasoning"], table:not(.expanded) [data-key="cache_write"] { display: none; }
    .sources { max-width: 88px; }
  }
  @container monitor (max-width: 910px) {
    .controls { gap: 6px; }
    .search { width: 126px; }
    .history-models :is(th,td) { font-size: 12px; }
    table:not(.expanded) [data-key="messages"], table:not(.expanded) [data-key="cache_read"] { display: none; }
    .sources { max-width: 65px; }
  }
  @container monitor (max-width: 740px) {
    .model-name { min-width: 122px; max-width: 146px; }
    table:not(.expanded) [data-key="input"] { display: none; }
    .seg button { padding-inline: 7px; }
  }
</style>
