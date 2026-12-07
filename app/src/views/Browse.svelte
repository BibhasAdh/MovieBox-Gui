<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, feeds, type CatalogItem, type Metrics, type Provider, type Target } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import Card from "./Card.svelte";
  import Hero from "./Hero.svelte";

  let { open, kind, search, active }: {
    open: (target: Target) => void;
    kind: "movie" | "series" | null;
    search: { text: string; count: number };
    active: boolean;
  } = $props();

  let providers = $state<{ id: Provider; label: string }[]>([]);
  let provider = $state<Provider>("moviebox");
  // Each of Home, Movies and TV Shows has its own feed.
  let loaded = $state.raw<Record<string, { items: CatalogItem[]; page: number }>>({});
  let results = $state.raw<CatalogItem[]>([]);
  let metrics = $state.raw<Record<string, Metrics>>({});
  let loading = $state(false);
  let error = $state("");
  // Replies from a superseded request are dropped.
  let request = 0;

  const ranked = (items: CatalogItem[], by: keyof Metrics) =>
    [...items].sort((a, b) => (metrics[b.id.value]?.[by] ?? -1) - (metrics[a.id.value]?.[by] ?? -1));
  const tab = $derived(feeds[kind ?? "all"]);
  const home = $derived(loaded[tab]?.items ?? []);
  const library = $derived(kind ? home.filter((i) => i.media_type === kind) : home);
  const featured = $derived(ranked(library, "trending").filter((i) => i.poster_url).slice(0, 6));
  const grid = $derived(search.text ? results : ranked(library, "trending"));

  const rating = (id: string) => {
    const value = metrics[id]?.rating;
    return value ? value.toFixed(1) : null;
  };

  async function run<T>(task: () => Promise<T>, apply: (value: T) => void) {
    const id = ++request;
    loading = true;
    error = "";
    try {
      const value = await task();
      if (id === request) apply(value);
    } catch (e) {
      if (id === request) error = String(e);
    }
    if (id === request) loading = false;
  }

  function more(of = tab) {
    const page = (loaded[of]?.page ?? 0) + 1;
    run(() => api.homepage(of, page), (found) => {
      const items = loaded[of]?.items ?? [];
      const seen = new Set(items.map((r) => r.id.value));
      loaded = { ...loaded, [of]: { items: [...items, ...found.items.filter((r) => !seen.has(r.id.value))], page } };
      metrics = { ...metrics, ...found.metrics };
    });
  }
  function find() {
    results = [];
    run(() => api.search(provider, search.text), (found) => (results = found));
  }

  $effect(() => {
    search.count;
    untrack(() => {
      if (search.text) find();
      else if (search.count) {
        request++;
        loading = false;
        error = "";
        if (!home.length) more();
      }
    });
  });

  // Fetch a feed the first time its page is shown.
  $effect(() => {
    const of = tab;
    untrack(() => {
      if (!search.text && !loaded[of]) more(of);
    });
  });

  onMount(async () => {
    providers = await api.providers();
    provider = providers[0]?.id ?? "moviebox";
  });
</script>

{#if !search.text && featured.length}
  <Hero items={featured} {open} {active} />
{/if}

<div class={search.text || !featured.length ? "page" : "below"}>
  {#if search.text}
    <div class="row">
      <h1 class="grow">Results for “{search.text}”</h1>
      <select aria-label="Provider" bind:value={provider} onfocus={async () => (providers = await api.providers())} onchange={find}>
        {#each providers as p}<option value={p.id}>{p.label}</option>{/each}
      </select>
    </div>
  {/if}

  {#if error}<p class="error">{error}</p>{/if}

  <div class="grid" class:videos={search.text && provider === "youtube"}>
    {#each grid as item (item.id.provider + item.id.value)}
      <Card
        title={item.title}
        subtitle={item.id.provider === "youtube" ? (item.year ?? "") : [item.year, item.media_type].filter(Boolean).join(" · ")}
        image={item.poster_url}
        rating={rating(item.id.value)}
        wide={item.id.provider === "youtube"}
        onclick={() => open({ provider: item.id.provider, id: item.id.value })}
      />
    {/each}
    {#if loading}
      {#each { length: 12 } as _}<div class="skeleton" class:wide={search.text && provider === "youtube"}></div>{/each}
    {/if}
  </div>

  {#if !loading}
    {#if search.text}
      {#if !results.length && !error}<p class="empty">No results.</p>{/if}
    {:else if home.length}
      <p class="more"><button onclick={() => more()}>Load more</button></p>
    {:else}
      <p class="empty">Nothing to show yet. <button onclick={() => more()}>Retry</button></p>
    {/if}
  {/if}
</div>
<style>
  h1 { margin: 0; }
  .skeleton { aspect-ratio: 2 / 3; border-radius: var(--radius); background: var(--surface); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.5; } }
  .more { text-align: center; margin: 32px 0 48px; }
  .videos { grid-template-columns: repeat(auto-fill, minmax(250px, 1fr)); }
  .skeleton.wide { aspect-ratio: 16 / 9; }
  .below { padding: 8px var(--gutter) 0; }
</style>
