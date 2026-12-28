<script lang="ts">
  import { priceBand } from "./requestLog";
  import type { RequestRow } from "./types";

  let { rate }: { rate?: RequestRow["rate"] | null } = $props();
</script>

<span class="price-tier" title={priceBand(rate)}>
  {#if rate}
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor"
      stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      {#if rate.service === "fast" || rate.service === "ultrafast" || rate.service === "priority"}
        <path d="M9 1 2.5 9H7L6 15l7.5-9H9z" />
      {:else if rate.tier === "peak"}
        <circle cx="8" cy="8" r="3.25" />
        <path d="M8 1v1M8 14v1M1 8h1M14 8h1M3 3l.8.8M12.2 12.2l.8.8M3 13l.8-.8M12.2 3.8l.8-.8" />
      {:else if rate.tier === "off_peak"}
        <path d="M13.9 9.9a6.3 6.3 0 0 1-7.8-7.8A6.2 6.2 0 1 0 13.9 9.9Z" />
      {:else if rate.threshold}
        <rect x="2.5" y="1.5" width="11" height="13" rx="2" />
        <path d={rate.tier === "long" ? "M5.5 5h5M5.5 8h5M5.5 11h5" : "M5.5 5h5M5.5 8h3"} />
      {:else}
        <path d="m8 2 6 3-6 3-6-3zM2 8l6 3 6-3M2 11l6 3 6-3" />
      {/if}
    </svg>
  {/if}
  <span>{priceBand(rate)}</span>
</span>

<style>
  .price-tier { display: inline-flex; align-items: center; gap: 4px; max-width: 100%; min-width: 0; vertical-align: middle; white-space: nowrap; }
  .price-tier span { overflow: hidden; text-overflow: ellipsis; }
  svg { flex: none; opacity: .8; }
</style>
