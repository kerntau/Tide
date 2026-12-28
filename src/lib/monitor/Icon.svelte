<script lang="ts" module>
  const paths = {
    chat: "M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-8l-6 4v-4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM8 9h8M8 13h5",
    filters: "M3 7h3m4 0h11M3 17h11m4 0h3M10 7a2 2 0 1 0-4 0 2 2 0 1 0 4 0M18 17a2 2 0 1 0-4 0 2 2 0 1 0 4 0",
    columns: "M3 4h18v16H3zM9 4v16m6-16v16",
    down: "m6 9 6 6 6-6", left: "m15 6-6 6 6 6",
    coins: "M3 7a8 4 0 1 0 16 0 8 4 0 1 0-16 0M3 7v10c0 5 16 5 16 0V7M3 12c0 5 16 5 16 0",
    tray: "M4 15v5h16v-5M12 3v12m-5-5 5 5 5-5",
    home: "M3 4h7v7H3zM14 4h7v4h-7zM3 15h7v5H3zM14 12h7v8h-7z",
    logs: "M5 3h14v18H5zM9 8h6M9 12h6M9 16h3",
    models: "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
    agents: "M5 6h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM12 6V2H9M8 11v3m8-3v3M1 12v3m22-3v3",
    close: "m6 6 12 12M18 6 6 18", right: "m9 6 6 6-6 6",
    refresh: "M20 10a8 8 0 0 0-14-3L3 10M3 4v6h6M4 14a8 8 0 0 0 14 3l3-3m0 6v-6h-6",
    languages: "M8.25 2.25v3M2.25 5.25h12M12 5.25c-1.25 5-4.65 8.8-9.75 11.25M4.5 8.25a16 16 0 0 0 6.5 6.1M12 21.75l4.875-12 4.875 12M13.875 17.25h6",
    search: "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0zm-2 5L21 21",
    activity: "M2 12h5l3-9 4 18 3-9h5", bolt: "M13 2 4 14h7l-1 8 10-13h-8z",
    moon: "M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z", sun: "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
    check: "m4 12 5 5L20 6",
    calendar: "M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM8 3v4m8-4v4M3 10h18M8 14h2m4 0h2m-8 3h2",
    clock: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2",
    arrow: "M4 12h16m-6-6 6 6-6 6",
  };
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = 18 }: { name: IconName; size?: number; } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={paths[name]} />
</svg>
