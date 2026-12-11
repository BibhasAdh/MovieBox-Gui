<script lang="ts">
  import { onMount } from "svelte";
  import { api, poster, type Channel, type LiveSchedule } from "../lib/api";
  import { clock, joinLive, sharedNow } from "../lib/live";

  import Icon from "../lib/Icon.svelte";

  let schedule = $state.raw<LiveSchedule | null>(null);
  let liveError = $state("");
  let joining = $state(false);
  // Ticks once a second so the progress bar and countdowns move.
  let now = $state(Math.floor(Date.now() / 1000));

  const shared = $derived(schedule ? now + schedule.skew_secs : now);
  const onAir = $derived(schedule?.slots[0]);
  const isLive = $derived(!!onAir && onAir.start <= shared && shared < onAir.end);
  const later = $derived(schedule?.slots.slice(1) ?? []);
  const at = (unix: number) => new Date(unix * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

  let refreshing = false;
  async function loadSchedule() {
    if (refreshing) return;
    refreshing = true;
    try {
      schedule = await api.liveSchedule(6);
      liveError = "";
    } catch (e) {
      liveError = String(e);
    } finally {
      refreshing = false;
    }
  }

  async function join() {
    joining = true;
    liveError = "";
    try {
      await joinLive();
    } catch (e) {
      liveError = String(e);
    }
    joining = false;
  }

  // Refresh when the movie on air has ended, and now and then to pick up a new pool.
  $effect(() => {
    if (schedule && onAir && shared >= onAir.end) loadSchedule();
  });

  let playlists = $state<string[]>([]);
  let channels = $state.raw<Channel[]>([]);
  let source = $state("");
  let filter = $state("");
  let loading = $state(false);
  let error = $state("");

  const matches = $derived(
    channels.filter((c) => `${c.name} ${c.group}`.toLowerCase().includes(filter.toLowerCase())),
  );

  async function load() {
    loading = true;
    error = "";
    const found = await api.channels();
    channels = found.channels;
    if (found.failed) error = `${found.failed} playlist(s) could not be loaded.`;
    loading = false;
  }

  async function save(next: string[]) {
    await api.savePlaylists(next);
    playlists = next;
    await load();
  }

  function add(event: Event) {
    event.preventDefault();
    const value = source.trim();
    if (!value || playlists.includes(value)) return;
    source = "";
    save([...playlists, value]).catch((e) => (error = String(e)));
  }

  async function play(channel: Channel) {
    error = "";
    try {
      await api.play({
        source: {
          provider: "moviebox",
          url: channel.stream_url,
          headers: [],
          subtitle: null,
          source_label: channel.name,
          max_height: null,
        },
        title: channel.name,
        subtitle_url: null,
        details: null,
        season: 0,
        episode: 0,
        stream_filename: null,
      });
    } catch (e) {
      error = String(e);
    }
  }

  onMount(() => {
    const tick = setInterval(() => (now = Math.floor(Date.now() / 1000)), 1000);
    const refresh = setInterval(loadSchedule, 5 * 60 * 1000);
    loadSchedule();
    (async () => {
      playlists = await api.playlists();
      await load();
    })();
    return () => {
      clearInterval(tick);
      clearInterval(refresh);
    };
  });
</script>

<section class="live">
  <div class="row">
    <h2 class="grow">Live Movies</h2>
    {#if schedule?.from_cache}<span class="muted">Offline schedule</span>{/if}
  </div>

  {#if onAir}
    <div class="onair">
      {#if onAir.movie.poster_url}
        <img src={poster(onAir.movie.poster_url, 200)} alt="" />
      {/if}
      <div class="grow info">
        <span class="tag" class:soon={!isLive}>{isLive ? "On air" : "Up next"}</span>
        <div class="name truncate">{onAir.movie.title}{onAir.movie.year ? ` (${onAir.movie.year})` : ""}</div>
        {#if isLive}
          <div class="progress" style:--played="{Math.min(100, ((shared - onAir.start) / (onAir.end - onAir.start)) * 100)}%"></div>
          <div class="muted">{clock(shared - onAir.start)} / {clock(onAir.end - onAir.start)}</div>
        {:else}
          <div class="muted">Starts in {clock(onAir.start - shared)} at {at(onAir.start)}</div>
        {/if}
      </div>
      <button class="primary" disabled={joining} onclick={join}>
        <Icon name="play" size={14} filled />{joining ? "Starting…" : isLive ? "Join live" : "Watch when it starts"}
      </button>
    </div>

    {#if later.length}
      <div class="list">
        {#each later as slot}
          <div class="item">
            <span class="when muted">{at(slot.start)}</span>
            <div class="grow truncate">{slot.movie.title}{slot.movie.year ? ` (${slot.movie.year})` : ""}</div>
            <span class="muted">{clock(slot.movie.runtime_secs)}</span>
          </div>
        {/each}
      </div>
    {/if}
  {:else if !liveError}
    <p class="muted">Loading the schedule…</p>
  {/if}
  {#if liveError}<p class="error">{liveError}</p>{/if}
</section>

<h2 class="playlists">Playlists</h2>
<form class="row" onsubmit={add}>
  <input class="grow" placeholder="Add an M3U playlist URL or file path" bind:value={source} />
  <button class="primary" disabled={!source.trim()}>Add</button>
</form>

<div class="list">
  {#each playlists as p}
    <div class="item">
      <div class="grow truncate muted" title={p}>{p}</div>
      <button class="ghost icon" title="Remove playlist" aria-label="Remove playlist" onclick={() => save(playlists.filter((x) => x !== p))}>
        <Icon name="close" />
      </button>
    </div>
  {/each}
</div>

{#if error}<p class="error">{error}</p>{/if}
{#if loading}<p class="muted">Loading channels…</p>{/if}

{#if channels.length}
  <div class="row">
    <h2 class="grow">{matches.length} channels</h2>
    <input class="filter" placeholder="Filter channels" bind:value={filter} />
  </div>
  <div class="list">
    {#each matches.slice(0, 300) as channel}
      <div class="item">
        <div class="grow truncate">{channel.name} <span class="muted">{channel.group}</span></div>
        <button class="icon" title="Play" aria-label="Play {channel.name}" onclick={() => play(channel)}>
          <Icon name="play" size={14} filled />
        </button>
      </div>
    {/each}
  </div>
{:else if !loading && !playlists.length}
  <p class="empty">Add a playlist to start watching.</p>
{/if}

<style>
  h2 { margin: 0; }
  .row { margin-top: 12px; }
  form.row { margin-top: 0; }
  .filter { width: 240px; }
  .live { margin-bottom: 28px; }
  .playlists { margin-bottom: 4px; }
  .onair {
    display: flex; align-items: center; gap: 16px; margin-top: 12px; padding: 14px;
    background: var(--panel, #ffffff0a); border: 1px solid var(--line); border-radius: 16px;
  }
  .onair img { width: 64px; aspect-ratio: 2 / 3; object-fit: cover; border-radius: 8px; flex: none; }
  .info { min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .name { font: 700 18px var(--display); }
  .tag { align-self: flex-start; font-size: 11px; font-weight: 800; letter-spacing: 0.04em; text-transform: uppercase; padding: 2px 8px; border-radius: 999px; background: #e5484d; color: #fff; }
  .tag.soon { background: var(--line); color: var(--muted); }
  .progress { height: 4px; border-radius: 4px; background: linear-gradient(to right, #fff var(--played), #ffffff2e var(--played)); }
  .when { width: 72px; flex: none; font-variant-numeric: tabular-nums; }
</style>
