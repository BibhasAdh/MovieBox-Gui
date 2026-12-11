<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { api } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import { clock, joinLive, sharedNow } from "./lib/live";

  interface Track { id: number; type: "video" | "audio" | "sub"; lang?: string; title?: string; selected: boolean }
  interface PlayerState {
    live: { start: number; skew: number } | null;
    title: string;
    height: number;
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
  let menu = $state<"subs" | "audio" | null>(null);
  let timer: ReturnType<typeof setTimeout>;

  const audio = $derived(player?.tracks?.filter((t) => t.type === "audio") ?? []);
  const subs = $derived(player?.tracks?.filter((t) => t.type === "sub") ?? []);

  function time(seconds: number) {
    const s = Math.floor(seconds);
    const hours = Math.floor(s / 3600);
    const minutes = Math.floor(s / 60) % 60;
    const tail = String(s % 60).padStart(2, "0");
    return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${tail}` : `${minutes}:${tail}`;
  }

  function wake() {
    visible = true;
    clearTimeout(timer);
    timer = setTimeout(() => (visible = false), 3000);
  }

  // Scheduled showings follow the shared clock rather than a seek bar.
  const live = $derived(player?.live ?? null);
  // Seconds the viewer is behind the schedule. Negative means ahead of it.
  const behind = $derived.by(() => {
    if (!live || !player?.duration) return 0;
    return sharedNow(live.skew) - live.start - player.position;
  });
  const atLive = $derived(Math.abs(behind) <= 10);
  let caughtUp = "";
  // The showing we already moved on from, so a late "ended" event cannot advance twice.
  let advancedFrom = "";
  let advanceError = $state("");

  const goLive = () => {
    if (!live || !player?.duration) return;
    const target = sharedNow(live.skew) - live.start;
    api.control("seek", Math.min(Math.max(0, target), Math.max(0, player.duration - 1)));
    api.control("resume");
  };

  async function advance(from: string) {
    if (advancedFrom === from) return;
    advancedFrom = from;
    advanceError = "";
    try {
      await joinLive();
    } catch (e) {
      advanceError = String(e);
    }
  }

  function retry() {
    advancedFrom = "";
    advanceError = "";
  }

  $effect(() => {
    if (!live || !player) return;
    // Loading a stream takes a few seconds, so land on the right spot once it is open.
    const showing = String(live.start);
    if (caughtUp !== showing && player.duration > 0 && player.position > 0) {
      caughtUp = showing;
      if (Math.abs(behind) > 4) goLive();
    }
    if (player.ended) advance(showing);
  });

  const percent = (value: number) => (player?.duration ? Math.min(100, (value / player.duration) * 100) : 0);

  const fullscreen = async () => window_.setFullscreen(!(await window_.isFullscreen()));
  // Cropped widescreen video is shorter than its class, hence the margins.
  const quality = $derived.by(() => {
    const h = player?.height ?? 0;
    return !h ? "" : h > 1440 ? "4K" : h > 1080 ? "2K" : h > 720 ? "HD" : `${h}p`;
  });

  function pick(action: "audio" | "subtitle", id?: number) {
    menu = null;
    api.control(action, id);
  }

  const label = (t: Track) => [t.lang, t.title].filter(Boolean).join(" - ") || `Track ${t.id}`;

  function key(event: KeyboardEvent) {
    if (event.target instanceof HTMLSelectElement) return;
    const actions: Record<string, () => unknown> = {
      " ": () => api.control("toggle_pause"),
      ArrowLeft: () => !live && api.control("seek_by", -10),
      ArrowRight: () => !live && api.control("seek_by", 10),
      ArrowUp: () => api.control("volume", Math.min(130, (player?.volume ?? 100) + 5)),
      ArrowDown: () => api.control("volume", Math.max(0, (player?.volume ?? 100) - 5)),
      m: () => api.control("toggle_mute"),
      f: fullscreen,
      Escape: () => (menu ? (menu = null) : window_.setFullscreen(false)),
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

<div class="stage" class:idle={!visible && !player?.paused && !menu}>
  <button
    class="video"
    aria-label="Play or pause"
    onclick={() => (menu ? (menu = null) : api.control("toggle_pause"))}
    ondblclick={fullscreen}
  >
    {#if advanceError}
      <span class="badge error">
        {advanceError}
        <span role="button" tabindex="0" class="retry" onclick={(e) => { e.stopPropagation(); retry(); }} onkeydown={(e) => { if (e.key === "Enter") { e.stopPropagation(); retry(); } }}>Try again</span>
      </span>
    {:else if player?.error}
      <span class="badge error">{player.error}</span>
    {:else if !player || player.buffering || !player.duration}
      <span class="spinner" aria-label="Buffering"></span>
    {/if}
  </button>

  {#if player}
    <div class="crumbs fade">
      <button class="ghost" title="Close the player" onclick={() => window_.close()}><Icon name="home" size={16} />Home</button>
      <Icon name="next" size={12} />
      <span class="truncate">{player.title}</span>
    </div>

    <div class="controls fade">
      <div class="title truncate">{player.title}</div>
      <div class="timeline">
        <input
          class="seek"
          type="range"
          aria-label="Seek"
          min="0"
          max={player.duration || 1}
          step="any"
          value={player.position}
          disabled={!player.duration || !!live}
          style:--played="{percent(player.position)}%"
          style:--buffered="{percent(player.buffered)}%"
          onchange={(e) => api.control("seek", Number(e.currentTarget.value))}
        />
        <span class="time">{time(player.position)} / {time(player.duration)}</span>
      </div>
      <div class="bar">
        <button class="primary play" aria-label={player.paused || player.ended ? "Play" : "Pause"} onclick={() => api.control("toggle_pause")}>
          <Icon name={player.paused || player.ended ? "play" : "pause"} size={22} filled={player.paused || player.ended} />
        </button>
        {#if live}
          {#if atLive}
            <span class="onair" title="You are watching live">LIVE</span>
          {:else}
            <button class="jump" onclick={goLive}>
              {behind > 0 ? `${clock(behind)} behind` : `${clock(-behind)} ahead`} · Jump to live
            </button>
          {/if}
        {:else}
          <button class="ghost icon skip" title="Back 10 seconds" aria-label="Back 10 seconds" onclick={() => api.control("seek_by", -10)}>
            <Icon name="skipBack" size={28} /><small>10</small>
          </button>
          <button class="ghost icon skip" title="Forward 10 seconds" aria-label="Forward 10 seconds" onclick={() => api.control("seek_by", 10)}>
            <Icon name="skipForward" size={28} /><small>10</small>
          </button>
        {/if}
        <button class="ghost icon" title="Mute (M)" aria-label="Mute" onclick={() => api.control("toggle_mute")}>
          <Icon name={player.volume === 0 ? "muted" : "volume"} size={24} />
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
        <span class="grow"></span>

        {#if subs.length}
          <button class="ghost icon" title="Subtitles" aria-label="Subtitles" aria-expanded={menu === "subs"} onclick={() => (menu = menu === "subs" ? null : "subs")}>
            <Icon name="captions" size={24} />
          </button>
        {/if}
        {#if quality}<span class="quality">{quality}</span>{/if}
        {#if audio.length > 1}
          <button class="ghost icon" title="Audio track" aria-label="Audio track" aria-expanded={menu === "audio"} onclick={() => (menu = menu === "audio" ? null : "audio")}>
            <Icon name="settings" size={22} />
          </button>
        {/if}
        <span class="divider"></span>
        <button class="ghost icon" title="Fullscreen (F)" aria-label="Fullscreen" onclick={fullscreen}>
          <Icon name="fullscreen" size={24} />
        </button>

        {#if menu}
          <div class="menu">
            {#if menu === "subs"}
              <button class="ghost" class:on={!subs.some((t) => t.selected)} onclick={() => pick("subtitle")}>Off</button>
              {#each subs as t}<button class="ghost" class:on={t.selected} onclick={() => pick("subtitle", t.id)}>{label(t)}</button>{/each}
            {:else}
              {#each audio as t}<button class="ghost" class:on={t.selected} onclick={() => pick("audio", t.id)}>{label(t)}</button>{/each}
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .stage { position: fixed; inset: 0; display: flex; flex-direction: column; }
  .stage.idle, .stage.idle * { cursor: none; }
  .stage.idle .fade { opacity: 0; pointer-events: none; }
  .fade { transition: opacity 0.25s; }
  .video, .video:hover:not(:disabled) { flex: 1; height: auto; background: transparent; border: 0; border-radius: 0; outline: 0; cursor: default; }
  .badge { background: #000c; padding: 10px 18px; border-radius: 12px; white-space: normal; }
  .spinner { width: 40px; height: 40px; border-radius: 50%; border: 3px solid #ffffff30; border-top-color: #fff; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { rotate: 360deg; } }

  .crumbs {
    position: absolute; top: 16px; left: 16px; max-width: calc(100% - 32px); height: 46px; padding: 0 18px 0 4px;
    display: flex; align-items: center; gap: 8px; font-weight: 600; color: var(--muted);
    background: #0a0909b0; border: 1px solid var(--line); border-radius: 999px;
  }
  .crumbs button { height: 36px; padding: 0 12px; }
  .crumbs span { color: #fff; }

  .controls { position: absolute; left: 0; right: 0; bottom: 0; padding: 80px 32px 20px; background: linear-gradient(transparent, #000a 40%, #000e); }
  .title { font: 700 19px var(--display); margin-bottom: 14px; }
  .timeline { display: flex; align-items: center; gap: 18px; }
  .seek {
    appearance: none; flex: 1; min-width: 0; height: 5px; margin: 0; border-radius: 5px;
    background: linear-gradient(to right, #fff var(--played), #ffffff66 var(--played), #ffffff66 var(--buffered), #ffffff2e var(--buffered));
  }
  .seek::-webkit-slider-thumb { appearance: none; width: 13px; height: 13px; border-radius: 50%; background: #fff; }
  .time { font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap; color: #ffffffd0; }
  .bar { position: relative; display: flex; align-items: center; gap: 12px; margin-top: 18px; }
  .bar button.ghost { color: #fff; width: 44px; height: 44px; }
  .bar button.ghost:hover:not(:disabled) { background: #ffffff1f; }
  .play { width: 56px; height: 56px; padding: 0; flex: none; margin-right: 6px; }
  .skip { position: relative; }
  .skip small { position: absolute; top: 50%; left: 50%; translate: -50% -45%; font-size: 9px; font-weight: 800; }
  .volume { width: 90px; flex: none; }
  .onair { font-size: 12px; font-weight: 800; letter-spacing: 0.06em; padding: 5px 10px; border-radius: 999px; background: #e5484d; color: #fff; }
  .jump { height: 36px; padding: 0 14px; font-weight: 700; border-radius: 999px; background: #e5484d; color: #fff; border: 0; white-space: nowrap; }
  .retry { margin-left: 10px; text-decoration: underline; cursor: pointer; }
  .quality { font-size: 11px; font-weight: 800; padding: 3px 7px; border-radius: 4px; background: var(--star); color: #3a2c00; box-shadow: 0 0 14px #f5c51870; }
  .divider { width: 1px; height: 28px; background: var(--line); }
  .menu {
    position: absolute; right: 0; bottom: calc(100% + 12px); min-width: 200px; max-height: 45vh; overflow-y: auto; padding: 6px;
    display: flex; flex-direction: column; background: #1d1c1cf5; border: 1px solid var(--line); border-radius: 16px;
  }
  .bar .menu button.ghost { width: auto; height: 36px; flex: none; justify-content: flex-start; }
  .bar .menu button.ghost.on { background: #fff; color: #000; }
  @media (max-width: 700px) { .volume { display: none; } .controls { padding-left: 16px; padding-right: 16px; } }
</style>
