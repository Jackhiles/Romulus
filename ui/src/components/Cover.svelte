<script lang="ts">
  // Cover art for a tile: loads lazily (only mounted tiles exist) and fades in. Shows the
  // title on a tinted card until the image arrives, or if there is none. With a
  // `fallback` (the small cover, which the background warm-up keeps on disk), that shows
  // at once while `path` (the large cover, fetched from RomM on demand) loads.
  import { invoke } from '@tauri-apps/api/core'
  import { assetUrl, assetUrlCached, forgetAsset } from '../lib/api'

  let {
    path,
    fallback = null,
    title,
    focused = false,
  }: { path: string | null; fallback?: string | null; title: string; focused?: boolean } = $props()

  // Derived: a list that reloads hands over the same paths again. The effects below must
  // not run then, or they would hide an image that never fires `load` a second time.
  const main = $derived(path)
  const small = $derived(fallback && fallback !== path ? fallback : null)

  let src = $state<string | null>(null)
  let loaded = $state(false)
  // Its file is known (seen before): no fade, so going back to a screen looks finished.
  let known = $state(false)
  // Bumped to load the cover again after a failure; it counts for one path only, so a
  // tile that gets another game starts over.
  let retry = $state<{ path: string | null; n: number }>({ path: null, n: 0 })
  const MAX_ATTEMPTS = 3
  const attemptFor = (p: string | null) => (retry.path === p ? retry.n : 0)

  $effect(() => {
    const p = main
    const n = attemptFor(p)
    let alive = true
    let timer: ReturnType<typeof setTimeout> | undefined
    // Never read `src` here: this effect writes it.
    const cached = n === 0 ? assetUrlCached(p) : null
    src = cached
    known = !!cached
    loaded = false
    if (p && !cached) {
      assetUrl(p, () => alive)
        .then((u) => {
          // A retry adds a query so the webview doesn't reuse the failed load (Tauri's
          // asset protocol ignores it).
          if (alive) src = n === 0 ? u : `${u}?r=${n}`
        })
        .catch((e) => {
          // Rust already retried network errors; try again later while the tile is shown.
          if (alive && String(e) !== 'Error: cancelled' && n + 1 < MAX_ATTEMPTS) {
            timer = setTimeout(() => {
              if (alive) retry = { path: p, n: n + 1 }
            }, 4000 * (n + 1))
          }
        })
    }
    return () => {
      alive = false
      clearTimeout(timer)
    }
  })

  // The fallback, while the main image isn't there yet.
  let low = $state<string | null>(null)
  let lowLoaded = $state(false)
  $effect(() => {
    const f = small
    let alive = true
    // Never read `low` here: this effect writes it.
    const cached = assetUrlCached(f)
    low = cached
    lowLoaded = false
    if (f && !cached)
      assetUrl(f, () => alive)
        .then((u) => {
          if (alive) low = u
        })
        .catch(() => {})
    return () => {
      alive = false
    }
  })

  function failed() {
    invoke('log_ui', { level: 'warn', message: `cover failed to load: ${src}` }).catch(() => {})
    // The file may have been pruned from the cache since its URL was handed out.
    const n = attemptFor(path)
    if (path && n + 1 < MAX_ATTEMPTS) {
      forgetAsset(path)
      retry = { path, n: n + 1 }
    }
  }

  // A stable hue per title for the placeholder.
  const hue = $derived([...title].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7))
</script>

<div class="cover" class:focused style:--hue={hue}>
  {#if !loaded && !lowLoaded}
    <div class="placeholder"><span>{title}</span></div>
  {/if}
  {#if low && !loaded}
    <img src={low} alt="" class:loaded={lowLoaded} draggable="false" onload={() => (lowLoaded = true)} />
  {/if}
  {#if src}
    <img
      {src}
      alt=""
      class:loaded
      class:known
      draggable="false"
      onload={() => (loaded = true)}
      onerror={failed}
    />
  {/if}
</div>

<style>
  .cover {
    position: relative;
    width: 100%;
    height: 100%;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--surface);
    /* Only transform and opacity change on focus: they are composited, while an
       animated shadow repaints every frame (slow in WebKitGTK). */
    transition: transform 110ms ease-out;
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.35);
  }
  .cover::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 3px var(--accent);
    opacity: 0;
    transition: opacity 110ms ease-out;
    pointer-events: none;
  }
  .focused {
    transform: scale(1.07);
    z-index: 1;
  }
  .focused::after {
    opacity: 1;
  }
  .placeholder {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: flex-end;
    padding: 10px;
    background: linear-gradient(160deg, hsl(var(--hue) 35% 26%), hsl(var(--hue) 30% 14%));
  }
  .placeholder span {
    font-size: 14px;
    font-weight: 600;
    line-height: 1.2;
    color: var(--text);
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    transition: opacity 160ms ease-out;
  }
  img.known {
    transition: none;
  }
  img.loaded {
    opacity: 1;
  }
</style>
