<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { api } from "./lib/api";
  import Icon from "./lib/Icon.svelte";

  interface Track { id: number; type: "video" | "audio" | "sub"; lang?: string; title?: string; selected: boolean }
  interface PlayerState {
    position: number;
    duration: number;
    buffered: number;
    paused: boolean;
    buffering: boolean;
    ended: boolean;
    volume: number;
    tracks: Track[] | null;
    error: string | null;
  }

  const window_ = getCurrentWindow();
  let player = $state.raw<PlayerState | null>(null);
  let visible = $state(true);
  let timer: ReturnType<typeof setTimeout>;

  const audio = $derived(player?.tracks?.filter((t) => t.type === "audio") ?? []);
  const subs = $derived(player?.tracks?.filter((t) => t.type === "sub") ?? []);

  function time(seconds: number) {
    const s = Math.floor(seconds);
    const mm = String(Math.floor(s / 60) % 60).padStart(2, "0");
    return `${Math.floor(s / 3600)}:${mm}:${String(s % 60).padStart(2, "0")}`;
  }

  function wake() {
    visible = true;
    clearTimeout(timer);
    timer = setTimeout(() => (visible = false), 3000);
  }

  const percent = (value: number) => (player?.duration ? Math.min(100, (value / player.duration) * 100) : 0);

  const fullscreen = async () => window_.setFullscreen(!(await window_.isFullscreen()));
  const label = (t: Track) => [t.lang, t.title].filter(Boolean).join(" - ") || `Track ${t.id}`;

  function key(event: KeyboardEvent) {
    if (event.target instanceof HTMLSelectElement) return;
    const actions: Record<string, () => unknown> = {
      " ": () => api.control("toggle_pause"),
      ArrowLeft: () => api.control("seek_by", -10),
      ArrowRight: () => api.control("seek_by", 10),
      ArrowUp: () => api.control("volume", Math.min(130, (player?.volume ?? 100) + 5)),
      ArrowDown: () => api.control("volume", Math.max(0, (player?.volume ?? 100) - 5)),
      m: () => api.control("toggle_mute"),
      f: fullscreen,
      Escape: () => window_.setFullscreen(false),
    };
    const action = actions[event.key];
    if (!action) return;
    event.preventDefault();
    wake();
    action();
  }

  onMount(() => {
    wake();
    const stop = window_.listen<PlayerState>("player-state", ({ payload }) => (player = payload));
    return () => void stop.then((off) => off());
  });
</script>

<svelte:window onkeydown={key} onmousemove={wake} />

<div class="stage" class:idle={!visible && !player?.paused}>
  <button class="video" aria-label="Play or pause" onclick={() => api.control("toggle_pause")} ondblclick={fullscreen}>
    {#if player?.error}
      <span class="badge error">{player.error}</span>
    {:else if !player || player.buffering || !player.duration}
      <span class="spinner" aria-label="Buffering"></span>
    {/if}
  </button>

  {#if player}
    <div class="controls">
      <input
        class="seek"
        type="range"
        aria-label="Seek"
        min="0"
        max={player.duration || 1}
        step="any"
        value={player.position}
        disabled={!player.duration}
        style:--played="{percent(player.position)}%"
        style:--buffered="{percent(player.buffered)}%"
        onchange={(e) => api.control("seek", Number(e.currentTarget.value))}
      />
      <div class="row">
        <button class="ghost icon" aria-label={player.paused || player.ended ? "Play" : "Pause"} onclick={() => api.control("toggle_pause")}>
          <Icon name={player.paused || player.ended ? "play" : "pause"} filled={player.paused || player.ended} />
        </button>
        <button class="ghost icon" title="Back 10 seconds" aria-label="Back 10 seconds" onclick={() => api.control("seek_by", -10)}>
          <Icon name="rewind" />
        </button>
        <button class="ghost icon" title="Forward 10 seconds" aria-label="Forward 10 seconds" onclick={() => api.control("seek_by", 10)}>
          <Icon name="forward" />
        </button>
        <button class="ghost icon" aria-label="Mute" onclick={() => api.control("toggle_mute")}>
          <Icon name={player.volume === 0 ? "muted" : "volume"} />
        </button>
        <input
          class="volume"
          type="range"
          aria-label="Volume"
          min="0"
          max="130"
          value={player.volume}
          oninput={(e) => api.control("volume", Number(e.currentTarget.value))}
        />
        <span class="time">{time(player.position)} <i>/ {time(player.duration)}</i></span>
        <span class="grow"></span>
        {#if audio.length > 1}
          <select aria-label="Audio track" onchange={(e) => api.control("audio", Number(e.currentTarget.value))}>
            {#each audio as t}<option value={t.id} selected={t.selected}>{label(t)}</option>{/each}
          </select>
        {/if}
        {#if subs.length}
          <select
            aria-label="Subtitle track"
            onchange={(e) => api.control("subtitle", e.currentTarget.value ? Number(e.currentTarget.value) : undefined)}
          >
            <option value="">No subtitles</option>
            {#each subs as t}<option value={t.id} selected={t.selected}>{label(t)}</option>{/each}
          </select>
        {/if}
        <button class="ghost icon" title="Fullscreen (F)" aria-label="Fullscreen" onclick={fullscreen}>
          <Icon name="fullscreen" />
        </button>
      </div>
    </div>
  {/if}
</div>

<style>
  .stage { position: fixed; inset: 0; display: flex; flex-direction: column; }
  .stage.idle, .stage.idle * { cursor: none; }
  .stage.idle .controls { opacity: 0; }
  .video, .video:hover:not(:disabled) { flex: 1; height: auto; background: transparent; border: 0; border-radius: 0; outline: 0; cursor: default; }
  .badge { background: #000c; padding: 10px 18px; border-radius: 10px; white-space: normal; }
  .spinner { width: 36px; height: 36px; border-radius: 50%; border: 3px solid #ffffff30; border-top-color: #fff; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { rotate: 360deg; } }
  .controls { position: absolute; left: 0; right: 0; bottom: 0; padding: 40px 16px 12px; background: linear-gradient(transparent, #000d); transition: opacity 0.25s; }
  .controls .row { gap: 4px; flex-wrap: nowrap; }
  .controls button.ghost { color: #fff; }
  .controls button.ghost:hover:not(:disabled) { background: #ffffff1f; }
  .controls select { background: #ffffff14; border: 0; max-width: 160px; }
  .seek {
    appearance: none; display: block; width: 100%; height: 4px; margin: 0 0 10px; border-radius: 4px;
    background: linear-gradient(to right, #fff var(--played), #ffffff66 var(--played), #ffffff66 var(--buffered), #ffffff2e var(--buffered));
  }
  .seek::-webkit-slider-thumb { appearance: none; width: 12px; height: 12px; border-radius: 50%; background: #fff; }
  .volume { width: 80px; flex: none; }
  .time { margin-left: 10px; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .time i { font-style: normal; color: #ffffff80; }
  @media (max-width: 640px) { .volume { display: none; } }
</style>
