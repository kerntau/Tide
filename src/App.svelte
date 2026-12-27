<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import Toggle from "./lib/components/Toggle.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isMacOS } from "./lib/utils/platform";
  import icon from "./lib/assets/app-icon.png";
  import AgentManager from "./lib/components/AgentManager.svelte";
  import CloseDialog from "./lib/components/CloseDialog.svelte";
  import UpdateDialog from "./lib/components/UpdateDialog.svelte";
  import UsageDashboard from "./lib/components/UsageDashboard.svelte";
  import LaunchScreen from "./lib/components/LaunchScreen.svelte";
  import ToggleSwitch from "./lib/components/ToggleSwitch.svelte";
  import MonitorViews from "./lib/monitor/MonitorViews.svelte";
  import Icon from "./lib/monitor/Icon.svelte";
  import { activeProvider } from "./lib/stores/usage";
  import { settings } from "./lib/stores/settings";
  import { setCurrency, setRates } from "./lib/utils/format";
  import { formatChineseNumber } from "./lib/monitor/requestLog";
  import { AGENT_NAMES, CNY_RATE, fmtInt, fmtTime, totalTokens, type Currency, type Snapshot } from "./lib/monitor/types";

  const pages = [
    { id: "dashboard", title: "用量看板", icon: "home" },
    { id: "agents", title: "Agent 速览", icon: "agents" },
    { id: "live", title: "运行总览", icon: "activity" },
    { id: "requests", title: "请求明细", icon: "logs" },
    { id: "history", title: "历史分析", icon: "models" },
  ] as const;
  type Page = (typeof pages)[number]["id"];
  type Theme = "dark" | "light";

  const currencies: Currency[] = ["USD", "CNY"];
  const shortcutKey = isMacOS() ? "⌘" : "Ctrl+";

  const groupingKey = "tide-split-providers";
  let splitProviders = $state(localStorage.getItem(groupingKey) === "true");
  let page = $state<Page>("dashboard");
  let visitedMonitor = $state(false);
  let launching = $state(true);
  let background = $state(document.hidden);
  let monitor = $state<ReturnType<typeof MonitorViews>>();
  let viewport: HTMLElement;
  let pageMotion: Animation | undefined;
  let warningPanel = $state<HTMLElement>();
  let navIndex = $derived(pages.findIndex((item) => item.id === page));
  const selectionKey = "desktop-agent-selection";
  let manager: ReturnType<typeof AgentManager>;
  let closeDialog: ReturnType<typeof CloseDialog>;
  let updates: ReturnType<typeof UpdateDialog>;
  let selected = $state.raw<string[] | null>(loadSelection());
  let sample = $state.raw<Snapshot | null>(null);
  // 统计和明细已由采样器按范围筛选，完整的候选列表只交给管理窗口。
  let candidates = $derived(sample?.agents.filter((agent) => agent.parser) ?? []);
  let snapshot = $derived(sample && selected
    ? { ...sample, agents: candidates.filter((agent) => selected?.includes(agent.id)) }
    : sample);
  const wide = new MediaQuery("(min-width: 1220px)");
  let horizontal = $state(localStorage.getItem("tide-navigation") === "top");
  let sidebar = $derived(wide.current && !horizontal);
  let sourceOptions = $derived([
    ...(!selected || (snapshot?.agents.length ?? 0) > 1
      ? [{ value: "all", label: "用量汇总", running: false }] : []),
    ...(snapshot?.agents ?? [])
      .filter((agent) => agent.parser && (selected || agent.running || agent.all.messages || agent.last_activity != null || agent.id === $activeProvider))
      .map((agent) => ({ value: agent.id, label: agent.name, running: agent.running })),
  ]);
  let sampleError = $state("");
  let ballError = $state("");
  let themeError = $state("");
  let theme = $state<Theme>(localStorage.getItem("desktop-theme") === "dark" ? "dark" : "light");
  let themeLabel = $derived(theme === "dark" ? "切换到浅色模式" : "切换到深色模式");
  let currency = $state<Currency>(localStorage.getItem("desktop-currency") === "CNY" ? "CNY" : "USD");
  let ball = $state(false);
  let ballSurface = $state(localStorage.getItem("tide-ball-surface") === "solid" ? "solid" : "glass");
  const surfaces = [{ id: "glass", label: "磨砂玻璃" }, { id: "solid", label: "纯色" }];
  let surfaceMenu: HTMLDivElement;
  let switching = $state(false);
  let sampling: Promise<void> | undefined;
  let applying = $state(false);
  let warnings = $derived([sampleError, ballError, themeError, ...(snapshot?.warnings ?? [])].filter(Boolean));

  setRates({ CNY: CNY_RATE });
  $effect.pre(() => {
    document.documentElement.dataset.theme = theme;
    setCurrency(currency);
    settings.update((current) => ({ ...current, theme, currency, language: "zh-Hans" }));
  });

  $effect(() => {
    localStorage.setItem("desktop-theme", theme);
    void getCurrentWindow().setTheme(theme).then(
      () => { themeError = ""; },
      (error) => { themeError = "窗口主题设置失败，" + String(error); },
    );
  });

  // 首次看板请求完成后就交还界面。托盘直接打开其他页面和采样失败也能正常退出启动页。
  $effect(() => {
    if (launching && (sampleError || (snapshot && page !== "dashboard"))) launching = false;
  });

  function navigate(next: Page) {
    if (next !== "dashboard") visitedMonitor = true;
    warningPanel?.hidePopover?.();
    surfaceMenu.hidePopover();
    // 切页只触发一次过渡，保留请求明细的筛选和滚动容器。
    if (page !== next) {
      pageMotion?.cancel();
      if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        pageMotion = viewport.animate(
          [{ opacity: 0.72, transform: "translateY(3px)" }, { opacity: 1, transform: "none" }],
          { duration: 160, easing: "cubic-bezier(0.2, 0, 0, 1)" },
        );
      }
      page = next;
    }
    viewport.scrollTop = 0;
  }

  async function openSession(id: string, agent: string) {
    // 第一次从看板进入明细时，先挂载筛选器，再发起一次准确的查询。
    visitedMonitor = true;
    await tick();
    monitor?.openSession(id, agent);
  }

  function toggleNavigation() {
    horizontal = !horizontal;
    localStorage.setItem("tide-navigation", horizontal ? "top" : "side");
  }

  function chooseSource(provider: string) {
    if (!sidebar && sourceOptions.length === 1) {
      manager.open();
      return;
    }
    $activeProvider = provider;
    navigate("dashboard");
  }

  function handleShortcut(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey) return;
    if (!(isMacOS() ? event.metaKey : event.ctrlKey) || document.querySelector("dialog[open]")) return;
    const tab = pages[Number(event.key) - 1];
    if (!tab) return;
    event.preventDefault();
    navigate(tab.id);
    viewport.focus({ preventScroll: true });
  }

  function switchCurrency(next: Currency) {
    currency = next;
    localStorage.setItem("desktop-currency", currency);
  }

  function chooseSurface(id: string) {
    localStorage.setItem("tide-ball-surface", id);
    ballSurface = id;
    surfaceMenu.hidePopover();
  }

  async function toggleBall(enabled: boolean) {
    if (switching) return;
    switching = true;
    try {
      await invoke(enabled ? "create_float_ball" : "destroy_float_ball");
      ball = enabled;
      localStorage.setItem("desktop-ball", String(enabled));
      ballError = "";
    } catch (error) {
      ballError = "悬浮球切换失败，" + String(error);
    } finally {
      switching = false;
    }
  }

  function loadSelection(): string[] | null {
    try {
      const saved: unknown = JSON.parse(localStorage.getItem(selectionKey) ?? "null");
      if (!Array.isArray(saved)) return null;
      const ids = saved.filter((id): id is string =>
        typeof id === "string" && Object.hasOwn(AGENT_NAMES, id));
      return ids.length ? [...new Set(ids)] : null;
    } catch {
      return null;
    }
  }

  function toggleGrouping() {
    splitProviders = !splitProviders;
    localStorage.setItem(groupingKey, String(splitProviders));
    refresh();
  }

  function refresh() {
    if (sampling || applying) return;
    const grouping = splitProviders;
    sampling = invoke<Snapshot>("snapshot", { agentIds: selected, splitProviders: grouping })
      .then((result) => {
        if (grouping !== splitProviders) return;
        sample = result;
        sampleError = "";
      })
      .catch((error) => { sampleError = "采样失败，" + String(error); })
      .finally(() => {
        sampling = undefined;
        if (grouping !== splitProviders) refresh();
      });
  }

  async function applySelection(ids: string[] | null) {
    const saved = JSON.stringify(ids);
    if (saved === JSON.stringify(selected)) return;
    applying = true;
    try {
      // 等待上一次采样完成，避免旧范围的响应覆盖新数据。
      await sampling;
      const result = await invoke<Snapshot>("snapshot", { agentIds: ids, splitProviders });
      if (ids) localStorage.setItem(selectionKey, saved);
      else localStorage.removeItem(selectionKey);
      selected = ids;
      sample = result;
      sampleError = "";
      $activeProvider = ids?.length === 1 ? ids[0] : "all";
      viewport.scrollTop = 0;
    } catch (error) {
      // 用户取消或重试前，先让各窗口回到上次保存的范围。
      sample = await invoke<Snapshot>("snapshot", { agentIds: selected, splitProviders });
      throw error;
    } finally {
      applying = false;
    }
  }

  // 隐藏时由悬浮球驱动增量采样。两个窗口都不显示时只低频追平会话，恢复时立即刷新。
  $effect(() => {
    if (background) {
      if (ball) return;
      const idle = window.setInterval(() => {
        if (sampling || applying) return;
        sampling = invoke<void>("ball_summary")
          .catch((error) => { sampleError = "后台采样失败，" + String(error); })
          .finally(() => {
            sampling = undefined;
            if (!background) refresh();
          });
      }, 15_000);
      return () => window.clearInterval(idle);
    }
    untrack(refresh);
    const timer = window.setInterval(refresh, 1000);
    return () => window.clearInterval(timer);
  });

  onMount(() => {
    type Action = "agents" | "ball" | "update" | "shown" | "hidden" | "close" | "quit" | "quit-hidden";
    const unlisten = getCurrentWindow().listen<Action>("tide-tray", ({ payload }) => {
      if (payload === "shown" || payload === "hidden") background = payload === "hidden";
      else if (payload === "update") void updates.open();
      else if (payload === "agents") navigate("agents");
      else if (payload === "ball") void toggleBall(!ball);
      else void closeDialog.open(payload);
    }).catch((error) => {
      ballError = "无法连接托盘菜单，" + String(error);
    });
    // 首次采样先将所选 Agent 同步给两个窗口共用的采集器。
    refresh();
    if (localStorage.getItem("desktop-ball") !== "false") void toggleBall(true);
    return () => { void unlisten.then((stop) => stop?.()); };
  });
