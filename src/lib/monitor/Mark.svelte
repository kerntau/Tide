<script lang="ts" module>
  import { invoke } from "@tauri-apps/api/core";
  import { isWindows } from "../utils/platform.js";
  import antigravity from "../assets/agents/antigravity.svg";
  import claudeDesktop from "../assets/agents/claude-desktop.svg";
  import codex from "../assets/agents/codex.svg";
  import copilot from "../assets/agents/copilot.svg";
  import deepseek from "../assets/agents/deepseek.svg";
  import mimo from "../assets/agents/mimo.svg";
  import minimax from "../assets/agents/minimax.svg";
  import pi from "../assets/agents/pi.svg";
  import piDesktop from "../assets/agents/pi-desktop.png";
  import qoder from "../assets/agents/qoder-cn.svg";
  import t3 from "../assets/agents/t3.svg";

  // 以本地解析器的 ID 为准，Pi 和 Pi Desktop 使用各自的应用标志。
  const logos = new Map([
    ["claude-desktop", claudeDesktop],
    ["codex", codex],
    ["pi", pi],
    ["pi-desktop", piDesktop],
    ["minimax", minimax],
    ["dsh", deepseek],
    ["antigravity", antigravity],
    ["copilot", copilot],
    ["qoder-cn", qoder],
    ["t3", t3],
    ["mimocode", mimo],
  ]);
  // 每个窗口请求一次，不随表格行和实时采样重复读取。未安装时保留对应的内置品牌标志。
  let installed = $state.raw<Record<string, string>>({});
  if (isWindows() && "__TAURI_INTERNALS__" in window) {
    invoke<Record<string, string>>("agent_icons")
      .then((icons) => { installed = icons; })
      .catch((error) => console.warn("无法读取应用图标", error));
  }
</script>

<script lang="ts">
  import ProviderLogo from "../components/ProviderLogo.svelte";
  import Icon from "./Icon.svelte";

  let { id, size = 16 }: { id: string; size?: number | "tile" } = $props();
  const provider = $derived(id.startsWith("claude-") ? "claude" : id);
  let failed = $state("");
  const native = $derived(installed[id] && failed !== id);
  const logo = $derived(native ? installed[id] : logos.get(id));
  const side = $derived(size === "tile" ? 32 : size);
  // 保留图标自带留白，按实际墨迹面积补偿。使用整数像素，避免小尺寸二次缩放。
  const glyph = $derived.by(() => {
    const px = size === "tile" ? 21 : size;
    if (id === "cursor" || id === "pi-desktop" || id === "codex") return Math.round(px * 1.14);
    if (id === "pi") return Math.round(px * .84);
    return px;
  });
</script>

<span class="mark" class:tile={size === "tile"} style:--side={side + "px"} data-agent={id} aria-hidden="true">
  {#if logo}
    <img src={logo} alt="" width={glyph} height={glyph} draggable="false" class:native
      onerror={() => { if (native) failed = id; }}
      class:light={id === "pi" || id === "mimocode"}
      class:dark={id === "copilot" || id === "t3"} />
  {:else if provider === "claude" || provider === "codex" || provider === "gemini" || provider === "kimi" || provider === "cursor"}
    <ProviderLogo kind={provider} size={glyph} />
  {:else}
    <Icon name="agents" size={glyph} />
  {/if}
</span>

<style>
  .mark {
    display: inline-grid;
    grid-template: 100% / 100%;
    place-items: center;
    flex: none;
    width: var(--side);
    height: var(--side);
    line-height: 0;
    color: var(--agent-color, var(--tide));
    pointer-events: none;
  }
  .tile {
    border-radius: 9px;
    background: color-mix(in srgb, currentColor 7%, var(--tide-panel));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, currentColor 12%, transparent);
  }
  img { display: block; object-fit: contain; }
  img.native { border-radius: 22%; }
  :global([data-theme="light"]) .light,
  :global([data-theme="dark"]) .dark { filter: invert(1); }
  :global([data-theme="light"]) [data-agent="qoder-cn"] img { filter: brightness(.7); }
  :global([data-theme="dark"]) [data-agent="dsh"] img:not(.native) { filter: brightness(1.35); }
</style>
