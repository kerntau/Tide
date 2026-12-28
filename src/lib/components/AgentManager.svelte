<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import Icon from "../monitor/Icon.svelte";
  import Mark from "../monitor/Mark.svelte";
  import { fmtCompact, fmtInt, totalTokens, type AgentSnapshot } from "../monitor/types";

  interface Props {
    agents: AgentSnapshot[];
    selected: string[] | null;
    onApply: (ids: string[] | null) => Promise<void>;
  }

  let { agents, selected, onApply }: Props = $props();
  let dialog: HTMLDialogElement;
  let list: HTMLDivElement;
  let draft = $state<string[] | null>(null);
  let expanded = $state(false);
  let saving = $state(false);
  let error = $state("");

  function detected(agent: AgentSnapshot) {
    return agent.running || agent.all.messages > 0 || agent.last_activity != null;
  }

  let available = $derived(agents.filter(detected));
  let others = $derived(agents.filter((agent) => !detected(agent)));
  let running = $derived(agents.filter((agent) => agent.running).map((agent) => agent.id));
  let checked = $derived(new Set(draft ?? available.map((agent) => agent.id)));
  let chosen = $derived(agents.filter((agent) => checked.has(agent.id)).map((agent) => agent.id));
  let emptySelection = $derived(draft !== null && !chosen.length);
  let extraCount = $derived(others.filter((agent) => checked.has(agent.id)).length);

  /** 从已保存的范围打开选择器，取消时丢弃临时选择。 */
  export function open() {
    if (dialog.open) return;
    draft = selected ? [...selected] : null;
    expanded = !available.length || extraCount > 0;
    error = "";
    dialog.showModal();
    list.scrollTop = 0;
  }

  function choose(ids: string[] | null) {
    draft = ids;
    error = "";
  }

  // 自动模式下保留实时识别结果，首次勾选时才固定为明确的 Agent 列表。
  function toggle(id: string) {
    choose(checked.has(id) ? chosen.filter((current) => current !== id) : [...chosen, id]);
  }

  async function save() {
    if (saving || emptySelection) return;
    saving = true;
    error = "";
    try {
      await onApply(draft === null ? null : [...chosen]);
      dialog.close();
    } catch (cause) {
      error = msg("保存失败，") + (cause instanceof Error ? cause.message : String(cause));
    } finally {
      saving = false;
    }
  }
</script>

