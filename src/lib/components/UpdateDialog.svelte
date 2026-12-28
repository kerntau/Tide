<script lang="ts">
  import { msg } from "../i18n/desktop.js";
  import { getVersion } from "@tauri-apps/api/app";
  import { check, type Update } from "@tauri-apps/plugin-updater";
  import icon from "../assets/app-icon.png";

  type Phase = "checking" | "current" | "available" | "downloading" | "installing" | "failed" | "installed";
  const titles: Record<Phase, string> = $derived({
    checking: msg("正在检查更新…"),
    current: msg("已是最新版本"),
    available: msg("发现新版本"),
    downloading: msg("正在下载更新"),
    installing: msg("正在启动安装程序"),
    failed: msg("更新未完成"),
    installed: msg("更新已安装"),
  });

  let dialog: HTMLDialogElement;
  let phase = $state<Phase>("checking");
  let current = $state("");
  let error = $state("");
  let update = $state.raw<Update | null>(null);
  let progress = $state<number>();
  let request = 0;

  function release(item: Update | null) {
    void item?.close().catch((cause) => console.warn("释放更新资源失败", cause));
  }

  function cancel() {
    if (phase === "installing") return;
    request += 1;
    if (phase !== "downloading") release(update);
    update = null;
    dialog.close();
  }

  /** 仅响应主窗口按钮和托盘操作。关闭对话框后丢弃晚到的检查结果。 */
  export async function open() {
    if (dialog.open && phase !== "failed") return;
    const id = ++request;
    phase = "checking";
    error = "";
    if (!dialog.open) dialog.showModal();
    try {
      current = await getVersion();
      if (request !== id) return;
      const item = await check({ timeout: 15_000 });
      if (request !== id) return release(item);
      update = item;
      phase = item ? "available" : "current";
    } catch (cause) {
      if (request !== id) return;
      console.warn("检查 Tide 更新失败", cause);
      error = msg("无法读取 GitHub 上的版本信息。请检查网络连接后重试。");
      phase = "failed";
    }
  }

  async function install() {
    if (phase !== "available" || !update) return;
    const item = update;
    const id = request;
    let received = 0;
    let total = 0;
    phase = "downloading";
    progress = undefined;
    try {
      // 下载与安装分开。插件完成签名校验后仍要确认本次请求没有被取消。
      await item.download((event) => {
        if (request !== id) return;
        if (event.event === "Started") total = event.data.contentLength ?? 0;
        if (event.event === "Progress") {
          received += event.data.chunkLength;
          if (total > 0) progress = Math.min(99, Math.floor(100 * received / total));
        }
      }, { timeout: 120_000 });
      if (request !== id) return;
      phase = "installing";
      await item.install({ restartAfterInstall: true });
      phase = "installed";
    } catch (cause) {
      if (request !== id) return;
      console.warn("安装 Tide 更新失败", cause);
      error = phase === "installing" ? msg("无法启动安装程序，请重试。") : msg("下载或签名校验失败，当前版本已保留。");
      phase = "failed";
    } finally {
      if (request === id) update = null;
      release(item);
    }
  }
</script>

<dialog
  class="tide-prompt"
  bind:this={dialog}
  aria-labelledby="update-title"
  aria-describedby="update-note"
  oncancel={(event) => { event.preventDefault(); cancel(); }}
>
  <header>
    <img src={icon} width="36" height="36" alt="" />
    <div aria-live="polite">
      <h2 id="update-title">{titles[phase]}</h2>
      <div class="version">Tide {current}{#if update} → {update.version}{/if}</div>
    </div>
  </header>
  <div id="update-note">
    {#if phase === "available"}
      {#if update?.body}<p class="notes">{update.body}</p>{/if}
      <p>{msg("将校验更新签名，安装完成后自动重启 Tide。")}</p>
    {:else if phase === "downloading"}
      <div class="download"><progress aria-label={msg("下载进度")} max="100" value={progress}></progress>
        {#if progress !== undefined}{progress}%{/if}
      </div>
    {:else if phase === "failed"}
      <p role="alert">{error}</p>
    {:else if phase === "checking"}
      <p>{msg("正在读取 GitHub 上的最新版本。")}</p>
    {:else if phase === "installed"}
      <p>{msg("请重新启动 Tide 以使用新版本。")}</p>
    {/if}
  </div>
  <footer>
    <button disabled={phase === "installing"} onclick={cancel}>
      {phase === "available" ? msg("稍后") : phase === "checking" || phase === "downloading" ? msg("取消") : msg("关闭")}
    </button>
    {#if phase === "available"}
      <button class="primary" onclick={install}>{msg("下载并安装")}</button>
    {:else if phase === "failed"}
      <button class="primary" onclick={open}>{msg("重新检查")}</button>
    {/if}
  </footer>
</dialog>

<style>
  .version { color: var(--t3); font-size: 12px; font-variant-numeric: tabular-nums; }
  .notes { max-height: 30vh; overflow-y: auto; white-space: pre-line; overflow-wrap: anywhere; color: var(--t1); user-select: text; }
  .download { display: flex; gap: 10px; align-items: center; margin-top: 20px; color: var(--t2); }
  progress { flex: 1; height: 6px; accent-color: var(--tide); }
</style>
