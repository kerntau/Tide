<script lang="ts">
  import { localNotice, msg } from "./lib/i18n/desktop.js";
  import { changeLanguage, locale } from "./lib/i18n/language.js";
  import { onMount, tick } from "svelte";
  import Toggle from "./lib/components/Toggle.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isMacOS } from "./lib/utils/platform";
  import icon from "./lib/assets/app-icon.png";
  import AgentManager from "./lib/components/AgentManager.svelte";
  import CommandPalette, { type TideAction } from "./lib/components/CommandPalette.svelte";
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
  import { formatCompact } from "./lib/monitor/requestLog";
  import { AGENT_NAMES, CNY_RATE, fmtInt, fmtTime, totalTokens, type Currency, type Snapshot, type RequestWindow } from "./lib/monitor/types";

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
  let origin = $state<(typeof pages)[number]>();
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
  let palette: ReturnType<typeof CommandPalette>;
  let closeDialog: ReturnType<typeof CloseDialog>;
  let updates: ReturnType<typeof UpdateDialog>;
  let selected = $state.raw<string[] | null>(loadSelection());
  let sample = $state.raw<Snapshot | null>(null);
  // 统计和明细已由采样器按范围筛选，完整的候选列表只交给管理窗口。
  let candidates = $derived(sample?.agents.filter((agent) => agent.parser) ?? []);
  let snapshot = $derived(sample && selected
    ? { ...sample, agents: candidates.filter((agent) => selected?.includes(agent.id)) }
    : sample);
  let sourceOptions = $derived([
    ...(!selected || (snapshot?.agents.length ?? 0) > 1
      ? [{ value: "all", label: msg("用量汇总"), running: false }] : []),
    ...(snapshot?.agents ?? [])
      .filter((agent) => agent.parser && (selected || agent.running || agent.all.messages || agent.last_activity != null || agent.id === $activeProvider))
      .map((agent) => ({ value: agent.id, label: agent.name, running: agent.running })),
  ]);
  let sampleError = $state<(() => string) | null>(null);
  let ballError = $state<(() => string) | null>(null);
  let languageError = $state<(() => string) | null>(null);
  let themeError = $state<(() => string) | null>(null);
  let theme = $state<Theme>(localStorage.getItem("desktop-theme") === "dark" ? "dark" : "light");
  let themeLabel = $derived(theme === "dark" ? msg("切换到浅色模式") : msg("切换到深色模式"));
  let currency = $state<Currency>(localStorage.getItem("desktop-currency") === "CNY" ? "CNY" : "USD");
  let ball = $state(false);
  let ballSurface = $state(localStorage.getItem("tide-ball-surface") === "solid" ? "solid" : "glass");
  const surfaces = $derived([{ id: "glass", label: msg("磨砂玻璃") }, { id: "solid", label: msg("纯色") }]);
  let surfaceMenu: HTMLDivElement;
  let switching = $state(false);
  let sampling: Promise<void> | undefined;
  let applying = $state(false);
  const warnings = $derived([
    sampleError?.(), ballError?.(), themeError?.(), languageError?.(), ...(snapshot?.warnings ?? []),
  ].filter((text): text is string => !!text));

  const languageAction = $derived($locale === "en" ? "切换至简体中文" : "Switch to English");

  function switchLanguage() {
    changeLanguage($locale === "en" ? "zh-Hans" : "en");
  }

  $effect(() => {
    const english = $locale === "en";
    let active = true;
    languageError = null;
    void invoke("set_tray_language", { english }).catch((error) => {
      if (active) languageError = () => msg("托盘语言切换失败，") + String(error);
    });
    return () => { active = false; };
  });

  setRates({ CNY: CNY_RATE });
  $effect.pre(() => {
    document.documentElement.dataset.theme = theme;
    setCurrency(currency);
    settings.update((current) => ({ ...current, theme, currency }));
  });

  $effect(() => {
    localStorage.setItem("desktop-theme", theme);
    void getCurrentWindow().setTheme(theme).then(
      () => { themeError = null; },
      (error) => { themeError = () => msg("窗口主题设置失败，") + String(error); },
    );
  });

  // 首次看板请求完成后就交还界面。托盘直接打开其他页面和采样失败也能正常退出启动页。
  $effect(() => {
    if (launching && (sampleError || (snapshot && page !== "dashboard"))) launching = false;
  });

  function navigate(next: Page, drillDown = false) {
    if (next !== "dashboard") visitedMonitor = true;
    warningPanel?.hidePopover?.();
    surfaceMenu.hidePopover();
    // 切页只触发一次过渡，保留请求明细的筛选和滚动容器。
    if (page !== next) {
      origin = drillDown && next === "requests" ? pages[navIndex] : undefined;
      pageMotion?.cancel();
      if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        pageMotion = viewport.animate(
          [{ opacity: 0.72, transform: "translateY(3px)" }, { opacity: 1, transform: "none" }],
          { duration: 160, easing: "cubic-bezier(0.2, 0, 0, 1)" },
        );
      }
      page = next;
      refresh();
    }
    viewport.scrollTop = 0;
  }

  function returnToOrigin() {
    if (!origin) return;
    navigate(origin.id);
    viewport.focus({ preventScroll: true });
  }

  async function openSession(id: string, agent: string) {
    // 第一次从看板进入明细时，先挂载筛选器，再发起一次准确的查询。
    visitedMonitor = true;
    await tick();
    monitor?.openSession(id, agent);
  }

  async function openWindow(scope: RequestWindow) {
    visitedMonitor = true;
    await tick();
    monitor?.openWindow(scope);
  }

  function chooseSource(provider: string) {
    $activeProvider = provider;
    navigate("dashboard");
  }

  async function inspectRequests(issue = "", term = "") {
    visitedMonitor = true;
    await tick();
    monitor?.inspectRequests(issue, term);
  }

  function openCommands() {
    if (!snapshot || launching) return;
    const actions: TideAction[] = [
      { title: msg("搜索全部请求"), group: msg("常用操作"), icon: "search", terms: "历史 日志 模型 查找 find logs history model",
        shortcut: shortcutKey + "F", run: () => void inspectRequests() },
      { title: msg("排查异常请求"), group: msg("常用操作"), icon: "activity", detail: msg("近 1 小时"),
        terms: "失败 报错 限流 超时 错误 断开 error", run: () => void inspectRequests("failed") },
      { title: msg("查看慢请求"), group: msg("常用操作"), icon: "clock", detail: msg("近 1 小时 · 耗时 ≥ 30 秒"),
        terms: "延迟 慢速 latency", run: () => void inspectRequests("slow") },
    ];
    pages.forEach((tab, index) => actions.push({
      title: msg(tab.title), group: msg("页面"), icon: tab.icon, terms: tab.id,
      shortcut: shortcutKey + (index + 1), run: () => navigate(tab.id),
    }));
    for (const session of snapshot.active_sessions) {
      if (!session.has_requests) continue;
      actions.push({
        title: session.project || AGENT_NAMES[session.agent] || session.agent,
        group: msg("追溯活跃会话"), agent: session.agent, terms: session.id + " " + (AGENT_NAMES[session.agent] ?? ""),
        detail: [session.model, session.id.slice(0, 8)].filter(Boolean).join(" · "),
        run: () => void openSession(session.id, session.agent),
      });
    }
    for (const source of sourceOptions) {
      actions.push({
        title: source.label, group: msg("查看用量"), icon: "models", agent: source.value === "all" ? undefined : source.value,
        detail: source.running ? msg("运行中") : "", run: () => chooseSource(source.value),
      });
    }
    actions.push(
      { title: msg("管理 Agent"), group: msg("显示与偏好"), icon: "filters", terms: "选择来源 设置 settings sources", run: () => manager.open() },
      { title: splitProviders ? msg("合并同名模型") : msg("按供应商区分模型"), group: msg("显示与偏好"), icon: "models", run: toggleGrouping },
      { title: ball ? msg("隐藏悬浮球") : msg("显示悬浮球"), group: msg("显示与偏好"), icon: "activity", run: () => void toggleBall(!ball) },
      { title: languageAction, group: msg("显示与偏好"), icon: "globe", terms: "语言 language 中文 English", run: switchLanguage },
      { title: themeLabel, group: msg("显示与偏好"), icon: theme === "dark" ? "sun" : "moon", terms: "外观 主题 theme appearance", run: toggleTheme },
      { title: currency === "CNY" ? msg("费用显示为美元") : msg("费用显示为人民币"), group: msg("显示与偏好"),
        icon: "coins", terms: "币种 CNY USD", run: () => switchCurrency(currency === "CNY" ? "USD" : "CNY") },
      { title: msg("检查更新"), group: msg("显示与偏好"), icon: "tray", run: () => void updates.open() },
    );
    palette.open(actions);
  }

  function toggleTheme() {
    theme = theme === "dark" ? "light" : "dark";
  }

  function handleShortcut(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.shiftKey || launching || document.querySelector("dialog[open]")) return;
    if (origin && event.altKey && event.key === "ArrowLeft" && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      returnToOrigin();
      return;
    }
    if (event.altKey || !(isMacOS() ? event.metaKey : event.ctrlKey)) return;
    const key = event.key.toLowerCase();
    if (key === "k" || key === "f") {
      event.preventDefault();
      if (key === "k") openCommands();
      else void inspectRequests();
      return;
    }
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
      ballError = null;
    } catch (error) {
      ballError = () => msg("悬浮球切换失败，") + String(error);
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

  function refresh(incremental = false) {
    if (sampling || applying) return;
    const grouping = splitProviders;
    const view = page;
    sampling = invoke<Snapshot | null>("snapshot", { agentIds: selected, splitProviders: grouping, view, incremental })
      .then((result) => {
        if (grouping !== splitProviders || view !== page) return;
        if (result) sample = result;
        sampleError = null;
      })
      .catch((error) => { sampleError = () => msg("采样失败，") + String(error); })
      .finally(() => {
        sampling = undefined;
        if (grouping !== splitProviders || view !== page) refresh();
      });
  }

  async function applySelection(ids: string[] | null) {
    const saved = JSON.stringify(ids);
    if (saved === JSON.stringify(selected)) return;
    applying = true;
    try {
      // 等待上一次采样完成，避免旧范围的响应覆盖新数据。
      await sampling;
      const result = await invoke<Snapshot>("snapshot", { agentIds: ids, splitProviders, view: page });
      if (ids) localStorage.setItem(selectionKey, saved);
      else localStorage.removeItem(selectionKey);
      selected = ids;
      sample = result;
      sampleError = null;
      $activeProvider = ids?.length === 1 ? ids[0] : "all";
      viewport.scrollTop = 0;
    } catch (error) {
      // 用户取消或重试前，先让各窗口回到上次保存的范围。
      sample = await invoke<Snapshot>("snapshot", { agentIds: selected, splitProviders, view: page });
      throw error;
    } finally {
      applying = false;
    }
  }

  let samplingInterval = $derived(!sample?.backfill.done ? 140
    : !sample.totals.sessions ? 900 : page === "dashboard" || page === "history" ? 480 : 240);

  // 隐藏时由悬浮球驱动增量采样。两个窗口都不显示时只低频追平会话，恢复时立即刷新。
  $effect(() => {
    if (background) {
      if (ball) return;
      const idle = window.setInterval(() => {
        if (sampling || applying) return;
        sampling = invoke<void>("ball_summary")
          .catch((error) => { sampleError = () => msg("后台采样失败，") + String(error); })
          .finally(() => {
            sampling = undefined;
            if (!background) refresh();
          });
      }, 15_000);
      return () => window.clearInterval(idle);
    }
    // 正在写入时优先显示新事件。采样器在同一秒内没有变化时只返回空响应。
    const timer = window.setInterval(() => refresh(true), samplingInterval);
    return () => window.clearInterval(timer);
  });

  onMount(() => {
    type Action = "agents" | "ball" | "update" | "shown" | "hidden" | "close" | "quit" | "quit-hidden";
    type Target = { view: "agents" | "live" } | { view: "session"; agent: string; session: string };
    const desktop = getCurrentWindow();
    const inspect = desktop.listen<Target>("tide-inspect", async ({ payload }) => {
      // 启动阶段球可能先收到数据，先挂载监控页再传递会话或清除旧的来源筛选。
      if (!sample) await sampling;
      if (payload.view === "session") await openSession(payload.session, payload.agent);
      else if (payload.view === "live" && monitor) monitor.showAllLive();
      else navigate(payload.view);
    }).catch((error) => {
      ballError = () => msg("无法连接悬浮球，") + String(error);
    });
    const unlisten = desktop.listen<Action>("tide-tray", ({ payload }) => {
      if (payload === "shown" || payload === "hidden") {
        background = payload === "hidden";
        if (!background) refresh();
      }
      else if (payload === "update") void updates.open();
      else if (payload === "agents") navigate("agents");
      else if (payload === "ball") void toggleBall(!ball);
      else void closeDialog.open(payload);
    }).catch((error) => {
      ballError = () => msg("无法连接托盘菜单，") + String(error);
    });
    // 首次采样先将所选 Agent 同步给两个窗口共用的采集器。
    refresh();
    if (localStorage.getItem("desktop-ball") !== "false") void toggleBall(true);
    return () => {
      void inspect.then((stop) => stop?.());
      void unlisten.then((stop) => stop?.());
    };
  });
</script>

<svelte:window onkeydown={handleShortcut} />
<svelte:document onvisibilitychange={() => { background = document.hidden; }} />

<CloseDialog bind:this={closeDialog} {ball} />
<UpdateDialog bind:this={updates} />
<CommandPalette bind:this={palette} search={(term) => void inspectRequests("", term)} />

{#if launching}
  <LaunchScreen />
{/if}

<div class="desktop" inert={launching}>
  <header>
    <div class="rail">
      <div class="brand">
        <img src={icon} alt="" />Tide
      </div>
      <button class="command-trigger" title={msg("搜索页面、Agent、会话或请求")} aria-haspopup="dialog"
        aria-keyshortcuts={isMacOS() ? "Meta+k" : "Control+k"} disabled={!sample} onclick={openCommands}>
        <Icon name="search" size={15} />{msg("快捷操作")}<kbd>{isMacOS() ? "⌘ K" : "Ctrl K"}</kbd>
      </button>
      <nav aria-label={msg("监控页面")} style:--index={navIndex}>
        {#each pages as tab, index}
          <button
            class:active={page === tab.id}
            aria-current={page === tab.id ? "page" : undefined}
            aria-keyshortcuts={(isMacOS() ? "Meta+" : "Control+") + (index + 1)}
            title={msg(tab.title) + "  " + shortcutKey + (index + 1)}
            onclick={() => navigate(tab.id)}
          >
            <Icon name={tab.icon} size={16} />{msg(tab.title)}
            {#if tab.id === "agents" && snapshot?.active_sessions.length}
              <span class="nav-count" title={msg("{0} 个活跃会话", snapshot.active_sessions.length)}>{snapshot.active_sessions.length}</span>
            {/if}
          </button>
        {/each}
      </nav>
      {#if snapshot}
        {@const runningCount = sourceOptions.filter((source) => source.running).length}
        <div class="source-nav">
          <h2>{msg("我的 Agent")}
            {#if runningCount}<span>{msg("活跃 {0}", runningCount)}</span>{/if}
            <button class="configure" class:filtered={selected !== null}
              aria-label={msg("管理 Agent")} aria-haspopup="dialog"
              title={selected ? msg("管理 Agent · 已选 {0} 个", selected.length) : msg("管理所有页面和悬浮球展示的 Agent")}
              onclick={() => manager.open()}><Icon name="filters" size={14} /></button>
          </h2>
          <Toggle
            active={$activeProvider}
            options={sourceOptions}
            desktop
            vertical
            showSelection={page === "dashboard"}
            brandTheming={false}
            onChange={chooseSource}
          />
        </div>
      {/if}
    </div>
    <div class="tools">
      <h1>
        {#if origin}
          <button class="return-link" title={msg("返回{0}", msg(origin.title)) + "  Alt+←"} aria-keyshortcuts="Alt+ArrowLeft"
            aria-label={msg("返回{0}", msg(origin.title))} onclick={returnToOrigin}>
            <Icon name="left" size={14} />{msg(origin.title)}
          </button>
          <span class="slash" aria-hidden="true">/</span>
        {/if}
        {msg(pages[navIndex].title)}
        {#if page === "dashboard" && $activeProvider !== "all"}
          <Icon name="right" size={14} /><span>{AGENT_NAMES[$activeProvider] ?? $activeProvider}</span>
        {/if}
      </h1>
      {#if page !== "agents"}
        <button class="manage grouping" class:filtered={splitProviders}
          role="switch" aria-checked={splitProviders} aria-label={msg("按供应商区分")} disabled={applying}
          title={splitProviders ? msg("已按供应商区分，点击合并同名模型") : msg("按供应商区分同名模型，不影响费用和用量")}
          onclick={toggleGrouping}>
          <Icon name={splitProviders ? "check" : "models"} size={15} />
          <span>{splitProviders ? msg("已区分供应商") : msg("区分供应商")}</span>
        </button>
      {/if}
      <div class="currencies" role="group" aria-label={msg("费用币种")} title={msg("参考汇率 1 USD = ") + CNY_RATE + " CNY"}>
        {#each currencies as unit}
          <button aria-pressed={currency === unit} onclick={() => switchCurrency(unit)}>{unit}</button>
        {/each}
      </div>
      <button class="language" onclick={switchLanguage} title={languageAction} aria-label={languageAction}
        lang={$locale === "en" ? "zh-Hans" : "en"}>
        <Icon name="globe" size={15} />{$locale === "en" ? "中" : "EN"}
      </button>
      <button class="theme" onclick={toggleTheme}
        title={themeLabel} aria-label={themeLabel}>
        <Icon name={theme === "dark" ? "sun" : "moon"} size={16} />
      </button>
      <div class="ball" aria-busy={switching}>
        <ToggleSwitch checked={ball} label={msg("悬浮球")} onChange={toggleBall} />
        <button class="surface-picker" popovertarget="surface-menu" title={msg("设置悬浮球外观")} aria-label={msg("悬浮球外观")}>
          {msg("悬浮球")}<Icon name="down" size={13} />
        </button>
      </div>
      <div bind:this={surfaceMenu} id="surface-menu" popover="auto" role="group" aria-label={msg("悬浮球外观")}>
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

  <main bind:this={viewport} tabindex="-1" aria-label={msg(pages[navIndex].title)}>
    {#if snapshot}
      {#key selected}
        {#if page === "dashboard"}
          <UsageDashboard {snapshot} {currency} {splitProviders} {openSession} custom={selected !== null} {openWindow}
            onReady={launching ? () => { launching = false; } : undefined} />
        {/if}
        {#if visitedMonitor}
          <MonitorViews bind:this={monitor} {background} {snapshot} {currency} {splitProviders} {page} navigate={(next) => navigate(next, true)} custom={selected !== null} />
        {/if}
      {/key}
    {:else if sampleError}
      <div class="loading" role="alert">
        <strong>{msg("暂时无法读取本地会话")}</strong>
        <p>{localNotice(sampleError())}</p>
        <button onclick={() => refresh()}>{msg("重新读取")}</button>
      </div>
    {/if}
  </main>

  <AgentManager bind:this={manager} agents={candidates} {selected} onApply={applySelection} />

  <footer>
    {#if snapshot}
      <span class="sample" class:failed={!!sampleError} title={msg("仅从本机原生会话读取，显示最近一次采样时间")}>
        <i></i>{sampleError ? msg("采样中断") : msg("本地采样")}<time>{fmtTime(snapshot.now)}</time>
      </span>
      <button title={msg("查看 Agent 速览")} onclick={() => navigate("agents")}>
        <Icon name="agents" size={15} />{msg("{0} 个活跃会话", snapshot.active_sessions.length)}
      </button>
      <button title={msg("查看请求明细")} onclick={() => navigate("requests")}>
        <Icon name="logs" size={14} />{msg("{0} 条记录", fmtInt(snapshot.history_count))}
      </button>
      {#if !snapshot.backfill.done}
        {@const { total, remaining } = snapshot.backfill}
        <span class="importing" title={msg("已读取 ") + fmtInt(total - remaining) + " / " + fmtInt(total)}>
          {msg("正在读取历史")}
          <progress max={total || 1} value={total ? total - remaining : undefined}></progress>
          {#if total}{Math.floor((total - remaining) * 100 / total)}%{/if}
        </span>
      {/if}
    {/if}
    <button class="update" aria-haspopup="dialog" title={msg("检查 Tide 更新")} aria-label={msg("检查更新")} onclick={() => updates.open()}>
      <Icon name="tray" size={14} /><span>{msg("检查更新")}</span>
    </button>
    {#if warnings.length}
      <button class="warnings" popovertarget="sample-warnings">
        {msg("{0} 条提示", warnings.length)}<Icon name="down" size={13} />
      </button>
      <div bind:this={warningPanel} id="sample-warnings" popover="auto">
        <div class="warning-title">
          {msg("采样与窗口提示")}
          <button popovertarget="sample-warnings" popovertargetaction="hide" aria-label={msg("关闭提示")}>
            <Icon name="close" size={15} />
          </button>
        </div>
        <ul>{#each warnings as warning}<li>{localNotice(warning)}</li>{/each}</ul>
      </div>
    {/if}
    {#if snapshot}
      {@const total = totalTokens(snapshot.totals.all)}
      <div class="totals">
        {#if snapshot.backfill.done}
          <button class="rate" title={msg("近 60 秒平均输出吞吐量，点击查看运行总览")} onclick={() => navigate("live")}>
            <Icon name="activity" size={15} />{snapshot.totals.throughput.toFixed(1)} tok/s
          </button>
        {/if}
        <button class="history" title={fmtInt(total) + msg(" Token，点击查看历史分析")} onclick={() => navigate("history")}>
          {selected ? msg("所选累计") : msg("累计")} <b>{formatCompact(total, { decimals: 2 })}</b>{msg(" Token")}
          <Icon name="right" size={14} />
        </button>
      </div>
    {/if}
  </footer>
</div>

<style>
  .desktop {
    --gutter: clamp(12px, 1.3vw, 22px);
    --highlight: var(--tide);
    --status-h: 30px;
    --switch-w: 28px;
    --switch-h: 17px;
    display: grid;
    grid-template-columns: clamp(178px, 14vw, 204px) minmax(0, 1fr);
    grid-template-rows: 50px minmax(0, 1fr) var(--status-h);
    grid-template-areas: "rail toolbar" "rail content" "rail status";
    height: 100%;
    font: 400 13px/1.4 var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  header { display: contents; }
  footer {
    padding: 0 var(--gutter);
    background: var(--surface);
    color: var(--t2);
  }
  .brand, .tools, .currencies, .ball, footer, .sample, .importing, .totals, .warning-title, button {
    display: flex;
    align-items: center;
    white-space: nowrap;
  }
  .brand {
    gap: 8px;
    color: var(--t1);
    font: italic 700 20px/1 var(--font-ui);
    letter-spacing: -.8px;
  }
  .tools .manage {
    padding: 0 9px;
    height: 28px;
    font-weight: 500;
    font-size: 12px;
    border: 1px solid transparent;
  }
  .filtered {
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
  .tools > button:active, footer button:active { transform: translateY(1px); }
  .theme :global(svg) { transition: transform var(--t-normal) var(--ease-out); }
  .theme:hover :global(svg) { transform: rotate(-14deg); }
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
  .language { height: 28px; min-width: 45px; padding: 0 5px; gap: 4px; font-weight: 550; font-size: 11px; }
  .language:hover { color: var(--tide); }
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
  main { grid-area: content; }
  footer { grid-area: status; }
  .tools {
    grid-area: toolbar;
    font-size: 12px;
    gap: 8px;
    min-width: 0;
    color: var(--t2);
    background: var(--surface);
    padding: 0 var(--gutter);
    border-bottom: 1px solid var(--border);
  }
  h1 {
    min-width: 0;
    white-space: nowrap;
    margin: 0 auto 0 0;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 15px;
    color: var(--t1);
    font-weight: 620;
  }
  h1 span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; font-weight: 500; color: var(--t2); }
  h1 :global(svg), h1 .slash { color: var(--t3); }
  .return-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 6px 4px 3px;
    margin-left: -5px;
    border-radius: var(--tide-control);
    font: 500 13px/20px var(--tide-font);
    color: var(--tide-secondary);
    transition: color var(--t-fast), background var(--t-fast);
  }
  .return-link:hover { background: var(--surface-2); color: var(--tide); }
  .rail {
    grid-area: rail;
    display: flex;
    flex-direction: column;
    background: var(--tide-rail);
    padding: 0 10px;
    min-height: 0;
    min-width: 0;
    border-right: 1px solid var(--border);
  }
  .brand { padding-inline: 8px 0; min-height: 50px; }
  .command-trigger {
    justify-content: flex-start;
    margin: 4px 0 5px;
    height: 30px;
    min-height: 30px;
    font-size: 12px;
    color: var(--t2);
    background: var(--surface);
    border: 1px solid var(--border);
    padding-inline: 10px 7px;
    box-shadow: 0 1px 2px #0c203007;
  }
  .command-trigger kbd {
    margin-left: auto;
    font: 500 10.5px/17px var(--font-ui);
    color: var(--t3);
    padding: 0 5px;
    border-radius: 4px;
    background: var(--tide-well);
  }
  .command-trigger:hover { color: var(--t1); border-color: color-mix(in srgb, var(--t2) 32%, transparent); }
  .configure { width: 23px; height: 23px; flex: none; border-radius: 5px; }
  .configure:not(.filtered) { color: var(--t2); }
  .configure:hover { color: var(--tide); background: var(--tide-soft); }
  nav {
    display: grid;
    align-items: center;
    position: relative;
    isolation: isolate;
    --row: 33px;
    --space: 2px;
    grid-template-columns: 1fr;
    gap: var(--space);
    padding: 8px 0 14px;
    border-bottom: 1px solid var(--border);
  }
  nav::after {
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
  nav button {
    font-weight: 500;
    min-width: 0;
    color: var(--t2);
    width: 100%;
    height: var(--row);
    padding-inline: 10px;
    gap: 10px;
    justify-content: flex-start;
  }
  nav button:not(.active):hover { color: var(--t1); }
  nav button.active { color: var(--tide); font-weight: 600; background: transparent; }
  .nav-count {
    margin-left: auto;
    min-width: 18px;
    padding: 0 4px;
    font-size: 10.5px;
    font-weight: 500;
    line-height: 18px;
    color: var(--t3);
    background: color-mix(in srgb, var(--t1) 5%, transparent);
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
    margin: 12px 2px 5px 10px;
    gap: 5px;
  }
  h2 span { color: var(--t3); font-size: 10.5px; margin-left: auto; font-weight: 400; }
  @media (max-width: 1000px) {
    nav button { padding-inline: 8px; gap: 8px; }
  }
  @media (max-width: 1100px) {
    .tools { gap: 6px; }
    .ball { gap: 6px; padding-left: 8px; }
    footer { gap: 3px; }
    footer button { padding: 0 5px; }
    .sample::after { margin-left: 2px; }
    .importing progress { display: none; }
    footer:has(.importing, .warnings) .rate { display: none; }
  }
  @media (max-width: 980px) {
    .tools .manage { width: 28px; padding: 0; }
    .manage span, .rate, footer:has(.warnings, .importing) time { display: none; }
    footer:has(.importing) .update span { display: none; }
    .totals { gap: 0; margin-right: -5px; }
    .importing { margin: 0; }
  }
  @media (max-height: 700px) {
    nav { --row: 30px; --space: 1px; padding-bottom: 9px; }
    .brand { min-height: 46px; }
    .command-trigger { margin-block: 1px 4px; }
    h2 { margin-block: 8px 4px; }
    .desktop { grid-template-rows: 46px minmax(0, 1fr) var(--status-h); --status-h: 28px; }
  }
</style>
