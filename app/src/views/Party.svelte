<script lang="ts">
  import { api, type Party, type PartyTitle } from "../lib/api";
  import Icon from "../lib/Icon.svelte";

  let { party, join }: { party: Party | null; join: (title: PartyTitle) => void } = $props();

  const stored = (key: string, fallback: string) => localStorage.getItem(key) ?? fallback;
  let name = $state(stored("party.name", ""));
  let server = $state(stored("party.server", "syncplay.pl:8999"));
  let code = $state("");
  let error = $state("");
  let copied = $state(false);

  // Connecting counts as being in the room; leaving or failing does not.
  const inRoom = $derived(!!party?.room && !party.error && !party.left);

  function newCode() {
    const letters = "abcdefghjkmnpqrstuvwxyz23456789";
    return "mbx-" + [...crypto.getRandomValues(new Uint8Array(10))].map((n) => letters[n % letters.length]).join("");
  }

  async function enter(room: string) {
    error = "";
    localStorage.setItem("party.name", name.trim());
    localStorage.setItem("party.server", server.trim());
    try {
      await api.partyJoin(server, room, name);
    } catch (e) {
      error = String(e);
    }
  }

  async function copy() {
    await navigator.clipboard.writeText(party!.room);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const episode = (t: PartyTitle) => (t.season ? ` · S${t.season} E${t.episode}` : "");
  const durations = $derived(
    party?.members
      .filter((m) => m.title && party.title && m.title.id === party.title.id && m.title.episode === party.title.episode)
      .map((m) => m.duration) ?? [],
  );
  const differ = $derived(durations.length > 1 && Math.max(...durations) - Math.min(...durations) > 5);
</script>

<div class="party">
  {#if party && inRoom}
    <div class="card head">
      <div class="grow">
        <div class="muted small">Room code</div>
        <div class="code">{party.room}</div>
        <div class="muted small">
          {party.connected ? `Connected as ${party.name}${party.encrypted ? " · encrypted" : " · not encrypted"}` : "Connecting…"}
        </div>
      </div>
      <button onclick={copy}>{copied ? "Copied" : "Copy code"}</button>
      <button class="ghost" onclick={async () => { await api.partyLeave(); }}>Leave</button>
    </div>

    <h2>Now watching</h2>
    {#if party.title}
      <div class="card head">
        <div class="grow">
          <div class="truncate">{party.title.title}{episode(party.title)}</div>
          <div class="muted small">{party.synced ? "Your player is in sync" : "Open it and pick a source to sync"}</div>
        </div>
        <button class:primary={!party.synced} onclick={() => join(party!.title!)}>
          <Icon name="play" size={14} filled />{party.synced ? "Open" : "Join"}
        </button>
      </div>
      {#if differ}<p class="error">Members have sources of different lengths, so scenes may not line up.</p>{/if}
    {:else}
      <p class="muted">Play any movie or episode and everyone in the room will be invited.</p>
    {/if}

    <h2>In the room ({party.members.length})</h2>
    <div class="list">
      {#each party.members as m}
        <div class="item">
          <div class="grow truncate">{m.name}{m.name === party.name ? " (you)" : ""}</div>
          <div class="muted small truncate">{m.title ? m.title.title + episode(m.title) : "Browsing"}</div>
        </div>
      {/each}
    </div>
  {:else}
    {#if party?.error}<p class="error">{party.error}</p>{/if}
    {#if error}<p class="error">{error}</p>{/if}

    <h2>Your name</h2>
    <input class="full" maxlength="16" placeholder="Shown to others in the room" bind:value={name} />

    <h2>Host</h2>
    <button class="primary" disabled={!name.trim()} onclick={() => enter(newCode())}>Create a room</button>

    <h2>Join</h2>
    <form class="row" onsubmit={(e) => { e.preventDefault(); enter(code); }}>
      <input class="grow" maxlength="35" placeholder="Room code from your friend" bind:value={code} />
      <button disabled={!name.trim() || !code.trim()}>Join room</button>
    </form>

    <h2>Server</h2>
    <input class="full" bind:value={server} />
    <p class="muted small">
      Everyone must use the same server. The server and anyone with your room code can see your name and which titles you play.
    </p>
  {/if}
</div>

<style>
  .party { max-width: 560px; }
  .card { border: 1px solid var(--line); border-radius: 12px; padding: 14px 16px; }
  .head { display: flex; gap: 10px; align-items: center; }
  .code { font: 600 20px ui-monospace, Consolas, monospace; user-select: text; }
  .full { width: 100%; }
  .small { font-size: 12px; }
</style>