</script>

<svelte:window onkeydown={handleShortcut} />
<svelte:document onvisibilitychange={() => { background = document.hidden; }} />

{#snippet sources()}
  <Toggle
    active={$activeProvider}
    options={sourceOptions}
    desktop
    vertical={sidebar}
    showSelection={page === "dashboard"}
    brandTheming={false}
    onChange={chooseSource}
  />
{/snippet}

<CloseDialog bind:this={closeDialog} {ball} />
<UpdateDialog bind:this={updates} />

{#if launching}
  <LaunchScreen />
{/if}

<div class="desktop" class:sidebar inert={launching}>
  <header>
    <div class="rail">
      <div class="brand">
        <img src={icon} alt="" />Tide
        {#if wide.current}
          <button class="layout" aria-label={sidebar ? "切换到顶部导航" : "切换到侧边导航"}
            title={sidebar ? "切换到顶部导航" : "切换到侧边导航"} onclick={toggleNavigation}>
            <Icon name="columns" size={15} />
          </button>
        {/if}
      </div>
      <nav aria-label="监控页面" style:--count={pages.length} style:--index={navIndex}>
        {#each pages as tab, index}
          <button
            class:active={page === tab.id}
            aria-current={page === tab.id ? "page" : undefined}
            aria-keyshortcuts={(isMacOS() ? "Meta+" : "Control+") + (index + 1)}
            title={tab.title + "  " + shortcutKey + (index + 1)}
            onclick={() => navigate(tab.id)}
          >
            <Icon name={tab.icon} size={sidebar ? 16 : 15} />{tab.title}
            {#if sidebar && tab.id === "agents" && snapshot?.active_sessions.length}
              <span class="nav-count">{snapshot.active_sessions.length}</span>
            {/if}
          </button>
        {/each}
      </nav>
      {#if sidebar && snapshot}
        {@const runningCount = sourceOptions.filter((source) => source.running).length}
        <div class="source-nav">
          <h2>我的 Agent{#if runningCount}<span>{runningCount} 个运行中</span>{/if}</h2>
          {@render sources()}
        </div>
      {/if}
    </div>
    <div class="tools">
      {#if sidebar}
        <h1>
          {pages[navIndex].title}
          {#if page === "dashboard" && $activeProvider !== "all"}
            <Icon name="right" size={14} /><span>{AGENT_NAMES[$activeProvider] ?? $activeProvider}</span>
          {/if}
        </h1>
      {/if}
      {#if page !== "agents" || !sidebar}
        <button class="manage grouping" class:reserved={page === "agents"} class:filtered={splitProviders}
          role="switch" aria-checked={splitProviders} aria-label="按供应商区分" disabled={applying}
          title={splitProviders ? "已按供应商区分，点击合并同名模型" : "按供应商区分同名模型，不影响费用和用量"}
          onclick={toggleGrouping}>
          <Icon name={splitProviders ? "check" : "models"} size={15} />
          <span>区分供应商</span>
        </button>
      {/if}
      <button class="manage" class:filtered={selected !== null} disabled={!sample}
        aria-label="管理 Agent" aria-haspopup="dialog" title="选择所有页面和悬浮球展示的 Agent"
        onclick={() => manager.open()}>
        <Icon name="filters" size={16} />
        <span>{selected ? "已选 " + selected.length + " 个 Agent" : "管理 Agent"}</span>
      </button>
      <div class="currencies" role="group" aria-label="费用币种" title={"参考汇率 1 USD = " + CNY_RATE + " CNY"}>
        {#each currencies as unit}
          <button aria-pressed={currency === unit} onclick={() => switchCurrency(unit)}>{unit}</button>
        {/each}
      </div>
      <button class="theme" onclick={() => theme = theme === "dark" ? "light" : "dark"}
        title={themeLabel} aria-label={themeLabel}>
        <Icon name={theme === "dark" ? "sun" : "moon"} size={16} />
      </button>
      <div class="ball" aria-busy={switching}>
        <ToggleSwitch checked={ball} label="悬浮球" onChange={toggleBall} />
        <button class="surface-picker" popovertarget="surface-menu" title="设置悬浮球外观" aria-label="悬浮球外观">
          悬浮球<Icon name="down" size={13} />
        </button>
      </div>
      <div bind:this={surfaceMenu} id="surface-menu" popover="auto" role="group" aria-label="悬浮球外观">
        {#each surfaces as option}
          <button aria-pressed={ballSurface === option.id} onclick={() => chooseSurface(option.id)}>
            <span class:glass={option.id === "glass"}></span>
            {option.label}
            {#if ballSurface === option.id}<Icon name="check" size={15} />{/if}
          </button>
        {/each}
      </div>
    </div>
  </header>

  <main bind:this={viewport} tabindex="-1" aria-label={pages[navIndex].title}>
    {#if snapshot}
      {#key selected}
        {#if page === "dashboard"}
          <UsageDashboard {snapshot} {currency} {splitProviders} {openSession} custom={selected !== null} optionCount={sourceOptions.length}
            onReady={launching ? () => { launching = false; } : undefined}
            filters={sidebar ? undefined : sources} />
        {/if}
        {#if visitedMonitor}
          <MonitorViews bind:this={monitor} {background} {snapshot} {currency} {splitProviders} {page} {navigate} custom={selected !== null} />
        {/if}
      {/key}
    {:else if sampleError}
      <div class="loading" role="alert">
        <strong>暂时无法读取本地会话</strong>
        <p>{sampleError}</p>
        <button onclick={refresh}>重新读取</button>
      </div>
    {/if}
  </main>

  <AgentManager bind:this={manager} agents={candidates} {selected} onApply={applySelection} />

  <footer>
    {#if snapshot}
      <span class="sample" class:failed={sampleError} title="每秒读取本地会话">
        <i></i>{sampleError ? "采样中断" : "本地采样"}<time>{fmtTime(snapshot.now)}</time>
      </span>
      <button title="查看 Agent 速览" onclick={() => navigate("agents")}>
        <Icon name="agents" size={15} />{snapshot.active_sessions.length} 个活跃会话
      </button>
      <button title="查看请求明细" onclick={() => navigate("requests")}>
        <Icon name="logs" size={14} />{fmtInt(snapshot.history_count)} 条记录
      </button>
      {#if !snapshot.backfill.done}
        {@const { total, remaining } = snapshot.backfill}
        <span class="importing" title={"已读取 " + fmtInt(total - remaining) + " / " + fmtInt(total)}>
          正在读取历史
          <progress max={total || 1} value={total ? total - remaining : undefined}></progress>
          {#if total}{Math.floor((total - remaining) * 100 / total)}%{/if}
        </span>
      {/if}
    {/if}
    <button class="update" aria-haspopup="dialog" title="检查 Tide 更新" aria-label="检查更新" onclick={() => updates.open()}>
      <Icon name="tray" size={14} /><span>检查更新</span>
    </button>
    {#if warnings.length}
      <button class="warnings" popovertarget="sample-warnings">
        {warnings.length} 条提示<Icon name="down" size={13} />
      </button>
      <div bind:this={warningPanel} id="sample-warnings" popover="auto">
        <div class="warning-title">
          采样与窗口提示
          <button popovertarget="sample-warnings" popovertargetaction="hide" aria-label="关闭提示">
            <Icon name="close" size={15} />
          </button>
        </div>
        <ul>{#each warnings as warning}<li>{warning}</li>{/each}</ul>
      </div>
    {/if}
    {#if snapshot}
      {@const total = totalTokens(snapshot.totals.all)}
      <div class="totals">
        {#if snapshot.backfill.done}
          <button class="rate" title="近 60 秒平均输出吞吐量，点击查看运行总览" onclick={() => navigate("live")}>
            <Icon name="activity" size={15} />{snapshot.totals.throughput.toFixed(1)} tok/s
          </button>
        {/if}
        <button class="history" title={fmtInt(total) + " Token，点击查看历史分析"} onclick={() => navigate("history")}>
          {selected ? "所选累计" : "累计"} <b>{formatChineseNumber(total, { decimals: 2 })}</b> Token
          <Icon name="right" size={14} />
        </button>
      </div>
    {/if}
  </footer>
</div>

<style>
  .desktop {
    --gutter: clamp(12px, 1.15vw, 20px);
    --highlight: var(--tide);
    --status-h: 30px;
    --switch-w: 28px;
    --switch-h: 17px;
    display: grid;
    grid-template: 52px minmax(0, 1fr) var(--status-h) / minmax(0, 1fr);
    height: 100%;
    font: 400 13px/1.4 var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  .rail { display: contents; }
  header, footer {
    padding: 0 var(--gutter);
    background: var(--surface);
    color: var(--t2);
  }
  header {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: clamp(16px, 2.4vw, 36px);
    border-bottom: 1px solid var(--border);
  }
  .brand, .tools, .currencies, .ball, footer, .sample, .importing, .totals, .warning-title, button {
    display: flex;
    align-items: center;
    white-space: nowrap;
  }
  .brand {
    gap: 6px;
    color: var(--t1);
    font: italic 700 21px/1 var(--font-ui);
    letter-spacing: -.8px;
  }
  .tools .manage {
    padding: 0 9px;
    height: 28px;
    font-weight: 500;
    font-size: 12px;
    border: 1px solid var(--border);
    box-shadow: 0 1px 2px #0c203008;
  }
  .manage.filtered {
    color: var(--highlight);
    border-color: color-mix(in srgb, currentColor 25%, transparent);
    background: color-mix(in srgb, currentColor 8%, transparent);
  }
  .manage:disabled { opacity: .55; cursor: default; }
  img { width: 28px; height: 28px; border-radius: 27%; box-shadow: 0 1px 4px #1111; }
  button {
    background: transparent;
    border: 0;
    color: inherit;
    font: inherit;
    cursor: var(--cursor-action);
    gap: 7px;
    justify-content: center;
    border-radius: 7px;
    transition: background-color var(--t-fast), color var(--t-fast), transform var(--t-fast) var(--ease-out);
  }
  button:hover { background: var(--surface-hover); color: var(--t1); }
  button:active { background: var(--surface-press); }
  .tools > button:active, .brand button:active, footer button:active { transform: scale(.97); }
  .theme :global(svg) { transition: transform var(--t-normal) var(--ease-out); }
  .theme:hover :global(svg) { transform: rotate(-14deg); }
  nav {
    display: grid;
    grid-template-columns: repeat(var(--count), minmax(0, 1fr));
    align-items: center;
    width: min(100%, 530px);
    align-self: stretch;
    position: relative;
    isolation: isolate;
  }
  nav::before {
    content: "";
    position: absolute;
    z-index: -1;
    bottom: -1px;
    width: calc(100% / var(--count));
    height: 2px;
    background: var(--highlight);
    transform: translateX(calc(100% * var(--index))) scaleX(.68);
    transition: transform var(--t-normal) var(--ease-out);
  }
  nav button { min-width: 0; height: 30px; font-weight: 500; border-radius: 6px; }
  nav button.active { color: var(--highlight); font-weight: 600; background: transparent; }
  .tools { justify-self: end; gap: 8px; font-size: 12px; }
  /* 顶栏切到速览时保留原来的导航宽度，避免鼠标下的标签换位。 */
  .grouping.reserved { visibility: hidden; }
  .currencies {
    position: relative;
    padding: 2px;
    background: var(--surface-2);
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
  }
  .currencies::before {
    content: "";
    position: absolute;
    inset: 2px auto 2px 2px;
    width: 36px;
    background: var(--surface);
    border-radius: 5px;
    box-shadow: 0 1px 3px #03172c20;
    transition: transform var(--t-normal) var(--ease-out);
  }
  .currencies:has(button:last-child[aria-pressed="true"])::before { transform: translateX(100%); }
  .currencies button { position: relative; width: 36px; height: 22px; font-size: 11px; font-weight: 600; border-radius: 5px; }
  .currencies button[aria-pressed="true"] { color: var(--tide); background: transparent; }
  .theme { width: 28px; height: 28px; }
  .ball { gap: 7px; border-left: 1px solid var(--border); padding-left: 12px; }
  .surface-picker { order: -1; gap: 3px; padding: 5px 4px; }
  .surface-picker :global(svg) { color: var(--t3); transition: transform var(--t-normal) var(--ease-out); }
  .tools:has(#surface-menu:popover-open) .surface-picker :global(svg) { transform: rotate(180deg); }
  #surface-menu {
    position: fixed;
    inset: 46px var(--gutter) auto auto;
    margin: 0;
    padding: 4px;
    background: var(--surface);
    color: var(--t2);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: 0 5px 20px #0e213c20;
    font: 400 12px/1.4 var(--font-ui);
    transform-origin: top right;
  }
  #surface-menu:popover-open, #sample-warnings:popover-open { animation: appear var(--t-fast) var(--ease-out); }
  @keyframes appear { from { opacity: .5; transform: translateY(-3px); } }
  #surface-menu button { width: 142px; height: 32px; padding: 0 8px; gap: 9px; justify-content: flex-start; }
  #surface-menu button[aria-pressed="true"] { color: var(--tide); font-weight: 550; }
  #surface-menu span { width: 16px; height: 16px; border-radius: 50%; background: var(--surface-2); border: 1px solid var(--border); }
  #surface-menu .glass { background: linear-gradient(135deg, #fff 10%, #bad4fc 60%, #8fafe3); }
  #surface-menu :global(svg) { margin-left: auto; }
  .ball[aria-busy="true"] { opacity: .65; pointer-events: none; }

  main {
    min-width: 0;
    overflow: auto;
    padding: clamp(9px, 1.2vh, 14px) var(--gutter);
    outline: none;
    background: var(--bg);
    scrollbar-width: thin;
  }
  .loading { height: 100%; display: flex; flex-direction: column; justify-content: center; align-items: center; gap: 13px; color: var(--t2); }
  .loading strong { font-size: var(--fs-title); font-weight: 550; color: var(--t1); }
  .loading p { max-width: min(530px, 85vw); user-select: text; }
  .loading button { border: 1px solid var(--border); padding: 7px 14px; }

  footer { gap: 6px; font-size: 11.5px; border-top: 1px solid var(--border); }
  footer button { height: 23px; padding: 0 8px; border-radius: 5px; }
  footer button :global(svg) { color: var(--t3); }
  footer button:hover :global(svg), .rate :global(svg) { color: var(--highlight); }
  .update { gap: 5px; }
  .totals { gap: 10px; margin-left: auto; margin-right: -8px; }
  .history { gap: 4px; }
  .history b { color: var(--t1); font-weight: 600; }
  .sample { color: var(--t2); font-weight: 500; gap: 9px; margin-right: 5px; }
  .sample::after {
    content: "";
    margin-left: 10px;
    height: 13px;
    width: 1px;
    background: var(--border);
  }
  time { font-weight: 400; color: var(--t3); }
  i { width: 6px; height: 6px; border-radius: 50%; color: var(--ch-plus); background: currentColor; box-shadow: 0 0 0 3px color-mix(in srgb, currentColor 12%, transparent); }
  .failed, .failed i { color: var(--ch-minus); }
  .importing { gap: 7px; margin-inline: 8px; }
  .importing progress { width: 62px; height: 6px; accent-color: var(--highlight); }
  .warnings { color: light-dark(#93610c, #e8b168); gap: 4px; }
  .warnings :global(svg) { transform: rotate(180deg); color: inherit; }
  #sample-warnings {
    position: fixed;
    inset: auto auto calc(var(--status-h) + 8px) var(--gutter);
    background: var(--surface);
    border-radius: 12px;
    width: min(480px, 85vw);
    color: var(--t2);
    white-space: normal;
    border: 1px solid var(--border);
    font: 400 13px/1.6 var(--font-ui);
    box-shadow: 0 8px 36px #0003;
  }
  .warning-title { justify-content: space-between; padding: 10px 12px 10px 16px; font-weight: 600; color: var(--t1); }
  ul { max-height: 42vh; overflow: auto; list-style: none; }
  li { padding: 10px 16px; user-select: text; border-top: 1px solid var(--border); }
  .brand .layout {
    color: var(--t3);
    width: 26px;
    height: 26px;
    margin-left: auto;
  }
  .layout:hover { color: var(--t1); }
  .desktop.sidebar {
    grid-template-columns: clamp(184px, 13vw, 204px) minmax(0, 1fr);
    grid-template-areas: "rail toolbar" "rail content" "rail status";
  }
  .sidebar header { display: contents; }
  .sidebar main { grid-area: content; }
  .sidebar footer { grid-area: status; }
  .sidebar .tools {
    grid-area: toolbar;
    justify-self: stretch;
    background: var(--surface);
    padding: 0 var(--gutter);
    border-bottom: 1px solid var(--border);
  }
  h1 {
    margin: 0 auto 0 0;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 15px;
    color: var(--t1);
    font-weight: 620;
  }
  h1 span { font-size: 13px; font-weight: 500; color: var(--t2); }
  h1 :global(svg) { color: var(--t3); }
  .sidebar .rail {
    grid-area: rail;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    padding: 0 10px;
    min-width: 0;
    border-right: 1px solid var(--border);
  }
  .sidebar .brand { padding-inline: 6px 0; min-height: 52px; }
  .sidebar nav {
    --row: 34px;
    --space: 3px;
    grid-template-columns: 1fr;
    gap: var(--space);
    padding: 8px 0 14px;
    border-bottom: 1px solid var(--border);
  }
  .sidebar nav::before { display: none; }
  .sidebar nav::after {
    content: "";
    position: absolute;
    pointer-events: none;
    inset: 8px 0 auto;
    height: var(--row);
    border-radius: 7px;
    background: var(--tide-soft);
    z-index: -1;
    transform: translateY(calc((100% + var(--space)) * var(--index)));
    transition: transform var(--t-normal) var(--ease-out);
  }
  .sidebar nav button {
    width: 100%;
    height: var(--row);
    padding-inline: 10px;
    gap: 10px;
    justify-content: flex-start;
  }
  .sidebar nav button.active { color: var(--tide); }
  .nav-count {
    margin-left: auto;
    min-width: 18px;
    padding: 0 4px;
    font-size: 11px;
    line-height: 18px;
    background: var(--surface-2);
    border-radius: 5px;
  }
  .source-nav { display: flex; flex-direction: column; min-height: 0; padding-bottom: 8px; }
  h2 {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 12px;
    font-weight: 600;
    color: var(--t2);
    margin: 16px 10px 7px;
  }
  h2 span { color: var(--t3); font-size: 11px; font-weight: 400; }
  @media (max-width: 1220px) {
    header { gap: 20px; }
    .tools { gap: 7px; }
    .ball { padding-left: 10px; gap: 7px; }
    .tools .manage { padding: 0 9px; }
  }
  @media (max-width: 1150px) {
    .manage span { display: none; }
    .tools .manage { padding: 0; width: 28px; }
    nav button { gap: 5px; }
    .tools .grouping { width: auto; padding: 0 8px; }
    .grouping span { display: inline; }
  }
  @media (max-width: 1000px) {
    nav :global(svg), .rate { display: none; }
    footer { gap: 3px; }
    footer button { padding: 0 5px; }
    .importing progress { display: none; }
    .sample::after { margin-left: 2px; }
    footer:has(.importing) .update span { display: none; }
  }
  @media (max-width: 940px) {
    header { gap: 12px; }
    .brand { font-size: 0; gap: 0; }
    .tools { gap: 5px; }
  }
  @media (max-width: 820px) {
    .brand { font-size: 0; gap: 0; }
    .tools { gap: 3px; }
    .ball { font-size: 0; padding-left: 4px; }
    .sample::after, footer button :global(svg), .importing { display: none; }
  }
  @media (max-height: 700px) {
    .desktop { grid-template-rows: 46px minmax(0, 1fr) var(--status-h); --status-h: 28px; }
  }
</style>
