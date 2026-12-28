<script lang="ts" module>
  import type { IconName } from "../monitor/Icon.svelte";

  /** 快捷操作只绑定当前窗口可用的页面、会话和本机选项。 */
  export type TideAction = {
    title: string;
    group: string;
    run: () => void;
    terms?: string;
    shortcut?: string;
    icon?: IconName;
    agent?: string;
    detail?: string;
  };
</script>

<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { tick } from "svelte";
  import Icon from "../monitor/Icon.svelte";
  import Mark from "../monitor/Mark.svelte";

  let { search }: { search: (term: string) => void } = $props();
  let dialog: HTMLDialogElement;
  let input: HTMLInputElement;
  let list: HTMLDivElement;
  let query = $state("");
  let selected = $state(0);
  let actions = $state.raw<TideAction[]>([]);

  let choices = $derived.by(() => {
    const text = query.trim();
    if (!text) return actions;
    const words = text.toLowerCase().split(/\s+/);
    const matches = actions.filter((action) => {
      const item = [action.title, action.terms, action.detail, action.agent, action.group].join(" ").toLowerCase();
      return words.every((word) => item.includes(word));
    });
    matches.push({
      title: msg("搜索全部请求"), group: msg("本地历史"), icon: "search",
      detail: text, run: () => search(text),
    });
    return matches;
  });

  /** 打开时固定选项与顺序，采样期间不会误选刚到达的其他会话。 */
  export function open(items: TideAction[]) {
    actions = items;
    selected = 0;
    query = "";
    dialog.showModal();
    input.focus();
    list.scrollTop = 0;
  }

  function clearClosedMenu() {
    // close 事件可能在下一次打开后才送达，不能清掉新一轮的搜索结果。
    if (dialog.open) return;
    actions = [];
    query = "";
  }

  function activate(index: number) {
    const choice = choices[index];
    if (!choice) return;
    dialog.close();
    choice.run();
  }

  function move(event: KeyboardEvent) {
    if (event.isComposing || !choices.length) return;
    const end = choices.length - 1;
    if (event.key === "ArrowDown") selected = selected === end ? 0 : selected + 1;
    else if (event.key === "ArrowUp") selected = selected ? selected - 1 : end;
    else if (event.key === "Enter") activate(selected);
    else return;
    event.preventDefault();
    void tick().then(() => list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }));
  }
</script>

<dialog bind:this={dialog} aria-label={msg("快捷操作")} onclose={clearClosedMenu}
  onpointerdown={(event) => { if (event.target === dialog) dialog.close(); }}>
  <div class="inner">
    <div class="query">
      <Icon name="search" size={18} />
      <input bind:this={input} role="combobox" aria-label={msg("搜索页面、Agent 或请求")}
        aria-autocomplete="list" aria-expanded="true" aria-controls="actions"
        aria-activedescendant={"action-" + selected}
        placeholder={msg("搜索页面、Agent、会话或请求")} autocomplete="off" spellcheck="false"
        bind:value={query} onkeydown={move}
        oninput={() => { selected = 0; list.scrollTop = 0; }} />
      <button aria-label={msg("关闭快捷操作")} aria-keyshortcuts="Escape" title={msg("关闭快捷操作")} onclick={() => dialog.close()}><span aria-hidden="true">✕</span></button>
    </div>
    <div class="list" id="actions" bind:this={list} role="listbox" aria-label={msg("可用操作")}>
      {#each choices as item, i}
        {#if choices[i - 1]?.group !== item.group}
          <div class="group" role="presentation">{item.group}</div>
        {/if}
        <div role="option" tabindex="-1" aria-selected={i === selected} id={"action-" + i}
          onpointermove={() => selected = i}
          onmousedown={(event) => event.preventDefault()}
          onclick={() => activate(i)}
          onkeydown={(event) => { if (event.key === "Enter") activate(i); }}>
          {#if item.agent}
            <Mark id={item.agent} />
          {:else}
            <Icon name={item.icon ?? "arrow"} size={16} />
          {/if}
          <span>{item.title}</span>
          {#if item.detail}<small title={item.detail}>{item.detail}</small>{/if}
          {#if item.shortcut}<kbd>{item.shortcut}</kbd>{/if}
        </div>
      {/each}
    </div>
    <footer><span><kbd>↑</kbd><kbd>↓</kbd>{msg("选择")}</span><span><kbd>↵</kbd>{msg("确认")}</span></footer>
  </div>
</dialog>

<style>
  dialog {
    position: fixed;
    inset: clamp(55px, 13vh, 154px) 0 auto;
    margin-inline: auto;
    padding: 0;
    border: 1px solid var(--border);
    color: var(--t1);
    background: var(--surface);
    width: min(548px, 86vw);
    border-radius: 15px;
    box-shadow: var(--tide-overlay);
    overflow: hidden;
    font: 400 13px/1.4 var(--font-ui);
  }
  dialog::backdrop { background: light-dark(#16243b38, #05080d83); }
  .inner { display: flex; flex-direction: column; max-height: min(520px, 76vh); }
  .query, footer, footer span, [role="option"] { display: flex; align-items: center; }
  .query { padding: 0 15px; min-height: 54px; gap: 10px; color: var(--t2); border-bottom: 1px solid var(--border); }
  input { appearance: none; min-width: 0; flex: 1; background: transparent; outline: none; border: 0; color: var(--t1); font: inherit; font-size: 15px; }
  .query:focus-within { border-color: color-mix(in srgb, var(--tide) 45%, var(--border)); }
  input::placeholder { color: var(--t3); }
  button { border: 0; background: transparent; color: inherit; cursor: pointer; }
  .list { min-height: 0; padding: 5px 7px 9px; scrollbar-width: thin; overflow: auto; }
  .group { font-size: 11px; color: var(--t3); font-weight: 500; padding: 9px 10px 5px; }
  [role="option"] { gap: 10px; padding: 0 10px; min-height: 35px; border-radius: 7px; cursor: pointer; }
  [role="option"] > :global(svg) { flex-shrink: 0; color: var(--t2); }
  [role="option"] span, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  [role="option"] span { font-weight: 500; }
  [role="option"] small { margin-left: auto; max-width: 53%; color: var(--t3); font-size: 12px; }
  [aria-selected="true"] { background: var(--tide-soft); color: var(--tide); }
  [aria-selected="true"] > :global(svg) { color: inherit; }
  kbd { display: inline-grid; place-items: center; min-width: 18px; padding: 0 5px; font: 500 11px/17px var(--font-ui); border-radius: 4px; border: 1px solid var(--border); background: var(--surface); color: var(--t2); }
  [role="option"] kbd { margin-left: auto; }
  footer { border-top: 1px solid var(--border); background: var(--tide-canvas); padding: 9px 16px; color: var(--t3); font-size: 11px; justify-content: flex-end; gap: 18px; }
  footer span { gap: 4px; }
  footer kbd:last-child { margin-right: 2px; }
  @media (prefers-reduced-motion: no-preference) {
    dialog[open] { animation: present var(--t-normal) var(--ease-out); }
    dialog[open]::backdrop { animation: shade var(--t-fast) ease-out; }
  }
  @keyframes present { from { opacity: 0; transform: translateY(-5px) scale(.988); } }
  @keyframes shade { from { opacity: 0; } }
</style>
