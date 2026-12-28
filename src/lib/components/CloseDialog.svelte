<script lang="ts">
  import { msg } from "../i18n/desktop.js";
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
      error = msg("操作失败，") + String(cause);
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  class="tide-prompt"
  bind:this={dialog}
  aria-labelledby="close-title"
  aria-describedby="close-note"
  oncancel={(event) => { event.preventDefault(); void choose("cancel"); }}
>
  <header>
    <img src={icon} width="36" height="36" alt="" />
    <h2 id="close-title">{source === "close" ? msg("关闭窗口后继续监控？") : msg("退出 Tide？")}</h2>
  </header>
  <p id="close-note">
    {#if source === "close"}
      {ball ? msg("Tide 将在后台继续统计用量，悬浮球保持显示。") : msg("Tide 将在后台继续统计用量。")} {msg("点击托盘图标即可恢复窗口。")}
    {:else}
      {ball ? msg("退出会停止实时监控并关闭悬浮球。") : msg("退出会停止实时监控。")} {msg("本地会话记录会保留。")}
    {/if}
  </p>
  {#if error}<p role="alert">{error}</p>{/if}
  <footer>
    {#if source === "close"}
      <button class="exit" disabled={busy} onclick={() => choose("quit")}>{msg("退出 Tide")}</button>
      <button disabled={busy} onclick={() => choose("cancel")}>{msg("取消")}</button>
      <button class="primary" bind:this={primary} disabled={busy} onclick={() => choose("tray")}>{msg("最小化到托盘")}</button>
    {:else}
      <button bind:this={primary} disabled={busy} onclick={() => choose("cancel")}>{msg("取消")}</button>
      <button class="primary" disabled={busy} onclick={() => choose("quit")}>{msg("退出 Tide")}</button>
    {/if}
  </footer>
</dialog>
