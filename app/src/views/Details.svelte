<script lang="ts">
  import { onMount } from "svelte";
  import { api, feeds, poster, type CatalogItem, type Details, type Release, type Source, type Subtitle, type Target } from "../lib/api";

  import Icon from "../lib/Icon.svelte";
  import Card from "./Card.svelte";

  let { target, back, open }: { target: Target; back: () => void; open: (target: Target) => void } = $props();
  let popular = $state.raw<CatalogItem[]>([]);

  let details = $state.raw<Details | null>(null);
  let subjectId = $state("");
  let season = $state(0);
  let episode = $state(0);
  let releases = $state.raw<Release[]>([]);
  let source = $state(0);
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

  const rating = $derived(Number(details?.imdb_rating) > 0 ? Number(details!.imdb_rating).toFixed(1) : null);

  const describe = (r: Release) =>
    [r.quality, r.codec, r.language, r.size_bytes && `${(r.size_bytes / 1024 ** 3).toFixed(2)} GB`, r.filename]
      .filter(Boolean)
      .join(" · ");

  // Providers give the cast as text: "Name (Character), Name, ...".
  const cast = $derived(
    (details?.stars ?? "")
      .split(/,(?![^()]*\))/)
      .map((entry) => {
        const [, name, role] = entry.trim().match(/^(.*?)\s*(?:\((.*)\))?$/) ?? [];
        const initials = (name ?? "").split(/\s+/).slice(0, 2).map((word) => word[0]).join("");
        return { name, role, initials };
      })
      .filter((person) => person.name),
  );

  const facts = $derived(
    details
      ? ([
          [target.provider === "youtube" ? "Channel" : "Director", details.director],
          ["Released", details.year],
          ["Runtime", details.duration],
          ["Genres", details.genres.join(", ")],
          ["Seasons", isSeries && details.seasons.length],
          ["Episodes", isSeries && details.seasons.reduce((n, s) => n + s.episodes.length, 0)],
          ["Audio", details.dubs.map((d) => d.label || d.language).join(", ")],
        ].filter(([, value]) => value) as [string, string | number][])
      : [],
  );

  async function loadPopular(current: Details) {
    const home = await api.homepage(feeds[current.media_type], 1).catch(() => null);
    if (!home) return;
    popular = home.items
      .filter((i) => i.media_type === current.media_type && i.id.value !== current.id.value && i.title !== current.title)
      .sort((a, b) => (home.metrics[b.id.value]?.trending ?? -1) - (home.metrics[a.id.value]?.trending ?? -1))
      .slice(0, 12);
  }
  const siblingIds = () => [...new Set([details!.id.value, ...details!.dubs.map((d) => d.subject_id)])].filter(Boolean);

  async function loadStreams(forceRefresh = false) {
    const id = ++request;
    loading = true;
    error = "";
    notice = "";
    releases = [];
    source = 0;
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
      if (target.provider !== "youtube") loadPopular(found);
      favorite = (await api.favorites()).some(
        (f) => f.provider === target.provider && f.subject_id === found.id.value,
      );
      if (found.media_type === "series") {
        season = target.season || found.seasons[0]?.number || 1;
        episode = target.episode || found.seasons.find((s) => s.number === season)?.episodes[0]?.number || 1;
      }
      await loadStreams();
      if (target.autoplay && releases.length) await choose(releases[0], false);
    } catch (e) {
      error = String(e);
      loading = false;
    }
  });
</script>

