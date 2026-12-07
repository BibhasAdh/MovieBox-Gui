<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Favorite, type HistoryItem, type Target } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import Card from "./Card.svelte";

  let { kind, open }: { kind: "History" | "Favorites"; open: (target: Target) => void } = $props();

  let history = $state<HistoryItem[]>([]);
  let favorites = $state<Favorite[]>([]);

  async function load() {
    if (kind === "History") history = await api.history();
    else favorites = await api.favorites();
  }

  function progress(item: HistoryItem) {
    const label = item.season ? `S${item.season} E${item.episode} · ` : "";
    if (item.completed) return `${label}Watched`;
    const total = item.duration_seconds;
    return total ? `${label}${Math.round((item.progress_seconds / total) * 100)}%` : `${label}In progress`;
  }

  function percent(item: HistoryItem) {
    if (item.completed) return 100;
    const total = item.duration_seconds;
    return total ? Math.min(100, (item.progress_seconds / total) * 100) : null;
  }

  onMount(() => {
    load();
    // Progress changes while the player window is open.
    const focus = () => load();
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  });
</script>

<div class="grid">
  {#if kind === "History"}
    {#each history as item}
      <div class="entry">
        <Card
          title={item.title}
          subtitle={progress(item)}
          image={item.cover_url}
          progress={percent(item)}
          onclick={() => open({ provider: item.provider, id: item.subject_id, season: item.season, episode: item.episode })}
        />
        <button
          class="remove icon"
          title="Remove from history"
          aria-label="Remove from history"
          onclick={async () => { await api.removeHistory(item); load(); }}
        >
          <Icon name="close" size={14} />
        </button>
      </div>
    {/each}
  {:else}
    {#each favorites as item}
      <Card title={item.title} image={item.cover_url} onclick={() => open({ provider: item.provider, id: item.subject_id })} />
    {/each}
  {/if}
</div>

{#if !(kind === "History" ? history : favorites).length}<p class="empty">Nothing here yet.</p>{/if}

<style>
  .grid { margin-top: 0; }
  .entry { position: relative; min-width: 0; }
  .remove, .remove:hover:not(:disabled) { padding: 0; position: absolute; z-index: 2; top: 8px; right: 8px; width: 28px; height: 28px; border-radius: 50%; background: #000c; opacity: 0; }
  .entry:hover .remove, .remove:focus-visible { opacity: 1; }
</style>