{#snippet row(agent: AgentSnapshot)}
  {@const today = totalTokens(agent.today)}
  <div class="row">
    <label>
      <input
        type="checkbox"
        aria-label={agent.name}
        checked={checked.has(agent.id)}
        disabled={saving}
        onchange={() => toggle(agent.id)}
      />
      <Mark id={agent.id} size={20} />
      <span class="name">{agent.name}</span>
      <span class="status" class:running={agent.running}>
        {agent.running ? msg("运行中") : msg("未运行")}
      </span>
      <span class="tokens" title={agent.parser ? fmtInt(today) + msg(" Token") : msg("仅识别进程")}>
        {agent.parser ? fmtCompact(today) : "—"}
      </span>
    </label>
    <button class="only" aria-label={msg("只选 ") + agent.name} disabled={saving}
      onclick={() => choose([agent.id])}>{msg("只选")}</button>
  </div>
{/snippet}

<dialog
  bind:this={dialog}
  aria-labelledby="agent-title"
  aria-describedby="agent-note"
  oncancel={(event) => { if (saving) event.preventDefault(); }}
>
  <header>
    <div class="heading">
      <h2 id="agent-title">{msg("选择 Agent")}</h2>
      <button class="close" aria-label={msg("关闭")} disabled={saving} onclick={() => dialog.close()}>
        <Icon name="close" size={18} />
      </button>
    </div>
    <p id="agent-note">{msg("所选范围同步到所有页面和悬浮球。隐藏后仍会采集，历史记录保留。")}</p>
    <div class="actions">
      <button
        class="auto"
        aria-pressed={draft === null}
        disabled={saving}
        onclick={() => choose(null)}
      >
        <Icon name={draft === null ? "check" : "refresh"} size={15} />
        {draft === null ? msg("自动包含新识别的 Agent") : msg("恢复自动选择")}
      </button>
      <button disabled={saving || !running.length} onclick={() => choose(running)}>
        {msg("只选运行中 (")}{running.length})
      </button>
    </div>
  </header>

  <div class="columns">
    <span>Agent</span><span>{msg("状态")}</span><span>{msg("今日 Token")}</span>
  </div>
  <div class="list" bind:this={list}>
    {#each available as agent (agent.id)}
      {@render row(agent)}
    {/each}
    {#if others.length}
      <details bind:open={expanded}>
        <summary>
          <Icon name={expanded ? "down" : "right"} size={15} />
          {msg("暂无记录 (")}{others.length})
          {#if extraCount}<span>{msg("已选 {0} 个", extraCount)}</span>{/if}
        </summary>
        {#each others as agent (agent.id)}
          {@render row(agent)}
        {/each}
      </details>
    {:else if !agents.length}
      <p class="empty">{msg("暂无可选择的 Agent")}</p>
    {/if}
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <footer>
    <p aria-live="polite" class:invalid={emptySelection}>
      {chosen.length ? msg("已选 {0} 个 Agent", chosen.length) : emptySelection ? msg("请至少选择一个 Agent") : msg("等待识别 Agent")}
    </p>
    <button disabled={saving} onclick={() => dialog.close()}>{msg("取消")}</button>
    <button class="save" disabled={saving || emptySelection} onclick={save}>
      {saving ? msg("正在保存…") : error ? msg("重试") : msg("保存")}
    </button>
  </footer>
</dialog>

<style>
  dialog {
    --primary: var(--highlight, light-dark(#2176af, #65b8eb));
    --columns: minmax(0, 1fr) 74px 98px;
    width: min(560px, calc(100vw - 40px));
    max-height: calc(100vh - 48px);
    margin: auto;
    overflow: hidden;
    color: var(--t1);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 11px;
    box-shadow: 0 18px 64px rgb(0 0 0 / 24%);
    font: 400 13px/1.5 var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  dialog[open] { display: flex; flex-direction: column; }
  dialog::backdrop { background: light-dark(#15233e42, #0008); }
  @media (prefers-reduced-motion: no-preference) {
    dialog[open] { animation: enter var(--t-normal) var(--ease-out); }
    dialog[open]::backdrop { animation: shade var(--t-fast) ease-out; }
    @keyframes enter { from { opacity: .68; transform: translateY(5px) scale(.99); } }
    @keyframes shade { from { opacity: 0; } }
  }
  header { padding: 13px 17px; }
  .heading, .actions, footer, .row, button, summary, .status { display: flex; align-items: center; }
  h2 { font-size: 16px; font-weight: 600; }
  p { color: var(--t2); }
  #agent-note { margin-top: 6px; }
  button, summary, label, input { cursor: var(--cursor-action); }
  button {
    justify-content: center;
    gap: 6px;
    min-height: 28px;
    padding: 4px 13px;
    color: var(--t2);
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: 7px;
    font: inherit;
    font-weight: 500;
    transition: color var(--t-fast), background var(--t-fast);
  }
  button:hover:enabled, .row:hover, summary:hover { color: var(--t1); background: var(--surface-hover); }
  :disabled { opacity: .45; cursor: default; }
  .close, .only { background: transparent; border: 0; }
  .close { margin-left: auto; width: 32px; padding: 0; }
  .actions { margin-top: 14px; gap: 8px; }
  .actions button { font-size: 12px; }
  .auto[aria-pressed="true"] {
    background: color-mix(in srgb, var(--primary) 10%, transparent);
    border-color: transparent;
    color: var(--primary);
  }
  .columns, label { display: grid; grid-template-columns: var(--columns); align-items: center; }
  .columns {
    padding: 7px 78px 7px 82px;
    font-size: 12px;
    color: var(--t3);
    background: var(--surface-2);
    border-block: 1px solid var(--border);
  }
  .columns span:last-child, .tokens { text-align: right; }
  .list { min-height: 0; overflow-y: auto; scrollbar-width: thin; padding: 4px 12px 6px; }
  .row, summary { border-radius: 7px; transition: background-color var(--t-fast); }
  .row:focus-within { background: var(--surface-2); }
  label {
    grid-template-columns: 16px 24px var(--columns);
    flex: 1;
    min-width: 0;
    padding: 6px 0 6px 10px;
  }
  input { width: 15px; height: 15px; accent-color: var(--primary); }
  label :global(.mark) { margin-left: 12px; margin-right: 2px; }
  .name { padding: 0 6px 0 20px; font-weight: 500; }
  .status { gap: 6px; color: var(--t3); font-size: 12px; }
  .status::before { content: ""; height: 6px; width: 6px; border-radius: 50%; background: var(--scope-sub); }
  .status.running { color: var(--t2); }
  .status.running::before { background: var(--ch-plus); }
  .tokens { color: var(--t2); }
  .only { width: 48px; min-height: 26px; margin: 0 4px 0 14px; padding: 0; font-size: 12px; }
  .row:hover .only, .only:focus-visible { color: var(--primary); }
  summary { padding: 10px; gap: 6px; list-style: none; color: var(--t2); }
  summary::-webkit-details-marker { display: none; }
  summary span { margin-left: auto; color: var(--primary); font-size: 12px; }
  .empty { text-align: center; padding: 20px; }
  .error, .invalid { color: var(--ch-minus); }
  .error { padding: 8px 22px; max-height: 78px; overflow-y: auto; }
  footer { gap: 9px; padding: 10px 17px; border-top: 1px solid var(--border); }
  footer p { margin-right: auto; }
  footer button { min-width: 72px; }
  .save { color: var(--tide-on); background: var(--primary); }
  .save:enabled:hover { color: var(--tide-on); background: color-mix(in srgb, var(--primary) 88%, var(--t1)); }
</style>
