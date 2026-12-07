<script lang="ts" module>
  // Stroke icons on a 24px grid.
  const paths = {
    browse: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
    history: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 2",
    heart: "M12 20s-8-4.6-8-10.5A4.5 4.5 0 0 1 12 6.7a4.5 4.5 0 0 1 8 2.8C20 15.400 12 20 12 20z",
    download: "M12 4v11M7 11l5 5 5-5M5 20h14",
    tv: "M3 7h18v13H3zM8 3l4 4 4-4",
    addons: "M12 3l9 5-9 5-9-5zM3 13l9 5 9-5",
    settings: "M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4",
    party: "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM2 21a7 7 0 0 1 14 0M16 3.5a4 4 0 0 1 0 7.5M18 14.5a7 7 0 0 1 4 6.5",
    search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
    back: "M15 5l-7 7 7 7",
    play: "M7 4l13 8-13 8z",
    pause: "M8 5v14M16 5v14",
    close: "M6 6l12 12M18 6L6 18",
    refresh: "M20 12a8 8 0 1 1-2.3-5.6L20 9M20 4v5h-5",
    rewind: "M11 6l-7 6 7 6zM20 6l-7 6 7 6z",
    forward: "M13 6l7 6-7 6zM4 6l7 6-7 6z",
    volume: "M4 9h4l5-4v14l-5-4H4zM17 9a4 4 0 0 1 0 6",
    muted: "M4 9h4l5-4v14l-5-4H4zM17 9l5 6M22 9l-5 6",
    fullscreen: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
  };
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = 18, filled = false }: { name: IconName; size?: number; filled?: boolean } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={filled ? "currentColor" : "none"}
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>

<style>
  svg { flex: none; }
</style>
