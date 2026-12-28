<script lang="ts">
  import { msg } from "../../i18n/desktop.js";
  import { intlLocale, isEnglish } from "../../i18n/language.js";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { currentMonitor } from "@tauri-apps/api/window";
  import { onMount, tick } from "svelte";
  import { usesFloatingStatusWidget } from "../../utils/platform.js";
  import Icon from "../../monitor/Icon.svelte";
  import tideIcon from "../../assets/app-icon.png";
  import Mark from "../../monitor/Mark.svelte";
  import { agentName, fmtTime, fmtCost, type RequestRow, type Currency } from "../../monitor/types.js";
  import EffortBadge from "../../monitor/EffortBadge.svelte";
  import { formatCompact, modelName, modelWithoutEffort, effortLabel, effortHint, providerName, priceBand, priceRule, priceIssue } from "../../monitor/requestLog.js";
  import type { FloatBallExpandDirection } from "../../types/index.js";
  import {
    detectScreenToPhysicalScale,
    getPhysicalWindowPositionFromPointer,
    shouldHandleFloatBallPointerButton,
  } from "./floatBallInteraction.js";
  import { DragMachine, type DragState } from "./floatBallDragMachine.js";
  import { MoveQueue } from "./floatBallMoveQueue.js";
  import {
    BALL_SIZE_CSS_PX,
    percent,
    resolveExpandDirection,
    type FloatBallPositionPayload,
  } from "./floatBallUtils.js";

  const appWindow = getCurrentWebviewWindow();
  const FIXED_WINDOW = usesFloatingStatusWidget();
  const BLUR_GUARD_MS = 180;

  type BallSummary = {
    today_tokens: number;
    recent_tokens: number;
    active_agents: string[];
    agent: string | null;
    session: string | null;
    model: string | null;
    display_model: string | null;
    response_model: string | null;
    effort: string | null;
    context: RequestRow["context"];
    provider: string | null;
    last_cost: number | null;
    rate: RequestRow["rate"];
    price_issue: RequestRow["price_issue"];
    turn_summary: boolean;
    last_input: number | null;
    last_activity: number | null;
    sampled_at: number;
    cache_hit_rate: number | null;
    throughput: number;
    last_speed: number | null;
    generating_since: number | null;
    streaming: boolean;
    sessions: number;
    context_rate: number | null;
  };

  let summary = $state.raw<BallSummary | null>(null);
  let currency = $state<Currency>(localStorage.getItem("desktop-currency") === "CNY" ? "CNY" : "USD");
  let sampleFailed = $state(false);
  let refreshing = false;
  const trailSeconds = 20;
  let trail = $state.raw<{ second: number; speed: number }[]>([]);
  const sparkline = $derived.by(() => {
    const end = trail.at(-1)?.second;
    if (end == null || !trail.some((point) => point.speed > 0)) return null;
    const peak = Math.max(1, ...trail.map((point) => point.speed));
    // 两端留出末点半径，避免速度峰值被裁切。
    let lastY = 10;
    const path = trail.map((point, index) => {
      const x = 62 - 60 * (end - point.second) / (trailSeconds - 1);
      lastY = 10 - 8 * point.speed / peak;
      const previous = trail[index - 1];
      if (!previous || point.second !== previous.second + 1) return "M" + x + " " + lastY;
      const mid = x - 30 / (trailSeconds - 1);
      return "C" + mid + " " + (10 - 8 * previous.speed / peak) + " " + mid + " " + lastY + " " + x + " " + lastY;
    }).join(" ");
    return { path, lastY };
  });

  // 窗口每秒保留一个最新采样点，休眠或切换筛选后不连接旧趋势。
  function recordSpeed(next: BallSummary) {
    const now = next.sampled_at;
    const last = trail.at(-1);
    if (last && (now < last.second || now - last.second >= trailSeconds)) trail = [];
    if (last?.second === now && last.speed === next.throughput) return;
    const points = trail.filter((p) => p.second < now && p.second > now - trailSeconds);
    trail = [...points, { second: now, speed: next.throughput }];
  }

  function resetScope(event: StorageEvent) {
    if (event.key === "desktop-currency" || event.key === null) {
      currency = event.newValue === "CNY" ? "CNY" : "USD";
    }
    if (event.key === "desktop-agent-selection" || event.key === null) {
      trail = [];
      void refreshSummary();
    }
  }
  const today = $derived.by(() => {
    if (!summary) return "—";
    const tokens = summary.today_tokens;
    const amount = formatCompact(tokens, { decimals: 2 });
    if (amount.length <= 6) return amount;
    return formatCompact(tokens, { decimals: amount.length <= 7 ? 1 : 0 });
  });
  // 反重力在响应结束时一次写入用量，等待期间不能把上轮的生成速度当作实时吞吐。
  const usePrevious = $derived(summary?.agent === "antigravity" && summary.throughput === 0);
  const speedValue = $derived(usePrevious ? summary?.last_speed
    : summary?.sessions || summary?.throughput ? summary.throughput : null);
  const speedLabel = $derived(usePrevious && speedValue != null ? msg("上次速度") : msg("输出速度"));
  const speed = $derived(speedValue == null ? "—"
    : speedValue >= 1000 ? formatCompact(Math.round(speedValue)) : speedValue.toFixed(1));
  const generation = $derived.by(() => {
    if (summary?.generating_since == null) return "";
    const elapsed = Math.max(0, summary.sampled_at - summary.generating_since);
    const time = elapsed < 60 ? elapsed + "s" : Math.floor(elapsed / 60) + msg("分") + elapsed % 60 + msg("秒");
    return (summary.streaming ? msg("生成中 ") : msg("等待中 ")) + time;
  });
  const activeAgents = $derived(summary?.active_agents ?? []);
  const source = $derived(summary?.agent ? agentName(summary.agent) : "");
  // 反重力可能同时给出展示名、响应型号和请求名。仅在展开面板显示最具体的可读名称。
  const effort = $derived(summary?.effort ? effortLabel(summary.effort) : "");
  const model = $derived(modelWithoutEffort(
    summary?.display_model || modelName(summary?.response_model || summary?.model || null), summary?.effort,
  ));
  // 仅在来源或型号变化时测量。空间不足时由图标指示来源，完整名称仍可悬停查看。
  function fitIdentity(node: HTMLSpanElement, _label: string) {
    function fit() {
      const name = node.querySelector(".model");
      node.removeAttribute("data-model-only");
      node.removeAttribute("data-tight");
      node.removeAttribute("data-symbol");
      if (!name) return;
      if (name.scrollWidth > name.clientWidth) node.setAttribute("data-model-only", "");
      if (name.scrollWidth > name.clientWidth) node.setAttribute("data-tight", "");
      if (name.scrollWidth > name.clientWidth) node.setAttribute("data-symbol", "");
    }
    fit();
    return { update: fit };
  }

  const showInput = $derived(summary?.context_rate == null && summary?.last_input != null);
  const thirdLabel = $derived(showInput ? msg("最近输入") : msg("上下文"));
  const thirdValue = $derived(showInput && summary?.last_input != null
    ? formatCompact(summary.last_input)
    : percent(summary?.context_rate));
  const delta = $derived.by(() => {
    if (!summary?.recent_tokens) return "";
    const value = formatCompact(summary.recent_tokens);
    return value.length <= 4 ? value : formatCompact(summary.recent_tokens, { decimals: 0 });
  });
  const description = $derived(summary
    ? (activeAgents.length ? msg("活跃 Agent · ") + activeAgents.map(agentName).join(isEnglish() ? ", " : "、") + "\n" : "")
      + msg("今日合计 ") + summary.today_tokens.toLocaleString(intlLocale()) + msg(" Token · 近 5 秒新增 ") + summary.recent_tokens.toLocaleString(intlLocale())
    : sampleFailed ? msg("采样失败，正在重试") : msg("正在读取本地用量"));
  const sessionAction = $derived(summary?.session ? msg("查看本次会话的请求") : msg("查看 Agent 速览"));
  const sessionHint = $derived(summary
    ? [
        source && summary.last_activity ? source + msg(" · 最近活动 ") + fmtTime(summary.last_activity) : msg("暂无活跃会话"),
        [...new Set([
          model !== "—" && model, providerName(summary.provider),
          effort && effortHint(summary.effort),
        ].filter(Boolean))].join(" · "),
        summary.response_model && msg("实际模型 · ") + summary.response_model,
        generation,
        summary.context && (summary.agent === "antigravity" ? msg("上次请求的上下文估计 ") : msg("上下文 "))
          + summary.context.used.toLocaleString(intlLocale()) + " / " + summary.context.limit.toLocaleString(intlLocale()) + msg(" Token"),
        summary.last_input != null && [
          summary.turn_summary ? msg("最近轮次") : msg("最近请求"), priceBand(summary.rate),
          summary.last_cost != null && msg("约 ") + fmtCost(summary.last_cost, currency),
        ].filter(Boolean).join(" · "),
        summary.price_issue && priceIssue(summary.price_issue),
        summary.rate?.threshold && priceRule(summary.rate, summary.last_input ?? 0, summary.turn_summary),
        summary.cache_hit_rate != null && msg("最近请求缓存命中 ") + percent(summary.cache_hit_rate),
        showInput && msg("未报告上下文上限，最近输入含缓存。"),
        sessionAction,
      ].filter(Boolean).join("\n")
    : description);
  const speedHint = $derived([
    usePrevious
      ? speedValue != null ? msg("当前会话上次已完成请求的输出速度") : msg("等待 Antigravity 写入耗时与输出量")
      : msg("所选 Agent 近 5 秒平均输出 · 折线为近 20 秒趋势"),
    summary && msg("{0} 个活跃会话", summary.sessions) + " · " + msg("采样时间") + " " + fmtTime(summary.sampled_at),
    msg("查看运行总览"),
  ].filter(Boolean).join("\n"));

  let capsule: HTMLDivElement;
  let closing = $state(false);
  let expanded = $state(false);
  let resizing = false;
  let expandDirection = $state<FloatBallExpandDirection>("left");

  let dragging = $state(false);
  const dragMachine = new DragMachine();

  let ignoreBlurUntil = 0;

  function moveFloatBallTo(
    x: number,
    y: number,
    interactionId: string | null | undefined,
  ): Promise<void> {
    const sequence = moveQueue.nextSequence();
    return invoke<void>("move_float_ball_to", { x, y, sequence, interactionId }).catch((error) => {
      console.warn("移动悬浮球失败", error);
      throw error;
    });
  }

  const moveQueue = new MoveQueue({
    requestAnimationFrame: (cb) => requestAnimationFrame(cb),
    cancelAnimationFrame: (id) => cancelAnimationFrame(id),
    sendMove: moveFloatBallTo,
  });

  let activePointer: {
    pointerId: number;
    button: number;
    interactionId: string;
  } | null = null;
  let dragGeneration = 0;
  let dragState: DragState | null = null;

  function nextInteractionId(kind: string): string {
    return dragMachine.nextInteractionId(kind);
  }

  async function getFloatBallPosition(
    interactionId: string | null | undefined,
    reason: string,
  ): Promise<FloatBallPositionPayload> {
    return invoke<FloatBallPositionPayload>("get_float_ball_position", {
      interactionId,
    }).catch((error) => {
      console.warn("获取悬浮球位置失败", reason, error);
      throw error;
    });
  }

  // 固定画布收起时，按钮必须和原生圆形点击区域在同一侧。
  function syncBallPosition(position: FloatBallPositionPayload) {
    if (FIXED_WINDOW && !position.expanded && position.ballOffsetX != null) {
      expandDirection = position.ballOffsetX ? "left" : "right";
    }
  }

  async function refreshSummary(waitMs?: number) {
    if (refreshing) return;
    refreshing = true;
    try {
      const next = await invoke<BallSummary | null>("ball_summary", { incremental: summary != null, waitMs });
      if (!next) return;
      recordSpeed(next);
      summary = next;
      sampleFailed = false;
    } catch (error) {
      if (!sampleFailed) console.error("读取悬浮球用量失败", error);
      sampleFailed = true;
      summary = null;
      trail = [];
    } finally {
      refreshing = false;
    }
  }

  // 在按下时锁定目标，避免并发会话恰好在抬起前切换。
  const sessionTarget = $derived(summary?.session && summary.agent
    ? { view: "session", agent: summary.agent, session: summary.session }
    : { view: "agents" });
  let pressedTarget: typeof sessionTarget | undefined;

  async function openDashboard(target: typeof sessionTarget | { view: "live" }) {
    pressedTarget = undefined;
    try {
      await invoke("show_main_window", { target });
      await setExpanded(false, "dashboard");
    } catch (error) {
      console.error("打开 Tide 失败", error);
    }
  }

  async function setExpanded(
    next: boolean,
    source = "unknown",
    interactionId = nextInteractionId(next ? "expand" : "collapse"),
  ) {
    // 避免双击或恢复主窗口触发的失焦事件与原生窗口调整并发执行。
    if (resizing || next === expanded) return;
    resizing = true;
    try {
      if (next) {
        void refreshSummary();
        // 固定画布的朝向由吸附位置决定，提前切换会把球移出原生点击区。
        if (!FIXED_WINDOW) {
          const [pos, monitor] = await Promise.all([
            getFloatBallPosition(interactionId, "expand-preflight"),
            currentMonitor(),
          ]);
          expandDirection = resolveExpandDirection(pos, monitor, expandDirection);
        }
      } else {
        // 让完整圆形先绘制一帧，再收紧原生区域，避免合成器抢先裁掉最后几帧。
        closing = true;
        await tick();
        const folding = capsule.getAnimations().filter((item) =>
          item instanceof CSSTransition && item.transitionProperty === "transform");
        if (folding.length) {
          await Promise.allSettled(folding.map((animation) => animation.finished));
          await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
        }
      }

      await tick();
      const nextLayout = await invoke<{ expandDirection: FloatBallExpandDirection }>(
        "set_float_ball_expanded",
        { expanded: next, interactionId, source },
      );
      expandDirection = nextLayout.expandDirection;
      expanded = next;
      if (next) ignoreBlurUntil = Date.now() + BLUR_GUARD_MS;
    } catch (e) {
      console.error(next ? "展开悬浮球失败" : "收起悬浮球失败", source, e);
      expanded = !next;
    } finally {
      closing = false;
      resizing = false;
    }
  }

  function releasePointerCapture(target: HTMLElement, pointerId: number) {
    if (target.hasPointerCapture(pointerId)) {
      target.releasePointerCapture(pointerId);
    }
  }

  async function snapFloatBall(interactionId: string) {
    await invoke("snap_float_ball", { interactionId });
    if (FIXED_WINDOW) syncBallPosition(await getFloatBallPosition(interactionId, "snap-post"));
  }

  function resetPointerInteraction(target: HTMLElement, pointerId: number) {
    releasePointerCapture(target, pointerId);
    moveQueue.cancel();
    if (dragState?.initiated) {
      void invoke("set_float_ball_dragging", {
        dragging: false,
        interactionId: dragState.interactionId,
      }).catch((e) => console.warn("结束悬浮球拖动失败", e));
    }
    dragGeneration += 1;
    activePointer = null;
    dragState = null;
    dragging = false;
  }

  function onPointerDown(event: PointerEvent) {
    if (activePointer || resizing || !shouldHandleFloatBallPointerButton(event.button)) return;
    event.preventDefault();
    const interactionId = nextInteractionId(event.button === 2 ? "secondary" : "pointer");

    const target = event.currentTarget as HTMLElement;
    target.setPointerCapture(event.pointerId);

    const screenX = event.screenX;
    const screenY = event.screenY;
    const clientX = event.clientX;
    const clientY = event.clientY;

    const gen = ++dragGeneration;
    activePointer = {
      pointerId: event.pointerId,
      button: event.button,
      interactionId,
    };
    dragState = null;
    dragging = false;

    Promise.all([
      getFloatBallPosition(interactionId, "pointerdown"),
      appWindow.scaleFactor(),
    ])
      .then(([pos, scale]) => {
        if (gen !== dragGeneration || activePointer?.pointerId !== event.pointerId) return;
        const screenToPhysicalScale = detectScreenToPhysicalScale({
          scale,
          windowX: pos.x,
          windowY: pos.y,
          clientX,
          clientY,
          screenX,
          screenY,
        });
        dragState = dragMachine.createDragState(
          event.pointerId, event.button, interactionId,
          screenX, screenY, pos.x, pos.y, screenToPhysicalScale,
        );
        syncBallPosition(pos);
      })
      .catch((error) => {
        if (gen !== dragGeneration || activePointer?.pointerId !== event.pointerId) return;
        console.warn("悬浮球拖动初始化失败", error);
        resetPointerInteraction(target, event.pointerId);
      });
  }

  function onPointerMove(event: PointerEvent) {
    if (!dragState || event.pointerId !== dragState.pointerId) return;
    if (dragState.button !== 0) return; // Only allow drag with left click

    const result = dragMachine.computeMove(dragState, event.screenX, event.screenY);
    if (!result) return;

    if (result.shouldInitiate) {
      dragState.initiated = true;
      dragging = true;
      void invoke("set_float_ball_dragging", {
        dragging: true,
        interactionId: dragState.interactionId,
      }).catch((e) => console.warn("开始悬浮球拖动失败", e));
    }

    moveQueue.queue(result.physicalX, result.physicalY, dragState.interactionId);
  }

  function onPointerUp(event: PointerEvent) {
    if (!activePointer || event.pointerId !== activePointer.pointerId) return;

    const target = event.currentTarget as HTMLElement;
    const pointerState = dragState?.pointerId === event.pointerId ? dragState : null;
    const wasDragging = pointerState?.initiated ?? false;
    const finalPosition =
      pointerState && pointerState.button === 0 && pointerState.initiated
        ? getPhysicalWindowPositionFromPointer({
            startScreenX: pointerState.startScreenX,
            startScreenY: pointerState.startScreenY,
            startWindowX: pointerState.startWindowX,
            startWindowY: pointerState.startWindowY,
            screenX: event.screenX,
            screenY: event.screenY,
            screenToPhysicalScale: pointerState.screenToPhysicalScale,
          })
        : null;
    const button = activePointer.button;
    const interactionId = pointerState?.interactionId ?? activePointer.interactionId;
    resetPointerInteraction(target, event.pointerId);
    if (!wasDragging) {
      void setExpanded(!expanded, button === 2 ? "right-click" : "click", interactionId);
    } else if (finalPosition) {
      // 结束拖动会取消未派发的动画帧，展开时同样需要提交松手位置。
      const generation = dragGeneration;
      void moveFloatBallTo(finalPosition.x, finalPosition.y, interactionId)
        .then(() => {
          if (generation === dragGeneration) return snapFloatBall(interactionId);
        })
        .catch((error) => console.warn("悬浮球吸附失败", error));
    }
  }

  function onPointerCancel(event: PointerEvent) {
    if (!activePointer || event.pointerId !== activePointer.pointerId) return;
    const target = event.currentTarget as HTMLElement;
    resetPointerInteraction(target, event.pointerId);
  }

  onMount(() => {
    // 展开或有活跃会话时保持低延迟。收起且空闲时减少唤醒，不让慢请求叠加。
    let timer: number | undefined;
    let stopped = false;
    async function sample() {
      const start = performance.now();
      const interval = expanded ? 140 : summary?.sessions ? 220 : undefined;
      await refreshSummary(interval);
      if (stopped) return;
      const period = expanded ? 140 : summary?.sessions ? 220 : 800;
      // 长轮询返回后按最后一次原生采样重新计时，避免补发一轮空请求。
      const elapsed = performance.now() - start;
      timer = window.setTimeout(sample, elapsed >= period ? period : Math.max(50, period - elapsed));
    }
    void sample();
    if (FIXED_WINDOW) {
      void getFloatBallPosition(nextInteractionId("mount"), "mount")
        .then(syncBallPosition)
        .catch((error) => console.warn("读取悬浮球位置失败", error));
    }

    const unsubscribe = appWindow.listen("tauri://blur", () => {
      if (expanded && !dragging && Date.now() >= ignoreBlurUntil) {
        void setExpanded(false, "blur");
      }
    }).catch((error) => {
      console.warn("注册悬浮球失焦事件失败", error);
      return null;
    });

    return () => {
      stopped = true;
      window.clearTimeout(timer);
      moveQueue.destroy();
      void unsubscribe.then((unlisten) => unlisten?.());
    };
  });
