<script lang="ts">
  import ToolbarChoice from "../components/ToolbarChoice.svelte";
  import { msg } from "../i18n/desktop.js";
  import { agentName, type AgentSnapshot } from "./types";

  let { id, agents, value = $bindable(), onchange }: {
    id: string;
    agents: AgentSnapshot[] | string[];
    value: string;
    onchange?: () => void;
  } = $props();

  const options = $derived([
    { id: "", label: msg("全部 Agent") },
    ...agents.map(agent => typeof agent === "string"
      ? { id: agent, label: agentName(agent) }
      : { id: agent.id, label: agent.name }),
  ]);
</script>

<ToolbarChoice {id} filter="agent" title={msg("筛选 Agent")} {value} {options}
  onSelect={next => { value = next; onchange?.(); }} />
