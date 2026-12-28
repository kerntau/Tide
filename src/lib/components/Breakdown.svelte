<script lang="ts">
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import { intlLocale } from "../i18n/language.js";
  import { tr } from "../i18n/index.js";
  import EffortBadge from "../monitor/EffortBadge.svelte";
  import PriceTier from "../monitor/PriceTier.svelte";
  import Mark from "../monitor/Mark.svelte";
  import { agentName } from "../monitor/types";
  import UsageBands from "./UsageBands.svelte";
  import { effortLabel, modelName, priceBand } from "../monitor/requestLog";
  import { tick } from "svelte";
  import { modelColor, formatCost, formatModelCost, formatTokens, deviceColor, deviceDisplayNames } from "../utils/format.js";
  import { settings } from "../stores/settings.js";
  import { chartMetric, chartSegmentMode } from "../stores/usage.js";
  import {
    type UsageGroup,
    type UsageVariant,
    isKeyInProjects,
    projectKey,
    scopePercent,
    sessionTarget,
    sharePercent,
    shareLabel,
    sortDevices,
    sortProjects,
  } from "./breakdownMetric.js";
  import type { AccordionToggleDetail, ChartBucket, DeviceSummary, ProjectUsage, SessionUsage, SubagentStats } from "../types/index.js";

  const ACCORDION_TRANSITION_MS = 120;
  const MAX_VISIBLE_DEVICES = 5;

  interface Props {
    models: UsageGroup[];
    expandFirst?: boolean;
    byAgent?: boolean;
    openGroup?: (row: UsageGroup, variant?: UsageVariant) => void;
    modelHints?: Record<string, string>;
    highlightedKey?: string;
    totalTokens?: number;
    onAccordionToggle?: (detail: AccordionToggleDetail) => void;
    subagentStats: SubagentStats | null;
    projectStats?: ProjectUsage[] | null;
    projectBuckets?: ChartBucket[] | null;
    deviceBreakdown?: DeviceSummary[] | null;
    onDeviceSelect?: (device: string) => void;
    onShowAllDevices?: () => void;
    openSession?: (id: string, agent: string) => void;
  }
  let openModel = $state<string | null>(null);
  let { models, byAgent = false, expandFirst = false, openGroup, modelHints, highlightedKey = $bindable(""), totalTokens, onAccordionToggle, subagentStats, projectStats, projectBuckets, deviceBreakdown, onDeviceSelect, onShowAllDevices, openSession }: Props = $props();

  let byTokens = $derived($chartMetric === "tokens");
  let subagentTotalTokens = $derived(
    subagentStats ? subagentStats.main.tokens + subagentStats.subagents.tokens : 0,
  );

  let projects = $derived(projectStats ?? []);
  let projectKeys = $derived(new Set(projectBuckets?.flatMap((bucket) =>
    bucket.segments.map((segment) => segment.model_key),
  )));
  // 与图表复用同一个分组键，非独立展示的项目对应“其他项目”扇区。
  function projectSeries(path: string | null) {
    if (!path) return "project:none";
    const key = "project:" + path;
    return projectKeys.has(key) ? key : "project:other";
  }
  let visibleProjects = $derived(sortProjects(projects, $chartMetric));
  let projectsTotal = $derived(projects.reduce((sum, p) => sum + (byTokens ? p.tokens : p.cost), 0));
  // One project open at a time, keyed by path ("" = no project).
  let openProject = $state<string | null>(null);
  const sessionPageSize = 20;
  let sessionLimit = $state(sessionPageSize);
  let openSessions = $derived.by(() => {
    const project = projects.find((p) => projectKey(p) === openProject);
    return project ? sortProjects(project.sessions, $chartMetric) : [];
  });

  $effect(() => {
    if (openProject !== null && !isKeyInProjects(openProject, visibleProjects)) {
      openProject = null;
      void tick().then(() => {
        onAccordionToggle?.({ durationMs: ACCORDION_TRANSITION_MS, expanding: false, scope: "projects" });
      });
    }
  });

  const sessionTime = $derived(new Intl.DateTimeFormat(intlLocale(), {
    month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false,
  }));

  function sessionInfo(session: SessionUsage) {
    const { agent, id } = sessionTarget(session.key);
    const time = Date.parse(session.last_active);
    const date = Number.isFinite(time) ? sessionTime.format(time) : "";
    const label = session.title || [agentName(agent), date].filter(Boolean).join(" · ") || id.slice(0, 8);
    return { agent, id, label };
  }

  function toggleProject(p: ProjectUsage) {
    const key = projectKey(p);
    const expanding = openProject !== key;
    sessionLimit = sessionPageSize;
    openProject = expanding ? key : null;
    if (expanding) accordionStates = { ...accordionStates, devices: false };
    void tick().then(() => {
      onAccordionToggle?.({ durationMs: ACCORDION_TRANSITION_MS, expanding, scope: "projects" });
    });
  }

  let hiddenModels = $state<string[]>([]);
  $effect(() => {
    const unsub = settings.subscribe((s) => (hiddenModels = s.hiddenModels));
    return unsub;
  });

  let rows = $derived(
    [...models]
      .filter((m) => !hiddenModels.includes(m.model_key))
      .sort((a, b) => byTokens ? b.tokens - a.tokens : b.cost - a.cost)
  );

  let expandedKey = $derived(openModel ?? (expandFirst ? rows[0]?.model_key : ""));
  $effect(() => {
    void byAgent;
    openModel = null;
  });

  // 主行的模型、推理设置与单价来自同一组合，其他组合展开后可见。
  function summary(row: UsageGroup) {
    const top = row.variants[0];
    const labels = new Set<string>();
    for (const band of row.variants) {
      labels.add(byAgent ? modelName(band.name) : agentName(band.agent));
    }
    return {
      label: row.provider ? localModelLabel(row.provider) : [...labels][0] ?? "",
      effort: effortLabel(top?.effort), tier: priceBand(top?.rate), top,
      labels: [...labels].join(" · "),
    };
  }

  let modelsTotal = $derived(rows.reduce((sum, row) => sum + (byTokens ? row.tokens : row.cost), 0));

  // Sort devices: local first, then by active metric descending.
  let sortedDevices = $derived(
    deviceBreakdown ? sortDevices(deviceBreakdown, $chartMetric) : [],
  );

  // Display names (raw `device` stays the identity used for color/selection/toggle).
  let deviceNames = $derived(deviceDisplayNames(sortedDevices.map((d) => d.device)));

  let visibleDevices = $derived(sortedDevices.slice(0, MAX_VISIBLE_DEVICES));
  let hasMoreDevices = $derived(sortedDevices.length > MAX_VISIBLE_DEVICES);
  let devicesTotal = $derived(
    sortedDevices.reduce((sum, d) => sum + (byTokens ? d.total_tokens : d.total_cost), 0),
  );

  type AccordionScope = "main" | "subagents" | "devices";

  // Replace three separate boolean states with one map
  let accordionStates = $state<Record<AccordionScope, boolean>>({
    main: false,
    subagents: false,
    devices: false,
  });

  // Mutual exclusion table
  const MUTUAL_EXCLUSIONS: Record<AccordionScope, AccordionScope[]> = {
    main: ["devices"],
    subagents: ["devices"],
    devices: ["main", "subagents"],
  };

  function toggleAccordion(scope: AccordionScope) {
    const expanding = !accordionStates[scope];

    // Update state immutably
    const next = { ...accordionStates, [scope]: expanding };
    if (expanding) {
      for (const exclusive of MUTUAL_EXCLUSIONS[scope]) {
        next[exclusive] = false;
      }
    }
    accordionStates = next;
    if (expanding && scope === "devices") openProject = null;
    void tick().then(() => {
      onAccordionToggle?.({
        durationMs: ACCORDION_TRANSITION_MS,
        expanding,
        scope,
      });
    });
  }
