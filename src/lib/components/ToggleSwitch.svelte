<script lang="ts">
  let { checked, label, disabled = false, onChange }: {
    checked: boolean;
    label: string;
    disabled?: boolean;
    onChange: (checked: boolean) => void;
  } = $props();
</script>

<button type="button" class="toggle" role="switch" aria-checked={checked} aria-label={label}
  {disabled} onclick={() => onChange(!checked)}></button>

<style>
  /* 开关图形保持紧凑，点击区域和同排按钮等高。 */
  .toggle {
    display: grid;
    place-items: center;
    width: 34px;
    height: var(--tool-height);
    border: 0;
    border-radius: var(--tide-control);
    background: transparent;
    cursor: var(--cursor-action);
  }
  .toggle::before, .toggle::after {
    content: "";
    grid-area: 1 / 1;
    border-radius: 12px;
    transition: transform var(--t-normal) var(--ease-out), background-color var(--t-fast), box-shadow var(--t-fast);
  }
  .toggle::before { width: 30px; height: 18px; background: light-dark(#929cab, #677281); }
  .toggle::after { width: 14px; height: 14px; background: white; box-shadow: 0 1px 3px #06102630; transform: translateX(-6px); }
  .toggle[aria-checked="true"]::before { background: light-dark(var(--tide), #3977ce); }
  .toggle[aria-checked="true"]::after { transform: translateX(6px); }
  .toggle:hover::before { box-shadow: 0 0 0 3px var(--surface-press); }
  @media (forced-colors: active) {
    .toggle::before { border: 1px solid ButtonText; }
    .toggle::after { background: ButtonText; }
    .toggle[aria-checked="true"]::before { background: Highlight; }
    .toggle[aria-checked="true"]::after { background: HighlightText; }
  }
</style>
