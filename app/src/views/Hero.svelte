<script lang="ts">
  import { api, poster, type CatalogItem, type Details, type Target } from "../lib/api";
  import Icon from "../lib/Icon.svelte";

  let { items, open, active }:
    { items: CatalogItem[]; open: (target: Target) => void; active: boolean } = $props();

  let index = $state(0);
  let paused = $state(false);
  let details = $state.raw<Details | null>(null);
  let favorite = $state(false);

  const item = $derived(items[index % items.length]);
  const target = $derived<Target>({ provider: item.id.provider, id: item.id.value });

  $effect(() => {
    const { provider, value } = item.id;
    let stale = false;
    details = null;
    favorite = false;
    Promise.all([api.details(provider, value), api.favorites()])
      .then(([found, favorites]) => {
        if (stale) return;
        details = found;
        favorite = favorites.some((f) => f.provider === provider && f.subject_id === found.id.value);
      })
      .catch(() => {});
    return () => void (stale = true);
  });

  $effect(() => {
    if (paused || !active) return;
    index; // Restart the countdown after a manual change.
    const timer = setTimeout(() => step(1), 8000);
    return () => clearTimeout(timer);
  });

  const step = (by: number) => (index = (index + by + items.length) % items.length);
</script>

<section>
  {#if item.poster_url}
    {#key item.poster_url}
      <div class="wash" style:background-image="url({poster(item.poster_url, 100)})"></div>
      <img class="art" src={poster(item.poster_url, 1000)} alt="" decoding="async" />
    {/key}
  {/if}
  <div class="shade"></div>

  <div class="text">
    <div class="eyebrow kind">{item.media_type === "series" ? "TV series" : "Movie"}</div>
    <h1>{item.title}</h1>
    <div class="meta">
      {#if details?.imdb_rating}<span class="star"><Icon name="star" size={14} filled /></span><b>{details.imdb_rating}</b>{/if}
      <span class="muted">{item.year ?? ""}</span>
    </div>
    <p>{details?.description ?? ""}</p>
    <div class="row">
      <button class="primary big" onclick={() => open({ ...target, autoplay: true })}><Icon name="play" size={14} filled />Play</button>
      <button class="big" onclick={() => open(target)}><Icon name="info" />Details</button>
      <button
        class="big icon"
        title={favorite ? "Remove from favorites" : "Add to favorites"}
        aria-label="Favorite"
        disabled={!details}
        onclick={async () => (favorite = await api.toggleFavorite(item.id.provider, details!))}
      >
        <Icon name="heart" filled={favorite} />
      </button>
    </div>
    <div class="pager">
      {#each items as _, i}
        <button class="dash" class:on={i === index} aria-label="Slide {i + 1}" onclick={() => (index = i)}></button>
      {/each}
      <button class="icon" aria-label={paused ? "Resume slideshow" : "Pause slideshow"} onclick={() => (paused = !paused)}>
        <Icon name={paused ? "play" : "pause"} size={14} filled={paused} />
      </button>
      <button class="icon" aria-label="Previous" onclick={() => step(-1)}><Icon name="back" size={16} /></button>
      <button class="icon" aria-label="Next" onclick={() => step(1)}><Icon name="next" size={16} /></button>
    </div>
  </div>
</section>

<style>
  section { position: relative; display: flex; align-items: flex-end; height: max(540px, 82vh); overflow: hidden; }
  .wash, .art, .shade { position: absolute; animation: fade 0.5s; }
  /* Blurred at a tenth of the size and scaled up, which is far cheaper. */
  .wash { top: 45%; left: 45%; width: 10%; height: 10%; scale: 11.5; background: center / cover; filter: blur(5px) saturate(1.2) brightness(0.45); will-change: transform; }
  .art {
    top: 0; bottom: 0; right: 4%; height: 100%; width: auto; max-width: 58%; object-fit: cover; object-position: top;
    mask-image: linear-gradient(to right, transparent, #000 30%, #000 85%, transparent);
  }
  .shade { inset: 0; animation: none; background: linear-gradient(to right, var(--bg) 15%, transparent 65%), linear-gradient(transparent 65%, var(--bg)); }
  .text { position: relative; width: min(600px, 100%); padding: 0 var(--gutter) 28px; box-sizing: content-box; }
  .kind { display: flex; align-items: center; gap: 10px; color: #fff; }
  .kind::before { content: ""; width: 24px; height: 1px; background: var(--accent); }
  h1 { font-size: clamp(36px, 5vw, 68px); line-height: 1.05; margin: 12px 0 14px; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .meta { display: flex; align-items: center; gap: 6px; min-height: 22px; }
  .meta .muted { margin-left: 8px; }
  .star { display: flex; color: var(--star); }
  p { font-size: 15px; color: #ffffffc4; height: 4.5em; margin: 10px 0 22px; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .pager { display: flex; align-items: center; gap: 6px; margin-top: 40px; }
  .dash, .dash:hover:not(:disabled) { flex: 1; max-width: 70px; height: 3px; padding: 0; border: 0; background: #ffffff3d; }
  .dash.on { background: #fff; }
  .pager .icon { margin-left: 4px; }
  @keyframes fade { from { opacity: 0; } }
</style>
