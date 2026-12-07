<script lang="ts">
  import { poster } from "../lib/api";
  import Icon from "../lib/Icon.svelte";

  let { title, subtitle = "", image, progress = null, rating = null, wide = false, onclick }:
    { title: string; subtitle?: string; image: string | null; progress?: number | null; rating?: string | null; wide?: boolean; onclick: () => void } = $props();
</script>

<button class="card" {onclick} {title}>
  <div class="art" class:wide>
    <span class="fallback">{title}</span>
    {#if image}<img src={poster(image)} alt="" loading="lazy" decoding="async" onerror={(e) => e.currentTarget.remove()} />{/if}
    {#if rating}<span class="score"><Icon name="star" size={11} filled />{rating}</span>{/if}
    <span class="hover"><Icon name="play" size={20} filled /></span>
    {#if progress !== null}<span class="bar"><i style:width="{progress}%"></i></span>{/if}
  </div>
  <span class="name truncate">{title}</span>
  <span class="sub truncate">{subtitle}</span>
</button>

<style>
  .card, .card:hover:not(:disabled) {
    content-visibility: auto; contain-intrinsic-size: auto 320px;
    border-radius: var(--radius);
    display: flex; flex-direction: column; align-items: stretch; justify-content: flex-start; gap: 0;
    width: 100%; height: auto; min-width: 0; padding: 0;
    background: transparent; border: 0; text-align: left;
  }
  .art { position: relative; aspect-ratio: 2 / 3; background: var(--surface); border-radius: var(--radius); overflow: hidden; }
  .art::after { content: ""; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px var(--line); }
  .art.wide { aspect-ratio: 16 / 9; }
  .fallback { position: absolute; inset: 0; display: grid; place-items: center; padding: 12px; text-align: center; white-space: normal; color: var(--muted); }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; transition: transform 0.25s, filter 0.25s; }
  .hover {
    position: absolute; z-index: 1; top: 50%; left: 50%; translate: -50% -50%;
    display: grid; place-items: center; width: 44px; height: 44px; border-radius: 50%;
    background: #fff; color: #000; opacity: 0; transition: opacity 0.2s;
  }
  .card:hover img, .card:focus-visible img { transform: scale(1.04); filter: brightness(0.6); }
  .card:hover .hover, .card:focus-visible .hover { opacity: 1; }
  .score { position: absolute; z-index: 1; top: 8px; left: 8px; display: flex; align-items: center; gap: 4px; padding: 2px 8px; border-radius: 99px; background: #000b; font-size: 12px; }
  .score :global(svg) { color: var(--star); }
  .bar { position: absolute; z-index: 1; left: 8px; right: 8px; bottom: 8px; height: 3px; border-radius: 3px; background: #ffffff40; }
  .bar i { display: block; height: 100%; border-radius: 3px; background: #fff; }
  .name { margin-top: 10px; font-weight: 600; }
  .sub { font-weight: 400; }
  .sub { font-size: 12px; color: var(--muted); text-transform: capitalize; min-height: 18px; }
</style>