</script>

<svelte:window onstorage={resetScope} onkeydown={(event) => {
  if (event.key === "Escape" && expanded) void setExpanded(false, "escape");
}} />

<div class="shell" role="region" aria-label={msg("Tide 悬浮球")} class:dragging class:failed={sampleFailed} data-direction={expandDirection} style:--size={`${BALL_SIZE_CSS_PX}px`}>
  <button
    class="ball-handle"
    class:inPanel={expanded && !closing}
    type="button"
    title={description + "\n" + (expanded ? msg("单击收起，拖动可移位") : msg("单击展开，拖动可移位"))}
    aria-label={description + " · " + (expanded ? msg("收起悬浮球") : msg("展开悬浮球"))}
    aria-expanded={expanded}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
    onlostpointercapture={onPointerCancel}
    onclick={(event) => {
      if (event.detail === 0) void setExpanded(!expanded, "keyboard");
    }}
  >
    <span class="face-logo" aria-hidden="true" class:showSource={activeAgents.length > 0 && (!expanded || closing)}>
      <img class="tide-mark" src={tideIcon} alt="" draggable="false" />
      <span class="agent-marks">
        {#if activeAgents.length > 3}
          <Mark id={summary?.agent || activeAgents[0]} size={15} /><span>+{activeAgents.length - 1}</span>
        {:else}
          {#each activeAgents as id (id)}
            <Mark {id} size={activeAgents.length === 1 ? 16 : activeAgents.length === 2 ? 14 : 12} />
          {/each}
        {/if}
      </span>
    </span>
    <strong class:compact={today.length >= 5} class:long={today.length >= 6}>{today}</strong>
    <span class="ball-unit" class:delta={!!delta}>
      {sampleFailed ? msg("重试中") : delta ? "+" + delta : msg("今日用量")}
    </span>
  </button>
  <div class="glass-clip">
    <div bind:this={capsule} class="capsule" class:expanded class:closing>
      <div class="reveal">
        <div class="panel" inert={!expanded || closing}>
          <!-- 只保留滑动容器。收起时继续采样，跳过不可见的模型、计费和曲线绘制。 -->
          {#if expanded}
            <button type="button" class="session"
              onpointerdown={() => pressedTarget = sessionTarget}
              onpointercancel={() => pressedTarget = undefined}
              onclick={(event) => openDashboard(event.detail && pressedTarget ? pressedTarget : sessionTarget)}
              aria-label={[source, model, effort, summary?.rate && priceBand(summary.rate), generation, msg("缓存命中 ") + percent(summary?.cache_hit_rate),
                thirdLabel + " " + thirdValue, sessionAction].filter(Boolean).join(" · ")}
              title={sessionHint}>
              <span class="identity" use:fitIdentity={source + " · " + model + " · " + effort}>
                {#if summary?.agent}
                  <Mark id={summary.agent} />
                  <span class="agent">{source}</span>
                  {#if model !== "—"}<span class="model">{model}</span>{/if}
                  {#if effort}<EffortBadge value={summary.effort} compact />{/if}
                {:else}
                  <Icon name="agents" size={15} />
                  {sampleFailed ? msg("读取失败，正在重试") : summary ? msg("暂无活跃会话") : msg("正在读取用量")}
                {/if}
              </span>
              <span class="metric">
                <span>{msg("缓存")}</span><b>{percent(summary?.cache_hit_rate)}</b>
                {#if summary?.cache_hit_rate != null}
                  <span class="track" aria-hidden="true"><i style:transform={"scaleX(" + Math.min(1, summary.cache_hit_rate) + ")"}></i></span>
                {/if}
              </span>
              <span class="metric">
                <span>{thirdLabel}</span><b>{thirdValue}</b>
                {#if summary?.context_rate != null}
                  <span class="track" aria-hidden="true"><i style:transform={"scaleX(" + Math.min(1, summary.context_rate) + ")"}></i></span>
                {/if}
              </span>
            </button>
            <button type="button" class="speed" onclick={() => openDashboard({ view: "live" })}
              title={speedHint}
              aria-label={speedLabel + " " + (speedValue != null ? speed + msg(" Token 每秒") : msg("暂无数据")) + msg("，查看运行总览")}>
              <span class="label"><Icon name="activity" size={12} />{speedLabel}</span>
              <strong>{speed}{#if speedValue != null}<small>tok/s</small>{/if}</strong>
              {#if generation}
                <small>{generation}</small>
              {:else}
                <svg class="spark" viewBox="0 0 64 12" preserveAspectRatio="none" aria-hidden="true">
                  <path d="M1 10 H63" stroke="var(--subtle)" stroke-width="1.5" stroke-linecap="round" />
                  {#if sparkline}
                    <path class="trace" d={sparkline.path} stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
                    <circle cx="62" cy={sparkline.lastY} r="1.8" fill="currentColor" />
                  {/if}
                </svg>
              {/if}
            </button>
          {/if}
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  :global(*), :global(*::before), :global(*::after) {
    box-sizing: border-box;
  }

  :global(html),
  :global(body) {
    margin: 0;
    width: 100%;
    height: 100%;
    max-width: 100%;
    max-height: 100%;
    overflow: hidden;
    overflow: clip;
    scrollbar-width: none;
    background: transparent;
    font-family: var(--tide-font);
  }

  /* Suppress WebKitGTK scrollbars that appear when the GTK viewport is
     slightly smaller than content due to size negotiation timing. */
  :global(::-webkit-scrollbar) {
    display: none !important;
    width: 0 !important;
    height: 0 !important;
    background: transparent !important;
  }

  :global(#float-ball) {
    width: 100%;
    height: 100%;
    max-width: 100%;
    max-height: 100%;
    overflow: hidden;
    overflow: clip;
    scrollbar-width: none;
    background: transparent;
  }

  :global(html[data-theme="dark"]) { color-scheme: dark; }
  :global(html[data-theme="light"]) { color-scheme: light; }

  .shell {
    --text: light-dark(#242425, #f6f6f4);
    --muted: light-dark(#626264, #c0c0c1);
    --edge: light-dark(#2b2a281f, #faf9f62b);
    --subtle: light-dark(#3938341c, #f8f8f721);
    --hover: light-dark(#fff, #343435);
    --signal: light-dark(#525255, #d1d1d1);
    --error: light-dark(#ad322c, #ffb0a7);
    --background: light-dark(#fafaf9, #222223);
    --ease: cubic-bezier(.2, .76, .22, 1);
    /* 让网页自己绘制抗锯齿边缘，避开系统命中区域的硬裁切。 */
    --rim: 2px;
    --face: calc(var(--size) - 2 * var(--rim));
    --travel: calc(var(--face) - 100%);
    --counter: 100%;
    --fade-to: left;
    --fold: 212ms cubic-bezier(.34, .04, .32, 1);
    position: relative;
    overflow: hidden;
    border-radius: 999px;
    --rows: 14px 20px 11px;
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: flex-start;
    font-variant-numeric: tabular-nums;
    -webkit-tap-highlight-color: transparent;
    user-select: none;
  }
  :global(html[data-glass]) .shell {
    --background: light-dark(rgb(247 247 245 / 83%), rgb(31 31 32 / 83%));
    --edge: light-dark(#ffffffba, #ffffff35);
    --hover: light-dark(#ffffff80, #ffffff0f);
  }
  :global(html[data-glass="mist"]) .shell {
    --background: light-dark(rgb(246 246 245 / 95%), rgb(31 31 32 / 95%));
  }
  :global(html[data-glass]) .capsule {
    background-image: linear-gradient(175deg, light-dark(#ffffffa6, #ffffff0e), transparent 76%);
  }
  :global(html[data-glass]) .shell:not(.dragging) .capsule {
    box-shadow: inset 0 0 0 .75px var(--edge), inset 0 1px 1px light-dark(#fffd, #ffffff0b),
      inset 0 -3px 10px light-dark(#322f2606, #0002);
  }
  .shell[data-direction="left"] {
    --travel: calc(100% - var(--face));
    --counter: -100%;
    --fade-to: right;
    justify-content: flex-end;
  }

  .glass-clip {
    position: absolute;
    inset: var(--rim);
    overflow: hidden;
    border-radius: inherit;
  }

  /* 玻璃层滑向圆球，内层反向等距平移，数字和圆心在屏幕上保持静止。 */
  .capsule {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    padding-left: var(--face);
    transform: translateX(var(--travel));
    background: var(--background);
    box-shadow: inset 0 0 0 1px var(--edge), inset 0 -3px 12px #25242008;
    overflow: hidden;
  }

  .shell[data-direction="left"] .capsule { padding: 0 var(--face) 0 0; }
  .reveal {
    height: 100%;
    overflow: hidden;
    mask-image: linear-gradient(to var(--fade-to), transparent, #000 16px);
  }
  /* 动画结束后释放面板的蒙版和合成层，保留收起时圆面的命中区域。 */
  .capsule:not(.expanded) .reveal { visibility: hidden; mask-image: none; }
  .panel { transform: translateX(var(--counter)); }
  .capsule.expanded, .capsule.expanded .panel { transition: transform var(--fold); }
  .capsule.expanded:not(.closing), .capsule.expanded:not(.closing) .panel {
    transition: transform 215ms var(--ease);
    transform: none;
  }

  .dragging .capsule {
    box-shadow: inset 0 0 0 1.5px var(--signal), inset 0 0 14px var(--subtle);
  }

  button {
    border: 0;
    padding: 0;
    background: transparent;
    font: inherit;
    font-variant-numeric: tabular-nums;
    color: var(--text);
    cursor: pointer;
  }

  button:focus-visible {
    outline: 2px solid var(--signal);
    outline-offset: -2px;
  }

  .ball-handle {
    display: grid;
    grid-template-rows: 16px 20px 12px;
    grid-template-columns: 100%;
    width: var(--size);
    align-content: center;
    place-items: center;
    height: 100%;
    border-radius: 50%;
    cursor: grab;
    gap: 1px;
    touch-action: none;
    position: absolute;
    z-index: 1;
    isolation: isolate;
  }

  /* 圆面只显示用量，缓存比例只出现在所属会话下方。 */
  .ball-handle.inPanel::before {
    transform: scale(.96);
    transition-timing-function: var(--ease);
  }

  /* 标志独立居中，增量位数变化时不挤动标志和今日总量。 */
  .face-logo {
    display: grid;
    place-items: center;
    grid-template: 16px / 42px;
    pointer-events: none;
  }
  .face-logo > * {
    grid-area: 1 / 1;
    transition: opacity 115ms var(--ease);
  }
  .agent-marks {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 10px;
    font-weight: 600;
    color: var(--muted);
  }
  .face-logo:not(.showSource) .agent-marks, .showSource .tide-mark { opacity: 0; }
  .tide-mark {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: #fff;
    pointer-events: none;
  }

  .ball-handle:hover::before {
    background: color-mix(in srgb, var(--signal) 7%, var(--hover));
  }

  .ball-handle:active {
    cursor: grabbing;
  }

  .dragging .ball-handle {
    cursor: grabbing;
  }
  .dragging .ball-handle::before {
    background: color-mix(in srgb, var(--signal) 12%, var(--hover));
  }

  .ball-handle::before {
    content: "";
    position: absolute;
    inset: calc(var(--rim) + 1px);
    border-radius: inherit;
    background: var(--hover);
    box-shadow: inset 0 0 0 .75px var(--subtle), 0 1px 3px #1c1b180d;
    transition: transform var(--fold), background-color 120ms ease;
    z-index: -1;
  }

  .ball-unit {
    font-size: 9px;
    line-height: 12px;
    color: var(--muted);
    font-weight: 500;
    white-space: nowrap;
    transition: color 120ms ease;
  }
  .ball-unit.delta { color: var(--signal); font-size: 10px; font-weight: 600; }
  .failed .ball-unit { color: var(--error); }

  strong {
    font-size: 15px;
    line-height: 19px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    letter-spacing: -.025em;
    white-space: nowrap;
  }

  .ball-handle strong { line-height: 20px; font-size: 15px; font-weight: 650; }
  .ball-handle strong.compact { font-size: 13.5px; }
  .ball-handle strong.long { font-size: 12.5px; }

  .panel {
    width: 100%;
    height: 100%;
    border-radius: 999px;
    display: grid;
    align-items: center;
    grid-template-columns: minmax(0, 1fr) 84px;
    padding: 0 5px 0 17px;
  }

  .shell[data-direction="right"] .panel {
    padding: 0 17px 0 5px;
    grid-template-columns: 84px minmax(0, 1fr);
  }
  .shell[data-direction="right"] .speed { order: -1; }
  .session {
    min-width: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    padding-right: 9px;
    gap: 5px 13px;
    border-right: 1px solid var(--subtle);
  }
  .shell[data-direction="right"] .session {
    padding: 0 0 0 9px;
    border: 0;
    border-left: 1px solid var(--subtle);
  }
  .identity, .label, .metric {
    display: flex;
    align-items: center;
    color: var(--muted);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 15px;
    white-space: nowrap;
  }
  .identity {
    grid-column: 1 / -1;
    gap: 4px;
    text-align: left;
    font-size: 11px;
    height: 18px;
  }
  .agent, .model { overflow: hidden; text-overflow: ellipsis; }
  .agent { flex: 0 0 auto; max-width: 48%; }
  .model {
    color: var(--text);
    padding-left: 6px;
    margin-left: 1px;
    border-left: 1px solid var(--subtle);
    font-weight: 600;
    line-height: 13px;
  }
  .identity:global([data-model-only]) .agent { display: none; }
  .identity:global([data-model-only]) .model { border: 0; padding: 0; }
  .identity:global([data-tight]) { gap: 3px; }
  .identity:global([data-tight]) .model { font-size: 10.5px; letter-spacing: -.015em; }
  .identity:global([data-symbol]) :global(.effort-badge:has(svg) > span) { display: none; }
  .session:lang(en) {
    grid-template-columns: minmax(0, .91fr) minmax(0, 1.09fr);
    column-gap: 10px;
  }
  .metric {
    position: relative;
    align-items: baseline;
    justify-content: space-between;
    gap: 2px;
    padding-bottom: 6px;
  }
  .metric b { color: var(--text); font-weight: 600; font-size: 12px; }
  .speed {
    display: grid;
    justify-items: center;
    align-items: center;
    grid-template-rows: var(--rows);
    gap: 2px;
    white-space: nowrap;
  }
  .label { gap: 4px; }
  .label :global(svg) { color: var(--muted); }
  .speed strong {
    display: flex;
    align-items: baseline;
    gap: 3px;
    font-size: 16px;
  }
  small { font-size: 9.5px; font-weight: 500; color: var(--muted); line-height: 1; }
  .spark { width: 74%; color: var(--signal); height: 11px; fill: none; }
  .track {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    color: var(--signal);
    border-radius: 3px;
    background: var(--subtle);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: color-mix(in srgb, currentColor 83%, transparent);
    border-radius: inherit;
    transform-origin: left;
    transition: transform 190ms var(--ease);
  }
  .session, .speed { outline-offset: 2px; }
  .session .model, .speed strong { transition: color 130ms var(--ease); }
  .session:is(:hover, :focus-visible) .model,
  .speed:is(:hover, :focus-visible) strong { color: var(--signal); }

  .spark .trace { transition: d 185ms var(--ease); }
  .spark circle { transition: cy 185ms var(--ease); }

  @media (prefers-reduced-motion: reduce) {
    .shell *, .shell *::before, .shell *::after { transition: none !important; }
  }
</style>