</script>

<div class="bd">
  {#if subagentStats}
    <div class="bd-sep">{$tr.breakdown.agents}</div>

    <!-- Main agent row -->
    <button
      class="agent-row"
      class:open={accordionStates.main}
      onclick={() => toggleAccordion("main")}
    >
      <span class="ind"><span class="ind-shape"></span></span>
      <span class="agent-bar" style="background:var(--scope-main)"></span>
      <span class="agent-name">{$tr.breakdown.main}</span>
      {#if subagentStats.main.top_models.length > 0}
        <span class="agent-dots" class:hidden={accordionStates.main}>
          {#each subagentStats.main.top_models as m}
            <span class="agent-dot" style="background:{modelColor(m.model_key)}" title={m.display_name}></span>
          {/each}
        </span>
      {/if}
      <span class="agent-cost">{byTokens ? formatTokens(subagentStats.main.tokens) : formatCost(subagentStats.main.cost)}</span>
      <span class="agent-pct">{scopePercent(subagentStats.main, $chartMetric, totalTokens, subagentTotalTokens)?.toFixed(0) ?? "—"}%</span>
    </button>
    {#if accordionStates.main}
      <div class="sub-group">
        <div class="sub-inner">
          {#each subagentStats.main.top_models as m}
          <div class="sub-row">
            <span class="sub-bar" style="background:{modelColor(m.model_key)}"></span>
            <div class="sub-info">
              <div class="sub-name-row">
                <span class="sub-name">{m.display_name}</span>
                <span class="sub-cost">{formatModelCost(m.cost, m.pricing_available, m.model_key, $tr)}</span>
              </div>
              <div class="sub-tokens"><span>{$tr.breakdown.tokensIn(formatTokens(m.input_tokens))}</span><span>{$tr.breakdown.tokensOut(formatTokens(m.output_tokens))}</span>{#if m.cache_read_tokens > 0}<span>{$tr.breakdown.tokensCache(formatTokens(m.cache_read_tokens))}</span>{/if}</div>
            </div>
          </div>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Subagents row -->
    <button
      class="agent-row"
      class:open={accordionStates.subagents}
      onclick={() => toggleAccordion("subagents")}
    >
      <span class="ind"><span class="ind-shape"></span></span>
      <span class="agent-bar" style="background:var(--scope-sub)"></span>
      <span class="agent-name">{$tr.breakdown.subagents} <span class="agent-meta">{subagentStats.subagents.session_count}</span></span>
      {#if subagentStats.subagents.top_models.length > 0}
        <span class="agent-dots" class:hidden={accordionStates.subagents}>
          {#each subagentStats.subagents.top_models as m}
            <span class="agent-dot" style="background:{modelColor(m.model_key)}" title={m.display_name}></span>
          {/each}
        </span>
      {/if}
      <span class="agent-cost">{byTokens ? formatTokens(subagentStats.subagents.tokens) : formatCost(subagentStats.subagents.cost)}</span>
      <span class="agent-pct">{scopePercent(subagentStats.subagents, $chartMetric, totalTokens, subagentTotalTokens)?.toFixed(0) ?? "—"}%</span>
    </button>
    {#if accordionStates.subagents}
      <div class="sub-group">
        <div class="sub-inner">
          {#each subagentStats.subagents.top_models as m}
          <div class="sub-row">
            <span class="sub-bar" style="background:{modelColor(m.model_key)}"></span>
            <div class="sub-info">
              <div class="sub-name-row">
                <span class="sub-name">{m.display_name}</span>
                <span class="sub-cost">{formatModelCost(m.cost, m.pricing_available, m.model_key, $tr)}</span>
              </div>
              <div class="sub-tokens"><span>{$tr.breakdown.tokensIn(formatTokens(m.input_tokens))}</span><span>{$tr.breakdown.tokensOut(formatTokens(m.output_tokens))}</span>{#if m.cache_read_tokens > 0}<span>{$tr.breakdown.tokensCache(formatTokens(m.cache_read_tokens))}</span>{/if}</div>
            </div>
          </div>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Per-scope change attribution -->
    {#if subagentStats.main.added_lines > 0 || subagentStats.main.removed_lines > 0 || subagentStats.subagents.added_lines > 0 || subagentStats.subagents.removed_lines > 0}
      <div class="ch-row">
        {#if subagentStats.main.added_lines > 0 || subagentStats.main.removed_lines > 0}
          <div><span class="ch-scope">{$tr.breakdown.mainShort}</span> <span class="ch-plus">+{subagentStats.main.added_lines.toLocaleString()}</span>/<span class="ch-minus">&minus;{subagentStats.main.removed_lines.toLocaleString()}</span></div>
        {/if}
        {#if subagentStats.subagents.added_lines > 0 || subagentStats.subagents.removed_lines > 0}
          <div><span class="ch-scope">{$tr.breakdown.subShort}</span> <span class="ch-plus">+{subagentStats.subagents.added_lines.toLocaleString()}</span>/<span class="ch-minus">&minus;{subagentStats.subagents.removed_lines.toLocaleString()}</span></div>
        {/if}
      </div>
    {/if}
  {/if}

  <!-- Projects section (Claude/Codex sessions grouped by git repository) -->
  {#if visibleProjects.length > 0}
    <section class="projects">
      <div class="bd-sep">
        {$tr.breakdown.projects}<span>{projects.length}</span>
        <span class="column-title">{byTokens ? msg("Token") : msg("费用")} {msg("/ 占比")}</span>
      </div>
      {#each visibleProjects as project (projectKey(project))}
        {@const open = openProject === projectKey(project)}
        {@const series = projectSeries(project.path)}
        {@const value = byTokens ? project.tokens : project.cost}
        <button
          class="agent-row"
          class:open
          aria-expanded={open}
          class:focused={series !== "project:other" && highlightedKey === series && value > 0}
          onmouseenter={() => { if (value > 0) highlightedKey = series; }}
          onmouseleave={() => { highlightedKey = ""; }}
          onfocus={() => { if (value > 0) highlightedKey = series; }}
          onblur={() => { highlightedKey = ""; }}
          onclick={() => toggleProject(project)}
          title={series === "project:other" ? project.path + msg(" · 图中归入其他项目") : project.path ?? $tr.breakdown.noWorkingDirectory}
        >
          <svg class="chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg>
          {#if $chartSegmentMode === "project"}
            <span class="model-bar" style:background={project.path ? deviceColor(series) : "#9a9a9a"}></span>
          {/if}
          <span class="agent-name proj-name">{project.path ? project.name : $tr.breakdown.noProject} <span class="agent-meta">{msg("{0} 个会话", project.session_count)}</span></span>
          <span class="agent-cost">{byTokens ? formatTokens(project.tokens) : !project.cost && project.tokens ? msg("未计价") : formatCost(project.cost)}</span>
          <span class="agent-pct">{shareLabel(sharePercent(value, projectsTotal))}</span>
        </button>
        {#if open}
          <div class="sub-group">
            <div class="sub-inner">
              {#each openSessions.slice(0, sessionLimit) as s (s.key)}
                {@const session = sessionInfo(s)}
                <button class="session-row"
                  disabled={!session.agent || !session.id || !openSession}
                  title={session.label + " · " + session.id}
                  aria-label={msg("查看会话请求 ") + session.label + " · " + session.id}
                  onclick={() => openSession?.(session.id, session.agent)}>
                  <span class="session-name">{session.label}</span>
                  <span>{$tr.breakdown.sessionTokens(formatTokens(s.tokens))}</span>
                  <span>{!s.cost && s.tokens ? msg("未计价") : formatCost(s.cost)}</span>
                  {#if s.subagent_cost > 0 && s.cost > 0}
                    <small>{$tr.breakdown.subagentShare(((s.subagent_cost / s.cost) * 100).toFixed(0))}</small>
                  {/if}
                </button>
              {/each}
              {#if openSessions.length > sessionLimit}
                <button class="sub-more" onclick={() => sessionLimit += sessionPageSize}>
                  {msg("查看更多会话 · 剩余 {0} 个", openSessions.length - sessionLimit)}
                </button>
              {/if}
            </div>
          </div>
        {/if}
      {/each}
    </section>
  {/if}

  <!-- Models section -->
  {#if rows.length > 0}
    <section class="models" style:--row-count={rows.length}>
      <div class="bd-sep">
        <div class="column-name">{byAgent ? msg("来源") + " / " + msg("主要模型") : rows.some((row) => row.provider) ? msg("模型 / 供应商") : $tr.breakdown.models}<span>{rows.length}</span></div>
        <span class="effort-col" title={msg("主要组合按当前指标排序，展开可查看全部档位")}>
          <span class="dual">{msg("强度 / 计费")}</span><span class="separate">{msg("推理设置")}</span>
        </span>
        <span class="tier-col">{msg("计费档位")}</span>
        <span class="column-title">{msg("费用")}</span>
        <span class="model-tokens">{msg("Token")}</span>
        <span class="model-ratio">{byTokens ? msg("用量占比") : msg("费用占比")}</span>
      </div>
      {#each rows as row (row.model_key)}
        {@const percent = sharePercent(byTokens ? row.tokens : row.cost, modelsTotal)}
        {@const tokenText = row.tokens.toLocaleString(intlLocale())}
        {@const active = expandedKey === row.model_key}
        {@const info = summary(row)}
        {@const name = modelName(row.display_name)}
        <button class="model-row" class:by-tokens={byTokens} data-agent={byAgent ? row.model_key : undefined}
          style:--series={byAgent ? "var(--agent-color, var(--tide))" : modelColor(row.model_key)}
          type="button" class:focused={highlightedKey === row.model_key}
          aria-expanded={active}
          aria-label={[name, info.label, info.effort, info.tier, formatTokens(row.tokens) + msg(" Token"), shareLabel(percent),
            active ? msg("收起计费明细") : msg("展开计费明细")].filter(Boolean).join(" · ")}
          onclick={() => { openModel = active ? "" : row.model_key; }}
          onmouseenter={() => { if (percent) highlightedKey = row.model_key; }}
          onmouseleave={() => { highlightedKey = ""; }}
          onfocus={() => { if (percent) highlightedKey = row.model_key; }}
          onblur={() => { highlightedKey = ""; }}>
          {#if byAgent}
            <Mark id={row.model_key} size={18} />
          {:else}<span class="model-bar" class:active></span>{/if}
          <span class="model-name" title={[name, info.labels, info.effort, info.tier].filter(Boolean).join(" · ")}>
            <span class="name-line">{name}</span>
            <small class="origin">{info.label}</small>
            <small class="dense">{info.effort !== "—" ? info.effort + " · " : ""}{info.tier}</small>
          </span>
          <span class="effort-col">
            <EffortBadge value={info.top?.effort} />
            <small class="dual">{info.tier}</small>
          </span>
          <span class="tier-col"><PriceTier rate={info.top?.rate} /></span>
          <span class="model-cost" title={row.pricing_available === false ? msg("有未计价的用量，金额仅包含已知官方单价的部分") : msg("点击查看计费档位和单价")}>{row.pricing_available === false && !row.cost ? msg("未计价") : formatModelCost(row.cost, row.pricing_available, row.model_key, $tr)}</span>
          <span class="model-tokens" title={tokenText + msg(" Token")}>{formatTokens(row.tokens)}</span>
          <span class="model-ratio">{shareLabel(percent)}</span>
          {#if percent != null}
            <span class="share" title={shareLabel(percent)}>
              <i style:transform={"scaleX(" + percent / 100 + ")"}></i>
            </span>
          {/if}
        </button>
        {#if active}
          <UsageBands {row} {byAgent} {modelHints} {openGroup} />
        {/if}
      {/each}
    </section>
  {/if}

  <!-- Devices section (only when SSH hosts configured) -->
  {#if sortedDevices.length > 0}
    <div class="bd-sep">{$tr.breakdown.devices}</div>

    <button
      class="agent-row"
      class:open={accordionStates.devices}
      onclick={() => toggleAccordion("devices")}
    >
      <span class="ind"><span class="ind-shape"></span></span>
      <span class="agent-name">{$tr.breakdown.devices} <span class="agent-meta">{sortedDevices.length}</span></span>
      <span class="agent-cost">{byTokens ? formatTokens(devicesTotal) : formatCost(devicesTotal)}</span>
    </button>
    {#if accordionStates.devices}
      <div class="sub-group">
        <div class="sub-inner">
          {#each visibleDevices as device (device.device)}
          <div class="device-row">
            <span class="device-color-bar" style="background:{deviceColor(device.device)}"></span>
            <button class="device-info" type="button" onclick={() => onDeviceSelect?.(device.device)}>
              <span class="device-name-row">
                <span class="device-name">{deviceNames.get(device.device) ?? device.device}</span>
                {#if device.is_local}
                  <span class="device-badge">{$tr.breakdown.thisDevice}</span>
                {/if}
                <span class="device-cost">{byTokens ? formatTokens(device.total_tokens) : formatCost(device.total_cost)}</span>
              </span>
            </button>
          </div>
          {/each}
          {#if hasMoreDevices}
            <button class="device-more" onclick={() => onShowAllDevices?.()} type="button">
              {$tr.breakdown.moreDevices(sortedDevices.length - MAX_VISIBLE_DEVICES)}
            </button>
          {/if}
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .bd {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 3px calc(var(--inset, 17px) - 7px) 8px;
  }
  .models {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) max-content max-content max-content;
    column-gap: 9px;
    font-variant-numeric: tabular-nums;
  }
  .models .bd-sep, .model-row {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    column-gap: inherit;
    padding-block: 8px;
  }
  .column-name { grid-column: 1 / 3; min-width: 0; }
  .column-name span { margin-left: 7px; }
  .models .column-title, .model-cost, .model-tokens, .model-ratio { text-align: right; }
  .models .bd-sep .model-ratio, .model-row .model-ratio { grid-column: -2; }

  .bd-sep {
    display: flex;
    gap: 9px;
    align-items: baseline;
    padding: 8px 7px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    position: sticky;
    top: 0;
    z-index: 1;
    font: 550 var(--fs-strong)/1.3 var(--font-ui);
    color: var(--t1);
  }
  .bd-sep span {
    font-weight: 400;
    font-size: var(--fs-small);
    color: var(--t3);
  }
  .column-title { margin-left: auto; }
  .chevron {
    flex: 0 0 12px;
    width: 12px;
    height: 12px;
    stroke-width: 1.6;
    stroke: var(--t3);
    fill: none;
    transition: transform var(--t-fast);
  }
  .open .chevron { transform: rotate(90deg); }
  /* ── Agent rows ── */
  .agent-row {
    display: flex; align-items: center; width: 100%;
    min-height: 34px; padding: 7px; gap: 9px;
    border: none; background: none; border-radius: 6px; cursor: var(--cursor-action);
    font: inherit; color: inherit; text-align: left;
    transition: background var(--t-fast) ease;
  }
  .agent-row:hover, .agent-row.focused { background: var(--surface-2); }
  .agent-bar { width: 2.5px; height: 14px; border-radius: 1.5px; flex-shrink: 0; }
  .proj-name { overflow-wrap: anywhere; }
  .agent-name {
    font: 400 var(--fs-label)/1.2 var(--font-ui);
    color: var(--t2); flex: 1; min-width: 0;
  }
  .agent-meta { margin-left: 4px; font: 400 var(--fs-fine)/1 var(--font-ui); color: var(--t4); font-variant-numeric: tabular-nums; }
  .agent-cost { font: 500 var(--fs-label)/1.2 var(--font-ui); color: var(--t1); font-variant-numeric: tabular-nums; }
  .agent-pct { font: 400 var(--fs-small)/1.2 var(--font-ui); color: var(--t3); min-width: 44px; text-align: right; font-variant-numeric: tabular-nums; }

  /* ── Dot → line indicator ── */
  .ind {
    width: 12px; height: 14px; flex-shrink: 0;
    display: flex; align-items: center; justify-content: center;
  }
  .ind-shape {
    width: 4px; height: 4px;
    background: var(--t4);
    border-radius: 2px;
    transition: width var(--t-normal) var(--ease-out),
                height var(--t-normal) var(--ease-out),
                border-radius var(--t-normal) var(--ease-out),
                background var(--t-fast) ease;
    opacity: 0.6;
  }
  .agent-row:hover .ind-shape { opacity: 1; }
  .agent-row.open .ind-shape {
    width: 1.5px; height: 12px;
    border-radius: 1px;
    opacity: 0.4;
  }

  /* ── Model dots (collapsed) ── */
  .agent-dots {
    display: flex; gap: 3px; margin-right: 4px;
    transition: opacity var(--t-slow) ease, transform var(--t-slow) ease;
  }
  .agent-dots.hidden {
    opacity: 0;
    transform: scale(0.5);
    pointer-events: none;
  }
  .agent-dot {
    width: 5px; height: 5px; border-radius: 50%; flex-shrink: 0;
    opacity: 0.8;
    transition: opacity var(--t-fast) ease;
  }
  .agent-row:hover .agent-dot { opacity: 1; }

  /* ── Expandable sections ── */
  .sub-group {
    overflow: hidden;
  }
  .sub-inner { min-height: 0; }

  .sub-row {
    display: flex; align-items: flex-start;
    min-height: 22px; padding: 4px 7px 4px 24px; gap: 7px;
    border-radius: 5px;
    transition: background var(--t-fast) ease;
  }
  .sub-row:hover {
    background: var(--surface-2);
  }
  .sub-bar { width: 2px; height: 10px; border-radius: 1px; flex-shrink: 0; margin-top: 2px; }
  .sub-info { flex: 1; min-width: 0; }
  .sub-name-row { display: flex; align-items: center; gap: 4px; }
  .sub-name { font: 400 var(--fs-small)/1.2 var(--font-ui); color: var(--t3); flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub-cost { font: 400 var(--fs-small)/1.2 var(--font-ui); color: var(--t2); }
  .sub-tokens {
    display: flex; flex-wrap: wrap; gap: 2px 8px;
    font: 400 var(--fs-fine)/1 var(--font-ui); color: var(--t4);
    margin-top: 2px; font-variant-numeric: tabular-nums;
  }

  .session-row {
    display: grid; grid-template-columns: minmax(0, 1fr) 86px 75px; align-items: center;
    gap: 4px; padding: 7px 7px 7px 22px; width: 100%; border: none; border-radius: 5px;
    font: 400 var(--fs-small)/1.35 var(--font-ui); text-align: right; font-variant-numeric: tabular-nums;
    color: var(--t2); background: transparent; cursor: var(--cursor-action);
    transition: background-color var(--t-fast), color var(--t-fast);
  }
  .session-row:disabled { cursor: default; }
  .session-row:not(:disabled):hover, .session-row:focus-visible { background: var(--surface-2); color: var(--tide); }
  .session-row small { grid-column: 1 / -1; color: var(--t3); }
  .session-name { white-space: nowrap; text-align: left; overflow: hidden; text-overflow: ellipsis; }
  .proj-name .agent-meta { white-space: nowrap; }
  .sub-more {
    padding: 8px 7px 8px 22px;
    font: 500 var(--fs-small)/1.2 var(--font-ui); color: var(--tide);
    background: transparent; border: 0; cursor: var(--cursor-action);
  }
  .sub-more:hover { text-decoration: underline; }

  /* ── Change attribution ── */
  .ch-row {
    display: flex; gap: 16px; padding: 2px 9px 4px;
    font: 400 var(--fs-fine)/1 var(--font-ui); color: var(--t4);
  }
  .ch-scope { color: var(--t4); }
  .ch-plus { color: var(--ch-plus); }
  .ch-minus { color: var(--ch-minus); }

  /* ── Device rows ── */
  .device-row {
    display: flex; align-items: center;
    width: 100%; min-height: 28px; padding: 4px 7px 4px 24px; gap: 4px;
    border: none; background: none; border-radius: 6px; cursor: var(--cursor-action);
    font: inherit; color: inherit; text-align: left;
    transition: background var(--t-fast) ease;
  }
  .device-row:hover { background: var(--surface-2); }

  .device-color-bar { width: 2px; height: 14px; border-radius: 1px; flex-shrink: 0; }
  .device-info {
    flex: 1; min-width: 0;
    border: none; background: none; cursor: var(--cursor-action);
    font: inherit; color: inherit; text-align: left; padding: 0;
    -webkit-app-region: no-drag;
  }
  .device-name-row { display: flex; align-items: center; gap: 4px; }
  .device-name { font: 400 var(--fs-small)/1.2 var(--font-ui); color: var(--t2); flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .device-badge {
    font: 500 var(--fs-fine)/1 var(--font-ui); color: var(--t4);
    background: var(--surface-hover, rgba(128,128,128,0.1));
    padding: 1px 4px; border-radius: 3px; flex-shrink: 0;

  }
  .device-cost { font: 500 var(--fs-small)/1.2 var(--font-ui); color: var(--t1); flex-shrink: 0; font-variant-numeric: tabular-nums; }
  .device-more {
    display: block; width: 100%; padding: 4px 7px 4px 24px;
    border: none; background: none; cursor: var(--cursor-action);
    font: 400 var(--fs-fine)/1.2 var(--font-ui); color: var(--t3);
    text-align: left;
    transition: color var(--t-fast) ease;
    -webkit-app-region: no-drag;
  }
  .device-more:hover { color: var(--t2); }

  /* ── Model rows ── */
  .model-row {
    width: 100%; text-align: left; font: inherit; color: inherit;
    border: 0; background: transparent; cursor: var(--cursor-action);
    min-height: var(--row-size, clamp(46px, (100cqh - 48px) / var(--row-count), 62px));
    padding: 6px 7px;
    row-gap: 4px;
    transition: background var(--t-fast);
  }
  .model-row + .model-row { border-top: 1px solid color-mix(in srgb, var(--border) 58%, transparent); }
  .model-row:hover, .model-row.focused, .model-row[aria-expanded="true"] { background: var(--surface-2); }
  .model-row:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .model-bar.active { transform: rotate(45deg); }
  .name-line, .model-name small, .effort-col, .tier-col {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .name-line { display: block; font-weight: 520; color: var(--t1); }
  .model-name small, .effort-col small {
    font: 400 var(--fs-small)/1.2 var(--font-ui);
    color: var(--t3);
  }
  .model-name .dense, .effort-col .dual { display: block; margin: 3px 0 0; }
  .tier-col, .effort-col, .separate, .origin { display: none; }
  .model-row .effort-col, .model-row .tier-col { color: var(--t2); font-size: var(--fs-body); }
  .model-ratio {
    min-width: 46px;
    color: var(--t2);
    font-size: var(--fs-small);
    font-variant-numeric: tabular-nums;
  }
  @container (min-width: 498px) {
    .models {
      grid-template-columns: 18px minmax(0, 1fr) minmax(84px, max-content) minmax(60px, max-content) minmax(62px, max-content) 54px;
      column-gap: 10px;
    }
    .effort-col, .model-name .origin { display: block; }
    .model-name .origin { margin-top: 3px; }
    .model-name .dense { display: none; }
  }
  @container (min-width: 600px) {
    .models {
      grid-template-columns: 18px minmax(0, 1fr) minmax(88px, max-content) minmax(70px, max-content) minmax(66px, max-content) 15% 52px;
    }
    .model-row .share { grid-column: -3; grid-row: 1; height: 5px; }
    .models .bd-sep .model-ratio { grid-column: -3 / -1; }
  }
  @container (min-width: 712px) {
    .models {
      grid-template-columns: 18px minmax(0, 1fr) minmax(90px, max-content) minmax(90px, max-content)
        minmax(76px, max-content) minmax(74px, max-content) 14% 52px;
      column-gap: clamp(10px, 1.6cqi, 19px);
    }
    .tier-col, .separate { display: block; }
    .effort-col .dual { display: none; }
  }
  @container (max-width: 375px) {
    .models { column-gap: 7px; }
    .models .model-tokens { min-width: 44px; }
  }
  .model-bar { transition: transform var(--t-fast) var(--ease-out); width: 8px; height: 8px; border-radius: 2px; flex-shrink: 0; background: var(--series); }
  .share {
    grid-column: 2 / -1;
    border-radius: 3px;
    overflow: hidden;
    height: 3px;
    background: var(--surface-hover);
  }
  .share i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--series);
    transform-origin: left;
    transition: transform var(--t-normal) var(--ease-out);
  }
  .sub-group { animation: expandRows var(--t-fast) var(--ease-out); }
  @keyframes expandRows { from { opacity: .5; transform: translateY(-3px); } }
  .model-name {
    font: 400 var(--fs-label)/1.2 var(--font-ui);
    color: var(--t2); min-width: 0;
  }
  .model-cost, .model-tokens {
    color: var(--t3);
    font: 400 var(--fs-small)/1.2 var(--font-ui);
    font-variant-numeric: tabular-nums;
  }
  .model-row.by-tokens .model-tokens, .model-row:not(.by-tokens) .model-cost {
    font: 500 var(--fs-label)/1.2 var(--font-ui);
    color: var(--t1);
  }
  .model-tokens {
    min-width: 56px; text-align: right;
  }
  .model-row :global(.mark), .model-bar { justify-self: center; }
</style>
