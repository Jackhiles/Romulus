<script lang="ts">
  // Desktop mode's home: recently played games, games on this device and every system.
  import { onDestroy, untrack } from 'svelte'
  import Cover from '../components/Cover.svelte'
  import Tile from '../components/desktop/Tile.svelte'
  import Footer from '../components/Footer.svelte'
  import { assetUrl, type Activity, type Platform, type Rom } from '../lib/api'
  import { FocusedDetail } from '../lib/details.svelte'
  import { friends, openPlayed } from '../lib/friends.svelte'
  import { gameFacts, hueOf } from '../lib/format'
  import { onAction } from '../lib/input'
  import { library } from '../lib/library.svelte'
  import { leaveDesktop } from '../lib/look.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { pad } from '../lib/pad.svelte'
  import { device } from '../lib/play.svelte'
  import { lastHome, loadHome, openGame, openSystem, type HomeData } from '../lib/shellData'

  let { entry = $bindable() }: { entry: Screen } = $props()

  let data = $state.raw<HomeData | null>(lastHome(0))
  let logos = $state<Record<number, string>>({})
  $effect(() => {
    void library.revision
    void device.revision
    let stale = false
    loadHome(0).then((d) => {
      if (stale) return
      data = d
      for (const p of d.systems)
        if (p.logo)
          assetUrl(p.logo)
            .then((u) => (logos[p.id] = u))
            .catch(() => {})
    })
    return () => {
      stale = true
    }
  })

  type Item = { rom: Rom; list: Rom[] } | { system: Platform } | { friend: Activity }
  const FRIENDS = 'Friends playing'
  interface Section {
    title: string
    items: Item[]
  }
  const sections = $derived.by<Section[]>(() => {
    if (!data) return []
    const games = (title: string, list: Rom[]): Section => ({ title, items: list.slice(0, 24).map((rom) => ({ rom, list })) })
    const systems = (title: string, list: Platform[]): Section => ({ title, items: list.map((system) => ({ system })) })
    return [
      { title: FRIENDS, items: friends.playing.map((friend) => ({ friend })) },
      games('Recent games', data.recent),
      games('Installed', data.installed),
      systems('Collections', data.collections),
      systems('Systems', data.systems),
    ].filter((s) => s.items.length)
  })

  const hero = $derived(data?.recent[0])
  const focus = new FocusedDetail(0)
  $effect(() => focus.set(hero?.id))
  onDestroy(() => focus.destroy())
  const facts = $derived(gameFacts(focus.detail?.data))

  // Controller and arrow keys: section and place in it, kept for coming back.
  // svelte-ignore state_referenced_locally
  let row = $state(entry.row ?? 0)
  // svelte-ignore state_referenced_locally
  let index = $state(entry.index ?? 0)
  $effect(() => {
    entry.row = row
    entry.index = index
  })
  // Friends come and go above everything else: the cursor stays on the row it was on.
  let above = friends.playing.length > 0
  $effect(() => {
    const now = friends.playing.length > 0
    if (now === above) return
    above = now
    untrack(() => {
      if (now && (used || row)) row++
      else if (!now) row ? row-- : (index = 0)
    })
  })
  let used = $state(false)
  let root: HTMLDivElement | undefined = $state()
  $effect(() => {
    void row
    void index
    if (used) root?.querySelector('[data-focus]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  })

  function open(it: Item | undefined) {
    if (!it) return
    if ('friend' in it) openPlayed(it.friend)
    else if ('system' in it) openSystem(it.system)
    else openGame(it.rom, it.list)
  }

  const off = onAction(({ action }) => {
    const s = sections[row]
    switch (action) {
      case 'left':
      case 'right':
        used = true
        index = Math.min(Math.max(index + (action === 'right' ? 1 : -1), 0), Math.max((s?.items.length ?? 1) - 1, 0))
        return true
      case 'up':
      case 'down': {
        used = true
        const next = Math.min(Math.max(row + (action === 'down' ? 1 : -1), 0), Math.max(sections.length - 1, 0))
        if (next !== row) index = 0
        row = next
        return true
      }
      case 'a':
        open(s?.items[index])
        return true
      case 'y':
        push({ name: 'search' })
        return true
      case 'start':
        push({ name: 'settings' })
        return true
      case 'select':
        leaveDesktop()
        return true
    }
    return false
  })
  onDestroy(off)
</script>

<div class="home" bind:this={root}>
  {#if hero}
    <button class="hero" style:--hue={hueOf(hero.title)} tabindex="-1" onclick={() => openGame(hero, data?.recent ?? [])}>
      {#if focus.shot}<img src={focus.shot} alt="" />{/if}
      <span class="shade"></span>
      <span class="text">
        <span class="kicker">Continue playing</span>
        <span class="title">{hero.title}</span>
        <span class="facts">{[facts.year, facts.developer, facts.genre].filter(Boolean).join('  ·  ')}</span>
      </span>
    </button>
  {/if}
  {#each sections as s, r (s.title)}
    <section>
      <h2>{s.title} <span>{s.items.length}</span></h2>
      <div class={'rom' in s.items[0] ? 'row' : 'systems'}>
        {#each s.items as it, i ('friend' in it ? `${it.friend.user_id}:${it.friend.rom_id}` : 'system' in it ? it.system.id : it.rom.id)}
          {@const on = (used || pad.active) && r === row && i === index}
          <div data-focus={on || undefined}>
            {#if 'friend' in it}
              <button class="card friend" class:focused={on} tabindex="-1" title={it.friend.rom_name} onclick={() => open(it)}>
                <span class="cover"><Cover path={it.friend.cover} title={it.friend.rom_name} /></span>
                <span class="label">
                  <span class="who">{it.friend.username}</span>
                  <span class="name">{it.friend.rom_name}</span>
                  <span class="n">{it.friend.platform_name}</span>
                </span>
              </button>
            {:else if 'system' in it}
              <button class="card" class:focused={on} style:--hue={hueOf(it.system.slug)} tabindex="-1" onclick={() => open(it)}>
                {#if logos[it.system.id]}<img src={logos[it.system.id]} alt="" />{/if}
                <span class="label">
                  <span class="name">{it.system.name}</span>
                  <span class="n">{it.system.rom_count} games</span>
                </span>
              </button>
            {:else}
              <Tile rom={it.rom} focused={on} onopen={() => open(it)} />
            {/if}
          </div>
        {/each}
      </div>
    </section>
  {:else}
    {#if data}<p class="none">Your library is empty. Games appear here once Romulus has synced with RomM.</p>{/if}
  {/each}
</div>
{#if pad.active}
  <Footer hints={[['a', 'Open'], ['y', 'Search'], ['select', 'Big Picture'], ['start', 'Settings']]} />
{/if}

<style>
  .home {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 26px 30px;
  }
  .hero {
    position: relative;
    display: block;
    width: 100%;
    height: 230px;
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    overflow: hidden;
    cursor: pointer;
    text-align: left;
    color: #fff;
    background: linear-gradient(120deg, hsl(var(--hue) 45% 30%), hsl(var(--hue) 40% 12%));
  }
  .hero img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .shade {
    position: absolute;
    inset: 0;
    background: linear-gradient(to right, rgb(0 0 0 / 0.78), rgb(0 0 0 / 0.1) 75%);
  }
  .text {
    position: absolute;
    left: 26px;
    bottom: 22px;
    right: 26px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .kicker {
    font-size: 12px;
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .hero .title {
    font-size: 30px;
    font-weight: 800;
  }
  .facts {
    color: rgb(255 255 255 / 0.75);
  }
  h2 {
    margin: 26px 0 12px;
    font-size: 16px;
    font-weight: 700;
  }
  h2 span {
    margin-left: 6px;
    font-weight: 400;
    color: var(--muted);
  }
  .row {
    display: flex;
    gap: 16px;
    overflow-x: auto;
    padding: 6px 6px 8px;
    margin: 0 -6px;
  }
  .systems {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 12px;
  }
  .card {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: 66px;
    padding: 0 14px;
    border: 0;
    border-left: 4px solid hsl(var(--hue) 55% 50%);
    border-radius: 6px;
    background: var(--surface);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .card.friend {
    height: 84px;
    border-left-color: var(--ok);
  }
  .cover {
    position: relative;
    flex: none;
    width: 48px;
    height: 64px;
  }
  .who {
    font-size: 13px;
    font-weight: 700;
    color: var(--ok);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .card:hover {
    background: var(--surface-2);
  }
  .card.focused {
    box-shadow: 0 0 0 3px var(--accent);
  }
  .card img {
    width: 34px;
    height: 34px;
    object-fit: contain;
  }
  .label {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name {
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .n {
    font-size: 12px;
    color: var(--muted);
  }
  .none {
    color: var(--muted);
  }
</style>
