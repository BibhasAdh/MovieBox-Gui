<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { api, type Party as PartyStatus, type PartyTitle, type Target } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import Addons from "./views/Addons.svelte";
  import Browse from "./views/Browse.svelte";
  import Details from "./views/Details.svelte";
  import Downloads from "./views/Downloads.svelte";
  import Library from "./views/Library.svelte";
  import Party from "./views/Party.svelte";
  import Settings from "./views/Settings.svelte";
  import Tv from "./views/Tv.svelte";

  const main = ["Home", "Movies", "TV Shows", "Live TV", "Watch party"] as const;
  const more = ["History", "Addons", "Settings"] as const;
  const shortcuts = [
    ["Favorites", "heart"],
    ["Downloads", "download"],
  ] as const;
  type Page = (typeof main)[number] | (typeof more)[number] | (typeof shortcuts)[number][0];

  let page = $state<Page>("Home");
  let target = $state<Target | null>(null);
  let menu = $state(false);
  let scrolled = $state(false);
  let scroller: HTMLElement;
  let field: HTMLInputElement;
  let returnTo = 0;

  let query = $state("");
  // The count makes searching for the same text again take effect.
  let search = $state.raw({ text: "", count: 0 });
  let suggestions = $state<string[]>([]);
  let suggestRequest = 0;

  const browsing = $derived(page === "Home" || page === "Movies" || page === "TV Shows");
  const kind = $derived(page === "Movies" ? "movie" : page === "TV Shows" ? "series" : null);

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

  function go(name: Page) {
    page = name;
    target = null;
    menu = false;
    // Leaving through the top bar drops the search results.
    query = "";
    suggestions = [];
    if (search.text) search = { text: "", count: search.count + 1 };
    scroller.scrollTop = 0;
  }

  function submit(text: string) {
    query = text;
    suggestions = [];
    suggestRequest++;
    target = null;
    if (!browsing) page = "Home";
    search = { text: text.trim(), count: search.count + 1 };
    scroller.scrollTop = 0;
  }

  async function suggest() {
    const id = ++suggestRequest;
    const text = query.trim();
    const found = text.length < 2 ? [] : await api.suggest(text).catch(() => []);
    if (id === suggestRequest) suggestions = found.slice(0, 8);
  }

  function key(event: KeyboardEvent) {
    if (event.ctrlKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      field.select();
    } else if (event.key === "Escape") {
      menu = false;
      suggestions = [];
    }
  }
</script>

<svelte:window onkeydown={key} onclick={() => ((menu = false), (suggestions = []))} />

<header class:solid={scrolled}>
  <button class="brand" onclick={() => go("Home")}><span><Icon name="play" size={12} filled /></span>moviebox</button>

  <nav>
    {#each main as name}
      <button class="link" class:active={page === name && !target} onclick={() => go(name)}>{name}</button>
    {/each}
    <div class="more">
      <button
        class="link"
        class:active={more.some((m) => m === page) && !target}
        aria-expanded={menu}
        onclick={(e) => { e.stopPropagation(); menu = !menu; }}
      >
        More<Icon name="down" size={14} />
      </button>
      {#if menu}
        <div class="menu">
          {#each more as name}<button class="ghost" onclick={() => go(name)}>{name}</button>{/each}
        </div>
      {/if}
    </div>
  </nav>

  <form class="search" onsubmit={(e) => { e.preventDefault(); submit(query); }}>
    <Icon name="search" size={16} />
    <input bind:this={field} bind:value={query} oninput={suggest} placeholder="Search..." aria-label="Search" />
    <kbd>Ctrl K</kbd>
    {#if suggestions.length}
      <div class="menu">
        {#each suggestions as s}<button type="button" class="ghost" onclick={() => submit(s)}>{s}</button>{/each}
      </div>
    {/if}
  </form>
  <div class="shortcuts">
    {#each shortcuts as [name, icon]}
      <button class="icon" class:active={page === name && !target} title={name} aria-label={name} onclick={() => go(name)}>
        <Icon name={icon} />
      </button>
    {/each}
  </div>
</header>

<main bind:this={scroller} onscroll={() => (scrolled = scroller.scrollTop > 12)}>
  <!-- Browse stays mounted so that results survive a visit to another page. -->
  <div hidden={!browsing || !!target}><Browse {open} {kind} {search} active={browsing && !target} /></div>
  {#if target}
    {#key target}<Details {target} {back} {open} />{/key}
  {:else if !browsing}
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

<style>
  header {
    position: fixed; z-index: 9; inset: 0 10px auto 0; height: 72px;
    display: flex; align-items: center; gap: clamp(8px, 2vw, 36px); padding: 0 var(--gutter);
    background: linear-gradient(#000c, transparent); transition: background 0.2s;
  }
  header.solid { background: #0a0909f2; }
  .brand, .brand:hover:not(:disabled) { padding: 0; border: 0; background: transparent; font: 700 20px var(--display); gap: 10px; }
  .brand span { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 8px; background: var(--accent); }
  nav { display: flex; flex: 1; min-width: 0; gap: 2px; }
  .link, .link:hover:not(:disabled) { background: transparent; border: 0; padding: 0 12px; gap: 4px; color: #ffffffb0; }
  .link:hover:not(:disabled), .link.active { color: #fff; }
  .link.active { text-decoration: underline 2px var(--accent); text-underline-offset: 8px; }
  .more { position: relative; }
  .menu {
    position: absolute; top: calc(100% + 8px); left: 0; min-width: 180px; padding: 6px;
    display: flex; flex-direction: column;
    background: var(--raised); border: 1px solid var(--line); border-radius: 16px; box-shadow: 0 20px 50px #000b;
  }
  .menu button { justify-content: flex-start; flex: none; color: var(--text); }
  .search {
    position: relative; display: flex; align-items: center; gap: 10px; width: clamp(150px, 20vw, 300px); height: 40px; padding: 0 8px 0 14px;
    background: var(--glass); border: 1px solid var(--line); border-radius: 999px; color: var(--muted);
  }
  .search:focus-within { border-color: #ffffff48; }
  .search input { flex: 1; min-width: 0; height: auto; padding: 0; background: transparent; border: 0; outline: 0; }
  .search .menu { left: 0; right: 0; }
  .shortcuts { display: flex; gap: 8px; margin-left: calc(8px - clamp(8px, 2vw, 36px)); }
  .shortcuts .active, .shortcuts .active:hover:not(:disabled) { background: #fff; color: #000; }
  kbd { font: 600 11px inherit; padding: 3px 8px; border-radius: 99px; background: var(--glass); }
  main { height: 100vh; overflow-y: auto; }
  main :global(.page) { padding: 96px var(--gutter) 56px; }
  .invite {
    position: fixed; z-index: 8; right: 20px; bottom: 20px; max-width: min(460px, 80vw);
    display: flex; align-items: center; gap: 12px; padding: 10px 10px 10px 18px;
    background: var(--raised); border: 1px solid var(--line); border-radius: 999px; box-shadow: 0 16px 40px #0009;
  }
  @media (max-width: 960px) {
    kbd { display: none; }
    .link, .link:hover:not(:disabled) { padding: 0 6px; font-size: 13px; }
    .brand { font-size: 0 !important; }
  }
</style>