<div class="hero">
  {#if details?.poster_url}<div class="backdrop" style:background-image="url({poster(details.poster_url, 100)})"></div>{/if}
  <button class="back" onclick={back}><Icon name="back" />Back</button>
  {#if details}
    <div class="header">
      {#if details.poster_url}<img class:wide={target.provider === "youtube"} src={poster(details.poster_url)} alt="" />{/if}
      <div class="grow">
        <div class="eyebrow">{target.provider === "youtube" ? details.director : isSeries ? "TV series" : "Movie"}</div>
        <h1>{details.title}</h1>
        <div class="meta">
          {#if rating}
            <span class="rating" title="Rating out of 10"><Icon name="star" size={15} filled /><b>{rating}</b><small>/ 10</small></span>
          {/if}
          <span>{[details.year, details.duration].filter(Boolean).join("  ·  ")}</span>
          {#each details.genres as genre}<span class="genre">{genre}</span>{/each}
        </div>
        <p class="about">{details.description || "No description is available for this title."}</p>

        <div class="row">
          <button class="primary big" disabled={busy || !releases.length} onclick={() => choose(releases[source], false)}>
            <Icon name="play" size={14} filled />Play
          </button>
          <select class="source" aria-label="Source" bind:value={source} disabled={busy || !releases.length}>
            {#each releases as release, i}<option value={i}>{describe(release)}</option>{/each}
            {#if !releases.length}<option value={0}>{loading ? "Loading sources…" : "No sources found"}</option>{/if}
          </select>
          <button class="big icon" title="Download" aria-label="Download" disabled={busy || !releases.length} onclick={() => choose(releases[source], true)}>
            <Icon name="download" />
          </button>
          <button class="big icon" title="Refresh sources" aria-label="Refresh sources" disabled={loading} onclick={() => loadStreams(true)}>
            <Icon name="refresh" />
          </button>
          <button class="big icon" title={favorite ? "Remove from favorites" : "Add to favorites"} aria-label="Favorite" onclick={async () => (favorite = await api.toggleFavorite(target.provider, details!))}>
            <Icon name="heart" filled={favorite} />
          </button>
          {#if details.dubs.length}
            <select class="dub" aria-label="Audio version" bind:value={subjectId} onchange={() => loadStreams()}>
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
  {#if error}<p class="error">{error}</p>{/if}
  {#if notice}<p class="muted">{notice}</p>{/if}
  {#if !details && loading}<p class="muted">Loading…</p>{/if}

  {#if isSeries && details}
    <div class="row heading">
      <h2 class="grow">Episodes</h2>
      <select aria-label="Season" value={season} onchange={(e) => selectSeason(Number(e.currentTarget.value))}>
        {#each details.seasons as s}<option value={s.number}>Season {s.number}</option>{/each}
      </select>
    </div>
    <div class="tiles">
      {#each episodes as e}
        <button class="tile" class:selected={e.number === episode} onclick={() => { episode = e.number; loadStreams(); }}>
          <span class="circle">{e.number}</span>
          <span class="words">
            <span class="truncate">{e.title || `Episode ${e.number}`}</span>
            <small class="truncate">Season {season} · Episode {e.number}</small>
          </span>
        </button>
      {/each}
    </div>
  {/if}

  {#if cast.length}
    <h2>Cast</h2>
    <div class="tiles">
      {#each cast as person}
        <div class="tile">
          <span class="circle">{person.initials}</span>
          <span class="words">
            <span class="truncate" title={person.name}>{person.name}</span>
            {#if person.role}<small class="truncate" title={person.role}>{person.role}</small>{/if}
          </span>
        </div>
      {/each}
    </div>
  {/if}

  {#if facts.length}
    <h2>Details</h2>
    <dl>
      {#each facts as [label, value]}
        <div><dt class="eyebrow">{label}</dt><dd>{value}</dd></div>
      {/each}
    </dl>
  {/if}

  {#if popular.length}
    <h2>Popular {isSeries ? "series" : "movies"}</h2>
    <div class="grid">
      {#each popular as item (item.id.value)}
        <Card
          title={item.title}
          subtitle={item.year ?? ""}
          image={item.poster_url}
          onclick={() => open({ provider: item.id.provider, id: item.id.value })}
        />
      {/each}
    </div>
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
  .hero { position: relative; overflow: hidden; padding: 88px var(--gutter) 28px; min-height: 140px; }
  .backdrop { position: absolute; inset: -60px; background: center / cover; filter: blur(50px) saturate(1.2); opacity: 0.4; }
  .hero::after { content: ""; position: absolute; inset: 30% 0 0; background: linear-gradient(transparent, var(--bg)); }
  .back, .header { position: relative; z-index: 1; }
  .header { display: flex; gap: 36px; margin-top: 28px; }
  .header img { width: 230px; aspect-ratio: 2 / 3; object-fit: cover; align-self: flex-start; border-radius: var(--radius); box-shadow: 0 24px 60px #000a; }
  h1 { font-size: clamp(32px, 4vw, 52px); line-height: 1.1; margin: 8px 0 12px; }
  .header img.wide { width: 340px; aspect-ratio: 16 / 9; }
  .meta { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; color: #ffffffc4; }
  .rating { display: inline-flex; align-items: center; gap: 6px; color: var(--star); font-size: 17px; }
  .rating b { color: #fff; }
  .rating small { color: var(--muted); font-size: 12px; margin-left: -3px; }
  .genre { font-size: 12px; padding: 3px 10px; border: 1px solid var(--line); border-radius: 99px; }
  .about { white-space: pre-line; display: -webkit-box; -webkit-line-clamp: 6; line-clamp: 6; -webkit-box-orient: vertical; overflow: hidden; max-width: 72ch; font-size: 15px; color: #ffffffd0; user-select: text; }
  .header .row { margin-top: 22px; }
  .source, .dub { height: 52px; }
  .source { width: 300px; max-width: 100%; text-overflow: ellipsis; }
  .body { padding: 0 var(--gutter) 56px; }
  .heading { margin-top: 32px; }
  .heading h2 { margin: 0; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 10px; margin-top: 12px; }
  .tile {
    display: flex; align-items: center; justify-content: flex-start; gap: 12px; min-width: 0; height: auto; padding: 10px 14px 10px 10px;
    background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius); text-align: left;
  }
  .tile.selected { border-color: #fff; background: var(--raised); }
  .circle { display: grid; place-items: center; flex: none; width: 44px; height: 44px; border-radius: 50%; background: var(--glass); font-weight: 700; }
  .selected .circle { background: #fff; color: #000; }
  .words { display: flex; flex-direction: column; min-width: 0; }
  .words small { color: var(--muted); font-weight: 400; }
  dl { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 20px; margin: 12px 0 0; }
  dd { margin: 4px 0 0; user-select: text; }
  .overlay { position: fixed; z-index: 10; inset: 0; display: grid; place-items: center; background: #000a; backdrop-filter: blur(4px); }
  .dialog { width: min(360px, 90vw); max-height: 70vh; display: flex; flex-direction: column; padding: 14px; background: var(--raised); border: 1px solid var(--line); border-radius: 20px; }
  .dialog strong { padding-left: 8px; }
  .options { display: flex; flex-direction: column; overflow-y: auto; margin-top: 8px; }
  .options button { justify-content: flex-start; flex: none; color: var(--text); }
  .options button:hover { background: #ffffff10; }
</style>
