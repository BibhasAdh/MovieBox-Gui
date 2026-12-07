<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { api, type Download } from "../lib/api";

  import Icon from "../lib/Icon.svelte";

  let downloads = $state<Download[]>([]);

  const load = async () => (downloads = await api.downloads());

  async function control(id: number, action: "pause" | "resume" | "remove") {
    await api.downloadControl(id, action);
    await load();
  }

  onMount(() => {
    load();
    const stop = listen<Download>("download", ({ payload }) => {
      const index = downloads.findIndex((d) => d.id === payload.id);
      if (index < 0) downloads.push(payload);
      else downloads[index] = payload;
    });
    return () => void stop.then((off) => off());
  });
</script>

<div class="list">
  {#each downloads as d (d.id)}
    <div class="item">
      <div class="grow">
        <div class="truncate" title={d.path}>{d.name}</div>
        {#if d.state !== "completed"}<progress max="100" value={d.percent}></progress>{/if}
        <div class="muted small" class:error={d.state === "failed"}>{d.status}</div>
      </div>
      {#if d.state === "running" || d.state === "queued"}
        <button class="ghost icon" title="Pause" aria-label="Pause" onclick={() => control(d.id, "pause")}>
          <Icon name="pause" />
        </button>
      {:else if d.state !== "completed"}
        <button class="ghost icon" title="Resume" aria-label="Resume" onclick={() => control(d.id, "resume")}>
          <Icon name="play" size={14} />
        </button>
      {/if}
      <button class="ghost icon" title="Remove" aria-label="Remove" onclick={() => control(d.id, "remove")}>
        <Icon name="close" />
      </button>
    </div>
  {/each}
</div>

{#if !downloads.length}<p class="empty">No downloads.</p>{/if}

<style>
  progress { appearance: none; display: block; width: 100%; height: 4px; margin: 8px 0 4px; border: 0; }
  progress::-webkit-progress-bar { background: #ffffff14; border-radius: 4px; }
  progress::-webkit-progress-value { background: var(--text); border-radius: 4px; }
  .small { font-size: 12px; }
</style>
