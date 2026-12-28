<script lang="ts">
  import { localModelLabel, msg } from "../i18n/desktop.js";
  import { intlLocale } from "../i18n/language.js";
  import { tr } from "../i18n/index.js";
  import EffortBadge from "../monitor/EffortBadge.svelte";
  import PriceTier from "../monitor/PriceTier.svelte";
  import Mark from "../monitor/Mark.svelte";
  import { agentName, type Currency } from "../monitor/types";
  import UsageBands from "./UsageBands.svelte";
  import { effortLabel, modelName, priceBand } from "../monitor/requestLog";
  import { modelColor, projectColor, formatCost, formatModelCost, formatTokens } from "../utils/format.js";
  import { chartMetric } from "../stores/usage.js";
  import {
    type UsageGroup,
    type UsageVariant,
    isKeyInProjects,
    projectKey,
    sessionTarget,
    sharePercent,
    shareLabel,
    sortProjects,
  } from "./breakdownMetric.js";
  import type { ChartBucket, ProjectUsage, SessionUsage } from "../types/index.js";

  interface Props {
    models: UsageGroup[];
    currency: Currency;
    expandFirst?: boolean;
    byAgent?: boolean;
    openGroup?: (row: UsageGroup, variant?: UsageVariant) => void;
    modelHints?: Record<string, string>;
    highlightedKey?: string;
    projectStats?: ProjectUsage[] | null;
    projectBuckets?: ChartBucket[] | null;
    openSession?: (id: string, agent: string) => void;
  }
  let openModel = $state<string | null>(null);
  let { models: rows, currency, byAgent = false, expandFirst = false, openGroup, modelHints, highlightedKey = $bindable(""), projectStats, projectBuckets, openSession }: Props = $props();

  let byTokens = $derived($chartMetric === "tokens");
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
    sessionLimit = sessionPageSize;
    openProject = openProject === key ? null : key;
  }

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
</script>

