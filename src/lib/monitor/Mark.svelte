<script lang="ts" module>
  import antigravity from "../assets/agents/antigravity.svg";
  import claudeDesktop from "../assets/agents/claude-desktop.svg";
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
</script>

<script lang="ts">
  import ProviderLogo from "../components/ProviderLogo.svelte";
  import Icon from "./Icon.svelte";

  let { id, name }: { id: string; name: string } = $props();
  const provider = $derived(id.startsWith("claude-") ? "claude" : id);
  const logo = $derived(logos.get(id));
</script>

<span class="mark" data-agent={id} aria-hidden="true">
  {#if logo}
    <img src={logo} alt={name} draggable="false"
      class:light={id === "pi" || id === "mimocode"}
      class:dark={id === "copilot" || id === "t3"} />
  {:else if provider === "claude" || provider === "codex" || provider === "gemini" || provider === "kimi" || provider === "cursor"}
    <span data-provider={provider}><ProviderLogo kind={provider} size={30} /></span>
  {:else}
    <Icon name="agents" />
  {/if}
</span>

<style>
  .mark, [data-provider] { display: grid; place-items: center; }
  .mark { width: 36px; height: 36px; flex: none; }
  [data-provider] { color: var(--agent-color, var(--accent)); }
  img { width: min(100%, 30px); height: min(100%, 30px); object-fit: contain; }
  :global([data-theme="light"]) .light,
  :global([data-theme="dark"]) .dark { filter: invert(1); }
</style>
