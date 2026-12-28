<script lang="ts" module>
  const paths = {
    chat: "M5 4h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-8l-6 4v-4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM8 9h8M8 13h5",
    filters: "M3 7h3m4 0h11M3 17h11m4 0h3M10 7a2 2 0 1 0-4 0 2 2 0 1 0 4 0M18 17a2 2 0 1 0-4 0 2 2 0 1 0 4 0",
    columns: "M3 4h18v16H3zM9 4v16m6-16v16",
    pause: "M8 5v14M16 5v14", play: "M6 4v16l14-8z",
    down: "m6 9 6 6 6-6", left: "m15 6-6 6 6 6",
    coins: "M3 7a8 4 0 1 0 16 0 8 4 0 1 0-16 0M3 7v10c0 5 16 5 16 0V7M3 12c0 5 16 5 16 0",
    tray: "M4 15v5h16v-5M12 3v12m-5-5 5 5 5-5",
    home: "M3 4h7v7H3zM14 4h7v4h-7zM3 15h7v5H3zM14 12h7v8h-7z",
    logs: "M5 3h14v18H5zM9 8h6M9 12h6M9 16h3",
    providers: "M12 2 3 7v10l9 5 9-5V7zM3 7l9 5 9-5M12 12v10M7.5 4.5l9 5",
    models: "m12 3 10 5-10 5L2 8zM2 12l10 5 10-5M2 16l10 5 10-5",
    agents: "M5 6h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2zM12 6V2H9M8 11v3m8-3v3M1 12v3m22-3v3",
    skills: "m10 3 2.4 6.6L19 12l-6.6 2.4L10 21l-2.4-6.6L1 12l6.6-2.4zM19 2v6m-3-3h6M20 17v4m-2-2h4",
    mcp: "M8 3v5m8-5v5M5 8h14v3a7 7 0 0 1-14 0zM12 18v4",
    settings: "M9.6 3 10 2h4l.7 2.5 2 .9 2.5-1.2 2.1 3.5-1.9 1.9.1 2.4 2.2 1.7-1.5 3.7-2.8-.5-1.8 1.6-.1 2.6-4 .8-1.1-2.4-2.3-.7-2.2 1.4-2.9-3 1.4-2.4-.6-2.3L1.5 11l.9-4 2.7.1 1.7-2 2.1.4zM15.6 12a3.6 3.6 0 1 1-7.2 0 3.6 3.6 0 1 1 7.2 0",
    copy: "M9 8h10a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2zM3 15V5a2 2 0 0 1 2-2h10",
    plus: "M5 12h14M12 5v14", close: "m6 6 12 12M18 6 6 18", right: "m9 6 6 6-6 6",
    refresh: "M20 10a8 8 0 0 0-14-3L3 10M3 4v6h6M4 14a8 8 0 0 0 14 3l3-3m0 6v-6h-6",
    globe: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM2 12h20M12 2c5.5 5 5.5 15 0 20C6.5 17 6.5 7 12 2Z",
    search: "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0zm-2 5L21 21",
    activity: "M2 12h5l3-9 4 18 3-9h5", bolt: "M13 2 4 14h7l-1 8 10-13h-8z",
    moon: "M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z", sun: "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
    check: "m4 12 5 5L20 6", terminal: "m5 6 6 6-6 6m8-1h6",
    server: "M3 4h18v6H3zM3 14h18v6H3zM7 7h.1M7 17h.1",
    key: "M14 14a6 6 0 1 0-4-4l-7 7v4h4v-3h3v-2zM16 8h.1",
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
