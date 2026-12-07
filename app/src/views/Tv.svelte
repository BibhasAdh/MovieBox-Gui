<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Channel } from "../lib/api";

  import Icon from "../lib/Icon.svelte";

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

  onMount(async () => {
    playlists = await api.playlists();
    await load();
  });
</script>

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
</style>
