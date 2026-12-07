<script lang="ts">
  import { onMount } from "svelte";
  import { api, poster, type Details, type Release, type Source, type Subtitle, type Target } from "../lib/api";

  import Icon from "../lib/Icon.svelte";

  let { target, back }: { target: Target; back: () => void } = $props();

  let details = $state.raw<Details | null>(null);
  let subjectId = $state("");
  let season = $state(0);
  let episode = $state(0);
  let releases = $state.raw<Release[]>([]);
  let loading = $state(false);
  let error = $state("");
  let notice = $state("");
  let favorite = $state(false);
  let picker = $state.raw<{ release: Release; source: Source; subtitles: Subtitle[]; download: boolean } | null>(null);
  let busy = $state(false);
  let request = 0;

  const isSeries = $derived(details?.media_type === "series");
  const episodes = $derived(details?.seasons.find((s) => s.number === season)?.episodes ?? []);
  const heading = $derived(
    !details ? "" : isSeries ? `${details.title} - S${pad(season)}E${pad(episode)}` : details.title,
  );

  function pad(n: number) {
    return String(n).padStart(2, "0");
  }

  const siblingIds = () => [...new Set([details!.id.value, ...details!.dubs.map((d) => d.subject_id)])].filter(Boolean);

  async function loadStreams(forceRefresh = false) {
    const id = ++request;
    loading = true;
    error = "";
    notice = "";
    releases = [];
    try {
      const found = await api.streams({
        provider: target.provider,
        subjectId,
        season,
        episode,
        isSeries,
        forceRefresh,
      });
      if (id !== request) return;
      releases = found.releases;
      if (found.blocked_addons.length) {
        notice = `Torrent streams from ${found.blocked_addons.join(", ")} were skipped. Only HTTP is supported.`;
      }
    } catch (e) {
      if (id === request) error = String(e);
    }
    if (id === request) loading = false;
  }

  function selectSeason(number: number) {
    season = number;
    episode = details!.seasons.find((s) => s.number === number)?.episodes[0]?.number ?? 1;
    loadStreams();
  }

  async function choose(release: Release, download: boolean) {
    busy = true;
    error = "";
    notice = download ? "Preparing download…" : "Preparing playback…";
    try {
      const prepared = await api.prepare({
        release,
        siblings: releases,
        subjectId,
        siblingIds: siblingIds(),
        season,
        episode,
      });
      const choice = { release, download, ...prepared };
      notice = "";
      if (prepared.subtitles.length) picker = choice;
      else await finish(choice, null);
    } catch (e) {
      notice = "";
      error = String(e);
    }
    busy = false;
  }

  async function finish(choice: NonNullable<typeof picker>, subtitle: Subtitle | null) {
    picker = null;
    error = "";
    try {
      if (choice.download) {
        await api.download({
          release: choice.release,
          title: details!.title,
          is_series: isSeries,
          season,
          episode,
          subtitle_url: subtitle?.url ?? null,
          subtitle_language: subtitle?.name ?? null,
        });
        notice = "Added to downloads.";
      } else {
        await api.play({
          source: choice.source,
          title: heading,
          subtitle_url: subtitle?.url ?? null,
          details,
          season,
          episode,
          stream_filename: choice.release.filename,
        });
      }
    } catch (e) {
      error = String(e);
    }
  }

  onMount(async () => {
    loading = true;
    try {
      const found = await api.details(target.provider, target.id);
      details = found;
      subjectId = target.id;
      favorite = (await api.favorites()).some(
        (f) => f.provider === target.provider && f.subject_id === found.id.value,
      );
      if (found.media_type === "series") {
        season = target.season || found.seasons[0]?.number || 1;
        episode = target.episode || found.seasons.find((s) => s.number === season)?.episodes[0]?.number || 1;
      }
      await loadStreams();
    } catch (e) {
      error = String(e);
      loading = false;
    }
  });
</script>