<div class="bd">
  {#if visibleProjects.length > 0}
    <section class="projects" style:--row-count={visibleProjects.length}>
      <div class="bd-sep">
        <div class="column-name">{$tr.breakdown.projects}<span>{projects.length}</span></div>
        <span class="column-title">{msg("费用")}</span>
        <span class="model-tokens">{msg("Token")}</span>
        <span class="model-ratio">{byTokens ? msg("用量占比") : msg("费用占比")}</span>
      </div>
      {#each visibleProjects as project (projectKey(project))}
        {@const open = openProject === projectKey(project)}
        {@const series = projectSeries(project.path)}
        {@const value = byTokens ? project.tokens : project.cost}
        {@const percent = sharePercent(value, projectsTotal)}
        <button
          class="project-row"
          class:by-tokens={byTokens}
          style:--series={projectColor(series)}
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
          <span class="project-label">
            <span class="model-bar" class:active={open}></span>
            <span class="name-line">{project.path ? project.name : $tr.breakdown.noProject}</span>
          </span>
          <span class="model-cost" title={msg("官方价估算")}>{!project.cost && project.tokens ? msg("未计价") : formatCost(project.cost)}</span>
          <span class="model-tokens" title={project.tokens.toLocaleString(intlLocale()) + msg(" Token")}>{formatTokens(project.tokens)}</span>
          <span class="model-ratio">{shareLabel(percent)}</span>
          <span class="project-meta">
            {msg("{0} 个会话", project.session_count)}
            {#if percent != null}
              <span class="share"><i style:transform={"scaleX(" + percent / 100 + ")"}></i></span>
            {/if}
          </span>
        </button>
        {#if open}
          <div class="sub-group">
            {#each openSessions.slice(0, sessionLimit) as s (s.key)}
              {@const session = sessionInfo(s)}
              <button class="session-row"
                disabled={!session.agent || !session.id || !openSession}
                title={session.label + " · " + session.id}
                aria-label={msg("查看会话请求 ") + session.label + " · " + session.id}
                onclick={() => openSession?.(session.id, session.agent)}>
                <span class="session-name">{session.label}</span>
                <span class="model-cost">{!s.cost && s.tokens ? msg("未计价") : formatCost(s.cost)}</span>
                <span class="model-tokens" title={s.tokens.toLocaleString(intlLocale()) + msg(" Token")}>{formatTokens(s.tokens)}</span>
                <span class="model-ratio">{shareLabel(sharePercent(byTokens ? s.tokens : s.cost, projectsTotal))}</span>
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
            <small class="dense">
              {#if info.top?.effort}<EffortBadge value={info.top.effort} compact />{/if}
              <span>{info.top?.rate ? info.tier : info.label}</span>
            </small>
          </span>
          <span class="effort-col">
            <EffortBadge value={info.top?.effort} />
            {#if info.top?.rate}<small class="dual">{info.tier}</small>{/if}
          </span>
          <span class="tier-col">{#if info.top?.rate}<PriceTier rate={info.top.rate} />{:else}—{/if}</span>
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
          <UsageBands {row} {currency} {byAgent} {modelHints} {openGroup} />
        {/if}
      {/each}
    </section>
  {/if}
</div>

<style>
  .bd {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 3px calc(var(--inset, 17px) - 7px) 8px;
  }
  .projects, .models {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr) max-content max-content max-content;
    column-gap: 9px;
    font-variant-numeric: tabular-nums;
  }
  .projects .bd-sep, .models .bd-sep, .model-row {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    column-gap: inherit;
    padding-block: 8px;
  }
  .column-name { grid-column: 1 / 3; min-width: 0; }
  .column-name span { margin-left: 7px; }
  .column-title, .model-cost, .model-tokens, .model-ratio { text-align: right; }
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
  .project-row {
    display: grid;
    align-items: center;
    width: 100%;
    padding: 7px;
    border: none;
    background: none;
    cursor: var(--cursor-action);
    font: inherit;
    color: inherit;
    text-align: left;
    transition: background var(--t-fast) ease;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    gap: 5px 9px;
    min-height: clamp(54px, (100cqh - 260px) / var(--row-count), 68px);
    align-content: center;
    border-radius: 0;
  }
  .project-row + .project-row { border-top: 1px solid var(--border-subtle); }
  .project-row:hover, .project-row.focused, .project-row.open { background: var(--surface-2); }
  .project-label { display: flex; min-width: 0; align-items: center; gap: 7px; }
  .project-meta {
    display: grid;
    grid-template-columns: minmax(68px, max-content) minmax(0, 1fr);
    grid-column: 2 / -1;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
    color: var(--t3);
    font-size: var(--fs-small);
  }
  .project-meta .share { height: 4px; }
  .projects .sub-group, .session-row {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }
  .session-row {
    align-items: center;
    padding: 8px 7px; width: 100%; border: none; border-radius: 5px;
    font: 400 var(--fs-small)/1.35 var(--font-ui); text-align: right; font-variant-numeric: tabular-nums;
    color: var(--t2); background: transparent; cursor: var(--cursor-action);
    transition: background-color var(--t-fast), color var(--t-fast);
  }
  .session-row:disabled { cursor: default; }
  .session-row:not(:disabled):hover, .session-row:focus-visible { background: var(--surface-2); color: var(--tide); }
  .session-row small { grid-column: 1 / -1; color: var(--t3); }
  .session-name { grid-column: 2; white-space: nowrap; text-align: left; overflow: hidden; text-overflow: ellipsis; }
  .sub-more {
    grid-column: 1 / -1;
    padding: 8px 7px 8px 22px;
    font: 500 var(--fs-small)/1.2 var(--font-ui); color: var(--tide);
    background: transparent; border: 0; cursor: var(--cursor-action);
  }
  .sub-more:hover { text-decoration: underline; }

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
  .model-name .dense { display: flex; align-items: center; gap: 6px; margin-top: 3px; }
  .model-name .dense > span { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .effort-col .dual { display: block; margin-top: 3px; }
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
  .sub-group { overflow: hidden; animation: expandRows var(--t-fast) var(--ease-out); }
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
  .by-tokens .model-tokens, :is(.model-row, .project-row):not(.by-tokens) .model-cost {
    font: 500 var(--fs-label)/1.2 var(--font-ui);
    color: var(--t1);
  }
  .model-tokens {
    min-width: 56px; text-align: right;
  }
  .model-row :global(.mark), .model-bar { justify-self: center; }
</style>
