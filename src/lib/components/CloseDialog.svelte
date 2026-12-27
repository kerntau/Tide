<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { tick } from "svelte";
  import icon from "../assets/app-icon.png";

  let { ball }: { ball: boolean } = $props();
  let dialog: HTMLDialogElement;
  let primary = $state<HTMLButtonElement>();
  let source = $state<"close" | "quit" | "quit-hidden">("close");
  let busy = $state(false);
  let error = $state("");

  /** 重复关闭时保留当前选择，默认焦点始终落在不会结束进程的操作上。 */
  export async function open(request: typeof source) {
    if (dialog.open) return;
    source = request;
    error = "";
    await tick();
    dialog.showModal();
    primary?.focus({ preventScroll: true });
  }

  async function choose(action: "tray" | "quit" | "cancel") {
    if (busy) return;
    if (action === "cancel" && source !== "quit-hidden") {
      dialog.close();
      return;
    }
    busy = true;
    try {
      // 从隐藏的托盘窗口发起退出时，取消后回到原来的后台状态。
      await invoke("close_main_window", { action: action === "cancel" ? "tray" : action });
      dialog.close();
    } catch (cause) {
      error = "操作失败，" + String(cause);
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="close-title"
  aria-describedby="close-note"
  oncancel={(event) => { event.preventDefault(); void choose("cancel"); }}
>
  <header>
    <img src={icon} width="36" height="36" alt="" />
    <h2 id="close-title">{source === "close" ? "关闭窗口后继续监控？" : "退出 Tide？"}</h2>
  </header>
  <p id="close-note">
    {#if source === "close"}
      最小化到托盘后，Tide 会在后台继续统计用量{ball ? "，悬浮球保持显示" : ""}。点击托盘图标即可恢复窗口。
    {:else}
      退出后将停止实时监控{ball ? "并关闭悬浮球" : ""}，本地会话记录会保留。
    {/if}
  </p>
  {#if error}<p role="alert">{error}</p>{/if}
  <footer>
    {#if source === "close"}
      <button class="exit" disabled={busy} onclick={() => choose("quit")}>退出 Tide</button>
      <button disabled={busy} onclick={() => choose("cancel")}>取消</button>
      <button class="primary" bind:this={primary} disabled={busy} onclick={() => choose("tray")}>最小化到托盘</button>
    {:else}
      <button bind:this={primary} disabled={busy} onclick={() => choose("cancel")}>取消</button>
      <button class="primary" disabled={busy} onclick={() => choose("quit")}>退出 Tide</button>
    {/if}
  </footer>
</dialog>

<style>
  dialog {
    width: min(386px, calc(100vw - 40px));
    margin: auto;
    padding: 20px;
    color: var(--t1);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 14px;
    box-shadow: 0 18px 64px #0b122535;
    font: 400 13px/1.65 var(--font-ui);
  }
  dialog::backdrop { background: light-dark(#15233e42, #0008); }
  header, footer { display: flex; align-items: center; gap: 10px; }
  img { border-radius: 26%; box-shadow: 0 1px 5px #0b122520; }
  h2 { font-size: 16px; font-weight: 600; }
  p { color: var(--t2); margin: 12px 0 0; text-wrap: pretty; }
  [role="alert"] { color: light-dark(#ad322c, #ffb0a7); overflow-wrap: anywhere; }
  footer { margin-top: 21px; justify-content: flex-end; }
  button {
    padding: 5px 13px;
    border: 1px solid var(--border);
    border-radius: 7px;
    background: var(--surface-2);
    color: var(--t1);
    font: inherit;
    font-weight: 500;
    cursor: var(--cursor-action);
    transition: background-color var(--t-fast), color var(--t-fast);
  }
  .exit { margin-right: auto; margin-left: -8px; padding-inline: 8px; background: none; border-color: transparent; color: var(--t2); }
  button:enabled:hover { background: var(--surface-hover); }
  .exit:enabled:hover { color: light-dark(#ad322c, #ffb0a7); }
  .primary { background: var(--tide); color: var(--tide-on); border-color: transparent; }
  .primary:enabled:hover { background: color-mix(in srgb, var(--tide) 89%, var(--t1)); }
  button:focus-visible { outline: 2px solid var(--tide); outline-offset: 2px; }
  button:disabled { opacity: .55; cursor: default; }
  @media (prefers-reduced-motion: no-preference) {
    dialog[open] { animation: enter var(--t-normal) var(--ease-out); }
    dialog[open]::backdrop { animation: shade var(--t-fast) ease-out; }
    @keyframes enter { from { opacity: .68; transform: translateY(4px) scale(.99); } }
    @keyframes shade { from { opacity: 0; } }
  }
</style>
