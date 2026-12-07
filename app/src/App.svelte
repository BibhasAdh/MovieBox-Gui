<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { api, type Party as PartyStatus, type PartyTitle, type Target } from "./lib/api";
  import Icon, { type IconName } from "./lib/Icon.svelte";
  import Addons from "./views/Addons.svelte";
  import Browse from "./views/Browse.svelte";
  import Details from "./views/Details.svelte";
  import Downloads from "./views/Downloads.svelte";
  import Library from "./views/Library.svelte";
  import Party from "./views/Party.svelte";
  import Settings from "./views/Settings.svelte";
  import Tv from "./views/Tv.svelte";

  const pages = [
    ["Browse", "browse"],
    ["History", "history"],
    ["Favorites", "heart"],
    ["Downloads", "download"],
    ["Live TV", "tv"],
    ["Watch party", "party"],
    ["Addons", "addons"],
    ["Settings", "settings"],
  ] as const satisfies readonly (readonly [string, IconName])[];

  let page = $state<(typeof pages)[number][0]>("Browse");
  let target = $state<Target | null>(null);
  let scroller: HTMLElement;
  let returnTo = 0;

  let party = $state.raw<PartyStatus | null>(null);
  const invite = $derived(party?.connected && !party.synced ? party.title : null);

  const joinTitle = (t: PartyTitle) => open({ provider: t.provider, id: t.id, season: t.season, episode: t.episode });

  onMount(() => {
    api.partyStatus().then((status) => (party = status));
    const stop = listen<PartyStatus>("party", ({ payload }) => (party = payload));
    return () => void stop.then((off) => off());
  });

  async function open(next: Target) {
    returnTo = target ? returnTo : scroller.scrollTop;
    target = next;
    await tick();
    scroller.scrollTop = 0;
  }

  async function back() {
    target = null;
    await tick();
    scroller.scrollTop = returnTo;
  }

  function go(name: typeof page) {
    page = name;
    target = null;
    scroller.scrollTop = 0;
  }
</script>

<div class="shell">
  <nav>
    <div class="brand"><span><Icon name="play" size={12} filled /></span><b>MovieBox</b></div>
    {#each pages as [name, icon]}
      <button class="ghost" class:active={page === name && !target} title={name} onclick={() => go(name)}>
        <Icon name={icon} /><b>{name}</b>
      </button>
    {/each}
  </nav>

  <main bind:this={scroller}>
    <!-- Browse stays mounted so that results survive a visit to another page. -->
    <div class="page" hidden={page !== "Browse" || !!target}><Browse {open} /></div>
    {#if target}
      {#key target}<Details {target} {back} />{/key}
    {:else if page !== "Browse"}
      <div class="page">
        <h1>{page}</h1>
        {#if page === "History" || page === "Favorites"}
          {#key page}<Library kind={page} {open} />{/key}
        {:else if page === "Downloads"}
          <Downloads />
        {:else if page === "Live TV"}
          <Tv />
        {:else if page === "Watch party"}
          <Party {party} join={joinTitle} />
        {:else if page === "Addons"}
          <Addons />
        {:else if page === "Settings"}
          <Settings />
        {/if}
      </div>
    {/if}
  </main>

  {#if invite && target?.id !== invite.id && page !== "Watch party"}
    <div class="invite">
      <Icon name="party" />
      <span class="truncate">Your room is watching <strong>{invite.title}</strong></span>
      <button class="primary" onclick={() => joinTitle(invite!)}>Join</button>
    </div>
  {/if}
</div>

<style>
  .shell { display: flex; height: 100vh; }
  nav {
    display: flex; flex-direction: column; gap: 2px;
    width: 208px; flex: none; padding: 20px 12px;
    border-right: 1px solid var(--line);
  }
  nav button { justify-content: flex-start; gap: 12px; padding: 0 10px; }
  nav button b { font-weight: 500; }
  nav button.active, nav button.active:hover { background: var(--raised); color: var(--text); }
  nav button:last-child { margin-top: auto; }
  .brand { display: flex; align-items: center; gap: 10px; padding: 0 8px 22px; font-size: 15px; }
  .brand span {
    display: grid; place-items: center; width: 24px; height: 24px;
    border-radius: 7px; background: var(--text); color: var(--bg);
  }
  main { flex: 1; min-width: 0; overflow-y: auto; }
  main :global(.page) { padding: 28px 32px 48px; }
  .invite {
    position: fixed; z-index: 8; right: 20px; bottom: 20px; max-width: min(460px, 80vw);
    display: flex; align-items: center; gap: 12px; padding: 10px 10px 10px 16px;
    background: var(--raised); border: 1px solid var(--line); border-radius: 14px; box-shadow: 0 16px 40px #0009;
  }
  @media (max-width: 960px) {
    nav { width: 64px; align-items: center; }
    nav b { display: none; }
    nav button { width: 40px; justify-content: center; padding: 0; }
  }
</style>