<div class="hero">
  {#if details?.poster_url}<div class="backdrop" style:background-image="url({poster(details.poster_url)})"></div>{/if}
  <button class="ghost back" onclick={back}><Icon name="back" />Back</button>
  {#if details}
    <div class="header">
      {#if details.poster_url}<img src={poster(details.poster_url)} alt="" />{/if}
      <div class="grow">
        <h1>{details.title}</h1>
        <p class="meta">
          {[details.year, details.duration, details.imdb_rating && `★ ${details.imdb_rating}`, details.genres.join(", ")]
            .filter(Boolean)
            .join("  ·  ")}
        </p>
        {#if details.description}<p class="about">{details.description}</p>{/if}
        {#if details.stars}<p class="muted cast">{details.stars}</p>{/if}
        <div class="row">
          <button class="primary" disabled={busy || !releases.length} onclick={() => choose(releases[0], false)}>
            <Icon name="play" size={14} filled />Play
          </button>
          <button onclick={async () => (favorite = await api.toggleFavorite(target.provider, details!))}>
            <Icon name="heart" filled={favorite} />{favorite ? "Favorited" : "Favorite"}
          </button>
          {#if details.dubs.length}
            <select aria-label="Audio version" bind:value={subjectId} onchange={() => loadStreams()}>
              {#if !details.dubs.some((d) => d.subject_id === target.id)}<option value={target.id}>Original</option>{/if}
              {#each details.dubs as dub}<option value={dub.subject_id}>{dub.label || dub.language}</option>{/each}
            </select>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

<div class="body">
  {#if isSeries && details}
    <h2>Episodes</h2>
    <div class="row">
      <select aria-label="Season" value={season} onchange={(e) => selectSeason(Number(e.currentTarget.value))}>
        {#each details.seasons as s}<option value={s.number}>Season {s.number}</option>{/each}
      </select>
      {#each episodes as e}
        <button
          class="chip episode"
          class:active={e.number === episode}
          title={e.title}
          onclick={() => { episode = e.number; loadStreams(); }}
        >
          {e.number}
        </button>
      {/each}
    </div>
  {/if}

  {#if error}<p class="error">{error}</p>{/if}
  {#if notice}<p class="muted">{notice}</p>{/if}

  {#if details}
    <div class="row heading">
      <h2 class="grow">Sources</h2>
      {#if !loading}
        <button class="ghost icon" title="Refresh sources" aria-label="Refresh sources" onclick={() => loadStreams(true)}>
          <Icon name="refresh" size={16} />
        </button>
      {/if}
    </div>
  {/if}

  <div class="list">
    {#each releases as release}
      <div class="item">
        <span class="quality">{release.quality ?? "—"}</span>
        <div class="grow">
          <div class="truncate" title={release.filename}>{release.filename}</div>
          <div class="muted small">
            {[
              release.codec,
              release.language,
              release.size_bytes && `${(release.size_bytes / 1024 ** 3).toFixed(2)} GB`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </div>
        </div>
        <button class="ghost icon" title="Download" aria-label="Download" disabled={busy} onclick={() => choose(release, true)}>
          <Icon name="download" />
        </button>
        <button class="icon" title="Play" aria-label="Play" disabled={busy} onclick={() => choose(release, false)}>
          <Icon name="play" size={14} filled />
        </button>
      </div>
    {/each}
  </div>

  {#if loading}
    <p class="muted">Loading…</p>
  {:else if details && !releases.length && !error}
    <p class="empty">No streams found.</p>
  {/if}
</div>

{#if picker}
  <div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && (picker = null)}>
    <div class="dialog" role="dialog" aria-label="Choose subtitles">
      <div class="row">
        <strong class="grow">Subtitles</strong>
        <button class="ghost icon" aria-label="Cancel" onclick={() => (picker = null)}><Icon name="close" /></button>
      </div>
      <div class="options">
        <button class="ghost" onclick={() => finish(picker!, null)}>No subtitles</button>
        {#each picker.subtitles as s}<button class="ghost" onclick={() => finish(picker!, s)}>{s.name}</button>{/each}
      </div>
    </div>
  </div>
{/if}

<svelte:window onkeydown={(e) => e.key === "Escape" && (picker = null)} />

<style>
  .hero { position: relative; overflow: hidden; padding: 20px 32px 28px; min-height: 80px; }
  .backdrop { position: absolute; inset: -40px; background: center / cover; filter: blur(48px) saturate(1.3); opacity: 0.3; }
  .hero::after { content: ""; position: absolute; inset: 40% 0 0; background: linear-gradient(transparent, var(--bg)); }
  .back, .header { position: relative; z-index: 1; }
  .back { margin-left: -10px; }
  .header { display: flex; gap: 28px; margin-top: 16px; }
  .header img { width: 200px; aspect-ratio: 2 / 3; object-fit: cover; align-self: flex-start; border-radius: 12px; box-shadow: 0 20px 50px #0008; }
  h1 { font-size: 30px; line-height: 1.2; margin: 0 0 8px; }
  .meta { margin: 0; color: #fffa; }
  .about { max-width: 68ch; user-select: text; display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .cast { max-width: 68ch; font-size: 13px; }
  .header .row { margin-top: 20px; }
  .body { padding: 0 32px 48px; }
  .episode { min-width: 40px; padding: 0 10px; }
  .heading { margin-top: 28px; }
  .heading h2 { margin: 0; }
  .quality { flex: none; min-width: 58px; text-align: center; font-size: 12px; font-weight: 600; padding: 3px 8px; border-radius: 6px; background: var(--raised); }
  .small { font-size: 12px; }
  .overlay { position: fixed; z-index: 10; inset: 0; display: grid; place-items: center; background: #000a; backdrop-filter: blur(4px); }
  .dialog { width: min(360px, 90vw); max-height: 70vh; display: flex; flex-direction: column; padding: 14px; background: var(--raised); border: 1px solid var(--line); border-radius: 16px; }
  .dialog strong { padding-left: 8px; }
  .options { display: flex; flex-direction: column; overflow-y: auto; margin-top: 8px; }
  .options button { justify-content: flex-start; flex: none; color: var(--text); }
  .options button:hover { background: #ffffff10; }
</style>
