<script lang="ts">
  import { onMount } from "svelte";
  import { api, type CatalogItem, type Metrics, type Provider, type Target } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import Card from "./Card.svelte";

  let { open }: { open: (target: Target) => void } = $props();

  const presets: [keyof Metrics, string][] = [
    ["trending", "Trending"],
    ["rating", "Top rated"],
    ["recent_rating", "Top recent"],
    ["popularity", "Most watched"],
  ];

  let providers = $state<{ id: Provider; label: string }[]>([]);
  let provider = $state<Provider>("moviebox");
  let query = $state("");
  let suggestions = $state<string[]>([]);
  let results = $state<CatalogItem[]>([]);
  let metrics = $state<Record<string, Metrics>>({});
  let preset = $state<keyof Metrics>("trending");
  let browsing = $state(true);
  let homePage = $state(1);
  let loading = $state(false);
  let error = $state("");
  // Replies from a superseded request are dropped.
  let request = 0;
  let suggestRequest = 0;

  const shown = $derived(
    browsing
      ? [...results].sort((a, b) => (metrics[b.id.value]?.[preset] ?? -1) - (metrics[a.id.value]?.[preset] ?? -1))
      : results,
  );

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

  function browse(page: number) {
    browsing = true;
    if (page === 1) results = [];
    run(() => api.homepage(page), (found) => {
      const seen = new Set(results.map((r) => r.id.value));
      results = [...results, ...found.items.filter((r) => !seen.has(r.id.value))];
      metrics = { ...metrics, ...found.metrics };
      homePage = page;
    });
  }

  function search(event?: Event) {
    event?.preventDefault();
    suggestions = [];
    suggestRequest++;
    if (!query.trim()) return browse(1);
    browsing = false;
    results = [];
    run(() => api.search(provider, query.trim()), (found) => (results = found));
  }

  async function suggest() {
    const id = ++suggestRequest;
    if (provider !== "moviebox" || query.trim().length < 2) {
      suggestions = [];
      return;
    }
    const found = await api.suggest(query.trim()).catch(() => []);
    if (id === suggestRequest) suggestions = found.slice(0, 8);
  }

  onMount(async () => {
    providers = await api.providers();
    provider = providers[0]?.id ?? "moviebox";
    browse(1);
  });
</script>

<header>
  <form class="search" onsubmit={search}>
    <Icon name="search" />
    <input placeholder="Search movies and series" aria-label="Search" bind:value={query} oninput={suggest} />
    <select aria-label="Provider" bind:value={provider} onfocus={async () => (providers = await api.providers())}>
      {#each providers as p}<option value={p.id}>{p.label}</option>{/each}
    </select>
  </form>
  {#if suggestions.length}
    <div class="suggestions">
      {#each suggestions as s}
        <button class="ghost" onclick={() => { query = s; search(); }}><Icon name="search" size={14} />{s}</button>
      {/each}
    </div>
  {/if}
</header>

<div class="row">
  {#if browsing}
    {#each presets as [key, label]}
      <button class="chip" class:active={preset === key} onclick={() => (preset = key)}>{label}</button>
    {/each}
  {:else}
    <button class="chip" onclick={() => { query = ""; search(); }}><Icon name="back" size={14} />Back to browse</button>
  {/if}
</div>

{#if error}<p class="error">{error}</p>{/if}

<div class="grid">
  {#each shown as item (item.id.provider + item.id.value)}
    <Card
      title={item.title}
      subtitle={[item.year, item.media_type].filter(Boolean).join(" · ")}
      image={item.poster_url}
      onclick={() => open({ provider: item.id.provider, id: item.id.value })}
    />
  {/each}
  {#if loading}
    {#each { length: 12 } as _}<div class="skeleton"></div>{/each}
  {/if}
</div>

{#if !loading}
  {#if browsing}
    <p class="more"><button onclick={() => browse(homePage + 1)}>Load more</button></p>
  {:else if !results.length && !error}
    <p class="empty">No results.</p>
  {/if}
{/if}

<style>
  header { position: relative; max-width: 560px; margin-bottom: 20px; }
  .search {
    display: flex; align-items: center; gap: 10px; padding: 4px 4px 4px 14px;
    background: var(--surface); border: 1px solid var(--line); border-radius: 14px; color: var(--muted);
  }
  .search:focus-within { border-color: #ffffff38; }
  .search input { flex: 1; min-width: 0; padding: 0; background: transparent; border: 0; outline: 0; }
  .search select { background: var(--raised); border: 0; }
  .suggestions {
    position: absolute; z-index: 5; top: calc(100% + 6px); left: 0; right: 0; padding: 6px;
    display: flex; flex-direction: column;
    background: var(--raised); border: 1px solid var(--line); border-radius: 12px; box-shadow: 0 16px 40px #0009;
  }
  .suggestions button { justify-content: flex-start; }
  .suggestions button:hover { background: #ffffff10; }
  .skeleton { aspect-ratio: 2 / 3; border-radius: var(--radius); background: var(--surface); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.5; } }
  .more { text-align: center; margin-top: 32px; }
</style>
