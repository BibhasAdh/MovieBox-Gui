<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Addon } from "../lib/api";

  import Icon from "../lib/Icon.svelte";

  let addons = $state<Addon[]>([]);
  let url = $state("");
  let busy = $state(false);
  let error = $state("");

  async function install(event: Event) {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      addons = await api.installAddon(url);
      url = "";
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  onMount(async () => (addons = await api.addons()));
</script>

<form class="row" onsubmit={install}>
  <input class="grow" placeholder="Stremio addon manifest URL" bind:value={url} />
  <button class="primary" disabled={busy || !url.trim()}>{busy ? "Installing…" : "Install"}</button>
</form>
{#if error}<p class="error">{error}</p>{/if}

<div class="list">
  {#each addons as a}
    <div class="item">
      <div class="grow truncate">{a.name} <span class="muted">{a.version ?? ""}</span></div>
      <button class="ghost icon" title="Remove" aria-label="Remove {a.name}" onclick={async () => (addons = await api.updateAddon(a.manifest_url, true))}>
        <Icon name="close" />
      </button>
      <input
        type="checkbox"
        aria-label="Enable {a.name}"
        checked={a.enabled}
        onclick={async (e) => { e.preventDefault(); addons = await api.updateAddon(a.manifest_url, false); }}
      />
    </div>
  {/each}
</div>
