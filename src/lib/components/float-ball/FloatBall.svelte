<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { currentMonitor } from "@tauri-apps/api/window";
  import { onMount, tick } from "svelte";
  import { usesFloatingStatusWidget } from "../../utils/platform.js";
  import Icon from "../../monitor/Icon.svelte";
  import tideIcon from "../../assets/app-icon.png";
  import Mark from "../../monitor/Mark.svelte";
  import { agentName, fmtTime, fmtCost, type RequestRow, type Currency } from "../../monitor/types.js";
  import { formatChineseNumber, modelName, providerName, priceBand, priceRule, priceIssue } from "../../monitor/requestLog.js";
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
  const compact = new Intl.NumberFormat("en", {
    notation: "compact",
    maximumSignificantDigits: 3,
  });

  type BallSummary = {
    today_tokens: number;
    recent_tokens: number;
    agent: string | null;
    model: string | null;
    display_model: string | null;
    response_model: string | null;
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
    // 末点两侧预留半径，基线与右侧两条进度条对齐。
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
    if (tokens >= 1e15) return tokens.toExponential(1).replace("+", "");
    const amount = formatChineseNumber(tokens, { decimals: tokens >= 1e8 && tokens < 1e9 ? 2 : 1 });
    // 圆心仅容四位数字加单位，原始精确值可在悬停时查看。
    return amount.length > 5 ? formatChineseNumber(tokens, { decimals: 0 }) : amount;
  });
  // 反重力在响应结束时一次写入用量，等待期间不能把上轮的生成速度当作实时吞吐。
  const usePrevious = $derived(summary?.agent === "antigravity" && summary.throughput === 0);
  const speedValue = $derived(usePrevious ? summary?.last_speed : summary?.throughput);
  const speedLabel = $derived(usePrevious && speedValue != null ? "上次速度" : "吞吐量");
  const speed = $derived(speedValue == null ? "—"
    : speedValue >= 1000 ? compact.format(speedValue) : speedValue.toFixed(1));
  const generation = $derived.by(() => {
    if (summary?.generating_since == null) return "";
    const elapsed = Math.max(0, summary.sampled_at - summary.generating_since);
    const time = elapsed < 60 ? elapsed + "s" : Math.floor(elapsed / 60) + "分" + elapsed % 60 + "秒";
    return (summary.streaming ? "生成中 " : "等待中 ") + time;
  });
  const source = $derived(summary?.agent ? agentName(summary.agent) : "");
  const showInput = $derived(summary?.context_rate == null && summary?.last_input != null);
  const thirdLabel = $derived(showInput ? "最近输入" : "上下文");
  const thirdValue = $derived(showInput && summary?.last_input != null
    ? compact.format(summary.last_input)
    : percent(summary?.context_rate));
  const delta = $derived(summary?.recent_tokens ? "+" + compact.format(summary.recent_tokens) : "");
  const description = $derived(summary
    ? [
        source && summary.last_activity ? source + " · 最近活动 " + fmtTime(summary.last_activity) : "暂无活跃会话",
        [...new Set([
          summary.display_model || (summary.model && modelName(summary.model)),
          summary.response_model, providerName(summary.provider),
        ].filter(Boolean))].join(" · "),
        generation,
        summary.context && (summary.agent === "antigravity" ? "上次请求的上下文估计 " : "上下文 ")
          + summary.context.used.toLocaleString("zh-CN") + " / " + summary.context.limit.toLocaleString("zh-CN") + " Token",
        summary.last_input != null && [
          summary.turn_summary ? "最近轮次" : "最近请求", priceBand(summary.rate),
          summary.last_cost != null && "约 " + fmtCost(summary.last_cost, currency),
        ].filter(Boolean).join(" · "),
        summary.price_issue && priceIssue(summary.price_issue),
        summary.rate?.threshold && priceRule(summary.rate, summary.last_input ?? 0, summary.turn_summary),
        "今日 " + summary.today_tokens.toLocaleString("zh-CN") + " Token · 近 5 秒新增 " + summary.recent_tokens.toLocaleString("zh-CN"),
        summary.sessions + " 个活跃会话 · 采样 " + fmtTime(summary.sampled_at),
      ].filter(Boolean).join("\n")
    : sampleFailed ? "采样失败，正在重试" : "正在读取本地用量");
  const panelHint = $derived([
    description,
    usePrevious
      ? speedValue != null ? "上次速度取当前会话最近一次已完成请求的输出速度。" : "等待反重力写入生成耗时与输出量。"
      : "吞吐量为所选 Agent 近 5 秒平均输出，折线显示近 20 秒的变化。",
    "圆环和缓存命中率取最近活跃会话的最新请求。",
    showInput ? "会话未报告上下文上限，显示最近请求的输入量（含缓存）。" : "上下文取最近活跃会话。",
    "单击打开 Tide",
  ].join("\n"));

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

  async function refreshSummary() {
    if (refreshing) return;
    refreshing = true;
    try {
      const next = await invoke<BallSummary>("ball_summary");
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

  async function openDashboard() {
    try {
      await invoke("show_main_window");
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
      await refreshSummary();
      if (stopped) return;
      const period = expanded || summary?.sessions ? 250 : 1000;
      timer = window.setTimeout(sample, Math.max(50, period - (performance.now() - start)));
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

<div class="shell" class:dragging class:failed={sampleFailed} data-direction={expandDirection} style:--size={`${BALL_SIZE_CSS_PX}px`}>
  <button
    class="ball-handle"
    class:inPanel={expanded && !closing}
    class:active={!sampleFailed && (summary?.sessions ?? 0) > 0}
    type="button"
    title={`${description}。单击${expanded ? "收起" : "展开"}，拖动可移位`}
    aria-label={`${description}，${expanded ? "收起" : "展开"}悬浮球`}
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
    <svg class="ring" viewBox="0 0 64 64" aria-hidden="true">
      <circle cx="32" cy="32" r="29.4" />
      {#if summary?.cache_hit_rate != null}
        <circle
          class="progress"
          class:empty={summary.cache_hit_rate === 0}
          cx="32" cy="32" r="29.4" pathLength="100" stroke-dasharray="100"
          stroke-dashoffset={100 - summary.cache_hit_rate * 100}
          transform="rotate(-90 32 32)"
        />
      {/if}
    </svg>
    <span class="ball-label">
      {#if !sampleFailed}<img src={tideIcon} alt="Tide" draggable="false" />{/if}
      {sampleFailed ? "重试中" : "今日"}
    </span>
    <strong class:compact={today.length >= 5}>{today}</strong>
    <span class="ball-unit" class:delta={!!delta}>{delta || "Token"}</span>
  </button>
  <div class="glass-clip">
    <div bind:this={capsule} class="capsule" class:expanded class:closing>
      <div class="reveal">
        <button
          type="button"
          class="panel"
          inert={!expanded || closing}
          onclick={openDashboard}
          aria-label={[source, "打开 Tide", speedLabel + " " + (speedValue != null ? speed + " Token 每秒" : "暂无数据"),
            generation, "缓存命中 " + percent(summary?.cache_hit_rate), thirdLabel + " " + thirdValue].filter(Boolean).join("，")}
          title={panelHint}
        >
          <span class="metric speed" class:missing={speedValue == null}>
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
          </span>
          <span class="metric hit" class:missing={summary?.cache_hit_rate == null}>
            <span class="label"><Icon name="models" size={12} />缓存命中</span>
            <strong>{percent(summary?.cache_hit_rate)}</strong>
            <span class="track" aria-hidden="true">
              {#if summary?.cache_hit_rate != null}
                <i style:transform={"scaleX(" + Math.min(1, summary.cache_hit_rate) + ")"}></i>
              {/if}
            </span>
          </span>
          <span class="metric context" class:missing={summary?.context_rate == null && !showInput}>
            <span class="label">
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round" aria-hidden="true">
                <path d="M10 3a9 9 0 1 0 11 11H10Z" />
                <path d="M14 2v8h8a9 9 0 0 0-8-8Z" fill="currentColor" stroke="none" />
              </svg>{thirdLabel}
            </span>
            <strong>{thirdValue}</strong>
            {#if showInput}
              <small>Token</small>
            {:else}
              <span class="track" aria-hidden="true">
                {#if summary?.context_rate != null}
                  <i style:transform={"scaleX(" + Math.min(1, summary.context_rate) + ")"}></i>
                {/if}
              </span>
            {/if}
          </span>
          <span class="open">
            {#if summary?.agent}
              <span class="source">
                <Mark id={summary.agent} name={source} />
                {#if summary.agent === "claude-desktop" || summary.agent === "pi-desktop"}
                  <span>桌面</span>
                {:else if summary.agent === "claude-code"}
                  <span>终端</span>
                {/if}
              </span>
            {:else if summary && summary.sessions === 0}
              <span class="idle">空闲</span>
            {/if}
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <path d="M6 18 18 6M7 6h11v11" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
          </span>
        </button>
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
    --text: light-dark(#1b2738, #f3f6fb);
    --muted: light-dark(#536477, #bdc9d6);
    --edge: light-dark(#252c352a, #f4f6f832);
    --subtle: light-dark(#28323d20, #f1f4f725);
    --hover: light-dark(#fff, #303337);
    --signal: light-dark(#507398, #9fc2ea);
    --signal-soft: color-mix(in srgb, var(--signal) 13%, transparent);
    --error: light-dark(#ad322c, #ffb0a7);
    --background: light-dark(#f8fafd, #1c222c);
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
    --background: light-dark(rgb(238 243 249 / 78%), rgb(24 31 41 / 80%));
    --edge: light-dark(#ffffffae, #dfedff36);
    --subtle: light-dark(#344e701b, #d5e5fb26);
    --hover: light-dark(#ffffff87, #e3f1ff10);
    --signal: light-dark(#4d739a, #a3c5eb);
  }
  :global(html[data-glass="mist"]) .shell {
    --background: light-dark(rgb(240 244 249 / 94%), rgb(26 32 42 / 94%));
  }
  :global(html[data-glass]) .capsule {
    background-image:
      radial-gradient(ellipse at 45% 0%, light-dark(#fff9, #dbeaff0b), transparent 78%),
      linear-gradient(174deg, light-dark(#ffffff86, #e3eeff09), transparent 75%);
  }
  :global(html[data-glass]) .shell:not(.dragging) .capsule {
    box-shadow: inset 0 0 0 .75px var(--edge), inset 0 1px 1px light-dark(#fffd, #ffffff0b),
      inset 0 -3px 10px light-dark(#44658b08, #101c2b1c);
  }
  :global(html[data-glass]) .ring { stroke-width: 1.35; }
  :global(html[data-glass]) .metric + .metric::before {
    background: linear-gradient(transparent, var(--subtle) 35% 65%, transparent);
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
    box-shadow: inset 0 0 0 1px var(--edge), inset 0 -3px 12px #272b330a;
    overflow: hidden;
  }

  .shell[data-direction="left"] .capsule { padding: 0 var(--face) 0 0; }
  .reveal {
    height: 100%;
    overflow: hidden;
    mask-image: linear-gradient(to var(--fade-to), transparent, #000 28px);
  }
  @media (prefers-reduced-motion: no-preference) {
    .capsule, .panel { will-change: transform; }
  }
  .panel { transform: translateX(var(--counter)); }
  .capsule.expanded, .capsule.expanded .panel { transition: transform var(--fold); }
  .capsule.expanded:not(.closing), .capsule.expanded:not(.closing) .panel {
    transition: transform 215ms var(--ease);
    transform: translateX(0);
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
    grid-template-rows: var(--rows);
    width: var(--size);
    align-content: center;
    place-items: center;
    height: 100%;
    border-radius: 50%;
    cursor: grab;
    gap: 2px;
    touch-action: none;
    position: absolute;
    z-index: 1;
    isolation: isolate;
  }

  .ring {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    fill: none;
    stroke: light-dark(#cdd9e7, #424c5c);
    stroke-width: 1.5;
    transition: transform var(--fold);
  }

  /* 展开后让圆环嵌在胶囊里。触控热区与数字始终保持原位。 */
  .ball-handle.inPanel .ring, .ball-handle.inPanel::before {
    transform: scale(.89);
    transition-timing-function: var(--ease);
  }
  .progress {
    stroke: var(--signal);
    stroke-linecap: round;
    transition: stroke-dashoffset 190ms var(--ease), opacity 120ms ease;
  }

  .progress.empty { opacity: 0; }
  /* 复用应用图标，让黑 T 的白底融入圆盘，深色模式反向混合。 */
  .ball-label img {
    width: 14px;
    height: 14px;
    pointer-events: none;
    clip-path: inset(15% 10% round 1px);
    mix-blend-mode: multiply;
  }
  :global(html[data-theme="dark"]) .ball-label img {
    filter: invert(1) grayscale(1);
    mix-blend-mode: screen;
  }
  .ball-handle.active .ball-label { color: var(--text); }

  .failed .ring {
    stroke: var(--error);
    stroke-dasharray: 4 3;
  }

  .failed .ball-label {
    color: var(--error);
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
    transition: transform var(--fold), background-color 120ms ease;
    z-index: -1;
  }

  .ball-label, .ball-unit {
    color: var(--muted);
    font-size: 9.5px;
    font-weight: 500;
    line-height: 11px;
    white-space: nowrap;
  }

  .ball-unit.delta { color: var(--signal); font-weight: 600; }

  .ball-label {
    display: flex;
    align-items: center;
    gap: 2px;
    font-weight: 550;
  }

  .ball-unit {
    font-size: 9.5px;
    letter-spacing: .1px;
    transition: color 120ms ease;
  }

  strong {
    font-size: 15px;
    line-height: 19px;
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    letter-spacing: -.025em;
    white-space: nowrap;
  }

  .ball-handle strong { line-height: 20px; font-size: 15px; font-weight: 650; }
  .ball-handle strong.compact { font-size: 14px; }

  .panel {
    width: 100%;
    height: 100%;
    border-radius: 999px;
    padding-right: 15px;
    display: grid;
    align-items: center;
    grid-template-columns: 1.16fr 1.04fr 1fr 32px;
  }

  .shell[data-direction="left"] .panel {
    padding: 0 0 0 15px;
    grid-template-columns: 32px 1.16fr 1.04fr 1fr;
  }

  .shell[data-direction="left"] .open { order: -1; }

  .metric {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 2px;
    grid-template-rows: var(--rows);
    align-items: center;
    white-space: nowrap;
  }

  .label {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    line-height: 14px;
    font-weight: 500;
    color: var(--muted);
  }

  .label :global(svg) { color: var(--signal); opacity: .94; }

  .metric + .metric::before {
    content: "";
    position: absolute;
    top: 9px;
    bottom: 9px;
    left: 0;
    width: 1px;
    background: var(--subtle);
  }

  .metric strong {
    font-size: 15px;
    font-weight: 620;
    line-height: 20px;
    font-variant-numeric: tabular-nums;
    display: flex;
    align-items: baseline;
    gap: 3px;
    color: var(--text);
  }

  small {
    font-size: 9.5px;
    font-weight: 500;
    line-height: 1;
    color: var(--muted);
  }

  .spark, .track { width: 66%; color: var(--signal); }
  .spark { height: 10px; fill: none; }
  .track {
    height: 2.5px;
    border-radius: 3px;
    background: var(--subtle);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: linear-gradient(90deg, color-mix(in srgb, currentColor 69%, var(--background)), currentColor);
    border-radius: inherit;
    transform-origin: left;
    transition: transform 190ms var(--ease);
  }
  .missing .track, .missing .spark { visibility: hidden; }
  .missing strong, .missing .label :global(svg) { color: var(--tide-muted); }

  .open {
    position: relative;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    color: var(--muted);
    background: var(--hover);
    box-shadow: inset 0 0 0 1px var(--subtle);
    transition: background 120ms ease, color 120ms ease, transform 120ms var(--ease);
  }

  .open:has(.source) {
    grid-template-rows: 32px;
    background: var(--hover);
    box-shadow: inset 0 0 0 .75px var(--subtle), 0 1px 5px #151a210a;
    color: var(--text);
  }
  .open:has(.idle, .source span:not(.mark)) { background: transparent; box-shadow: none; }
  .open:has(.idle) { gap: 3px; }
  .idle { grid-row: 2; font-size: 10px; line-height: 12px; }
  .source, .open > svg {
    grid-area: 1 / 1;
    transition: opacity 120ms ease, transform 140ms var(--ease);
  }
  .source {
    display: grid;
    justify-items: center;
    gap: 2px;
    line-height: 12px;
    font-size: 10px;
    font-weight: 550;
  }
  .source :global(.mark) { zoom: .65; }
  .source:not(:has(> span:not(.mark)))::after {
    content: "";
    position: absolute;
    right: 0;
    bottom: 0;
    width: 8px;
    height: 8px;
    border: 1.5px solid light-dark(#f4f7fc, #252f3c);
    border-radius: 50%;
    background: var(--signal);
  }
  .source + svg { opacity: 0; transform: translate(-2px, 2px); }
  .open:hover .source, .panel:focus-visible .source { opacity: 0; transform: scale(.92); }
  .open:hover > svg, .panel:focus-visible .open > svg { opacity: 1; transform: none; }
  .open:hover:not(:has(.idle)), .panel:focus-visible .open:not(:has(.idle)) {
    background: var(--signal-soft);
    color: var(--signal);
  }

  .panel:active .open { opacity: .8; transform: scale(.96); }

  .spark .trace { transition: d 185ms var(--ease); }
  .spark circle { transition: cy 185ms var(--ease); }

  @media (prefers-reduced-motion: reduce) {
    .shell *, .shell *::before, .shell *::after { transition: none !important; }
    .panel:active .open { transform: none; }
  }
</style>
