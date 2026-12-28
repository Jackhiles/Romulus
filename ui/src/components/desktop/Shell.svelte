<script lang="ts">
  // Desktop mode's frame, laid out like a PC game launcher: tabs on top, every system and
  // collection with its games on the left, the current screen in the middle and downloads
  // along the bottom. It stays mounted while screens change, so the sidebar keeps its
  // place. Settings → Appearance or the Big Picture button leave it.
  import { onDestroy, untrack, type Snippet } from 'svelte'
  import Icon from '../shell/Icon.svelte'
  import { api, type Platform, type Rom } from '../../lib/api'
  import { APP_NAME } from '../../lib/app'
  import { gamesOf, INSTALLED, RECENT, systemsWithCollections } from '../../lib/collections'
  import { rowsInView, searchRows, sideRows, type SideRow } from '../../lib/desktop'
  import { size } from '../../lib/format'
  import { library, refresh } from '../../lib/library.svelte'
  import { leaveDesktop } from '../../lib/look.svelte'
  import { back, current, nav, push, reset, type Screen } from '../../lib/nav.svelte'
  import { device, downloadCount } from '../../lib/play.svelte'
  import { openSystem } from '../../lib/shellData'

  let { children }: { children: Snippet } = $props()

  const ROW = 30
  let groups = $state<Platform[]>([])
  let open = $state<Set<number>>(new Set([RECENT, INSTALLED]))
  let games = $state<Record<number, Rom[]>>({})
  let query = $state('')
  let results = $state<Rom[] | null>(null)
  let scroll = $state(0)
  let height = $state(0)
  let list: HTMLDivElement | undefined = $state()

  async function load(id: number) {
    const r = await gamesOf(id, 'title').catch(() => [] as Rom[])
    games[id] = r
  }

  // Reload when a sync or an install changes something; a burst of changes counts once.
  let timer: ReturnType<typeof setTimeout> | undefined
  $effect(() => {
    void library.revision
    void device.revision
    void device.installed
    clearTimeout(timer)
    timer = setTimeout(async () => {
      const { list } = await systemsWithCollections(0).catch(() => ({ list: [] as Platform[] }))
      // "On this Deck" is the wrong name on a PC.
      groups = list.map((g) => (g.id === INSTALLED ? { ...g, name: 'Installed' } : g))
      for (const id of untrack(() => [...open])) if (groups.some((g) => g.id === id)) void load(id)
    }, 150)
  })

  function toggle(id: number) {
    const next = new Set(open)
    if (!next.delete(id)) {
      next.add(id)
      if (!games[id]) void load(id)
    }
    open = next
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined
  let seq = 0
  $effect(() => {
    const q = query.trim()
    clearTimeout(searchTimer)
    const mine = ++seq
    if (!q) {
      results = null
      return
    }
    searchTimer = setTimeout(async () => {
      const r = await api.search(q).catch(() => [] as Rom[])
      if (mine !== seq) return
      results = r
      if (list) list.scrollTop = 0
    }, 120)
  })
  onDestroy(() => {
    clearTimeout(timer)
    clearTimeout(searchTimer)
  })

  const rows = $derived<SideRow[]>(results ? searchRows(results) : sideRows(groups, open, games))
  const range = $derived(rowsInView(scroll, height, ROW, rows.length))

  const top = $derived(current())
  const selected = $derived(top?.name === 'detail' ? top.romId : null)
  const system = $derived(top?.name === 'games' ? top.platformId : null)

  function showGame(rom: Rom, siblings: Rom[]) {
    const next: Screen = { name: 'detail', romId: rom.id, siblings: siblings.map((r) => r.id) }
    // Going from game to game doesn't pile up pages to go back through.
    if (current()?.name === 'detail') nav.stack.pop()
    push(next)
  }

  function showSystem(p: Platform) {
    reset({ name: 'platforms' })
    openSystem(p)
  }

  type Tab = 'library' | 'discover' | 'activity' | 'downloads'
  const TABS: { id: Tab; label: string }[] = [
    { id: 'library', label: 'Library' },
    { id: 'discover', label: 'Discover' },
    { id: 'activity', label: 'Activity' },
    { id: 'downloads', label: 'Downloads' },
  ]
  const tab = $derived<Tab | null>(
    nav.stack.some((s) => s.name === 'settings')
      ? null
      : ((nav.stack.map((s) => s.name).find((n) => TABS.some((t) => t.id === n)) as Tab | undefined) ?? 'library'),
  )
  function go(t: Tab | 'settings') {
    reset({ name: 'platforms' })
    if (t !== 'library') push({ name: t })
  }

  const active = $derived(Object.values(device.downloads).find((d) => !d.queued))
  const count = $derived(device.downloads && downloadCount())

  // The side buttons of a mouse.
  function mouse(e: MouseEvent) {
    if (e.button === 3) back()
  }
  // As in most programs.
  function keys(e: KeyboardEvent) {
    if (e.key !== ',' || !(e.ctrlKey || e.metaKey)) return
    e.preventDefault()
    if (tab !== null) go('settings')
  }
</script>

<svelte:window onmouseup={mouse} onkeydown={keys} />

<div class="desktop">
  <header>
    <button class="icon" title="Back" disabled={nav.stack.length < 2} onclick={() => back()}>
      <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg>
    </button>
    <span class="brand">{APP_NAME}</span>
    <nav>
      {#each TABS as t (t.id)}
        <button class="tab" class:on={tab === t.id} onclick={() => go(t.id)}>
          {t.label}{#if t.id === 'downloads' && count}<span class="count">{count}</span>{/if}
        </button>
      {/each}
    </nav>
    <span class="space"></span>
    <button class="wide" title="Big Picture: the full-screen interface for controllers" onclick={leaveDesktop}>
      <Icon name="deck" size={18} /><span>Big Picture</span>
    </button>
    <button class="wide" class:on={tab === null} title="Settings (Ctrl+,)" onclick={() => go('settings')}>
      <Icon name="settings" size={18} /><span>Settings</span>
    </button>
  </header>

  <div class="middle">
    <aside>
      <button class="home" class:on={top?.name === 'platforms'} onclick={() => go('library')}>
        <Icon name="home" size={16} /> Home
      </button>
      <div class="search">
        <input
          type="search"
          placeholder="Search games"
          bind:value={query}
          onkeydown={(e) => {
            // The field keeps its keys, except those that leave it.
            e.stopPropagation()
            if (e.key === 'Escape') query = ''
            if (e.key === 'Enter' && results?.[0]) showGame(results[0], results)
          }}
        />
      </div>
      <div class="list" bind:this={list} bind:clientHeight={height} onscroll={() => (scroll = list?.scrollTop ?? 0)}>
        <div style:height="{rows.length * ROW}px" class="track">
          {#each rows.slice(range[0], range[1]) as r, i (r.key)}
            <div class="line" style:transform="translateY({(range[0] + i) * ROW}px)">
              {#if r.kind === 'group'}
                <div class="group" class:on={system === r.group.id}>
                  <button
                    class="fold"
                    title={r.open ? 'Hide the games' : 'Show the games'}
                    aria-expanded={r.open}
                    onclick={() => toggle(r.group.id)}>{r.open ? '−' : '+'}</button
                  >
                  <button class="name" onclick={() => showSystem(r.group)}>{r.group.name}</button>
                  <span class="n">{r.group.rom_count}</span>
                </div>
              {:else if r.kind === 'game'}
                <button
                  class="game"
                  class:installed={device.installed.has(r.rom.id)}
                  class:on={selected === r.rom.id}
                  title={r.rom.title}
                  onclick={() => showGame(r.rom, r.siblings)}
                >
                  <span class="title">{r.rom.title}</span>
                  {#if device.downloads[r.rom.id]}<span class="n"><Icon name="downloads" size={14} /></span>{/if}
                </button>
              {:else}
                <div class="note">{r.text}</div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    </aside>
    <!-- `contain` keeps the screens' full-window layers (backdrops, menus) in the pane. -->
    <main>{@render children()}</main>
  </div>

  <footer class="bottom">
    <button onclick={() => refresh()} disabled={library.refreshing}>
      <Icon name="sync" size={15} />
      {library.refreshing ? library.progress || 'Syncing…' : 'Sync with RomM'}
    </button>
    <button class="downloads" onclick={() => go('downloads')}>
      <Icon name="downloads" size={15} />
      {#if active}
        <span>Downloading{count > 1 ? ` (1 of ${count})` : ''}</span>
        <span class="bar"><span style:transform="scaleX({active.total ? active.done / active.total : 0})"></span></span>
        {#if active.total}<span class="n">{size(active.done)} / {size(active.total)}</span>{/if}
      {:else}
        Manage downloads
      {/if}
    </button>
    <span></span>
  </footer>
</div>

<style>
  .desktop {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    font-size: 14px;
  }
  button {
    border: 0;
    background: none;
    color: inherit;
    cursor: pointer;
    outline-offset: -2px;
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 52px;
    padding: 0 14px;
    background: var(--surface);
    border-bottom: 1px solid rgb(var(--tint) / 0.07);
  }
  .icon {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 6px;
    color: var(--text-2);
  }
  .icon:hover:not(:disabled) {
    background: rgb(var(--tint) / 0.1);
    color: var(--text);
  }
  .icon:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .icon path {
    fill: none;
    stroke: currentColor;
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .brand {
    font-weight: 800;
    font-size: 16px;
    margin-right: 14px;
  }
  nav {
    display: flex;
    height: 100%;
    gap: 4px;
  }
  .tab {
    position: relative;
    padding: 0 14px;
    font-weight: 700;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .tab:hover {
    color: var(--text);
  }
  .tab.on {
    color: var(--accent);
  }
  .tab.on::after {
    content: '';
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 0;
    height: 3px;
    background: var(--accent);
  }
  .count {
    margin-left: 6px;
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 12px;
    background: var(--accent);
    color: var(--on-accent);
  }
  .space {
    flex: 1;
  }
  /* A narrow window or a large UI size: Settings and the rest stay within reach. */
  @media (max-width: 860px) {
    header {
      gap: 6px;
      padding: 0 8px;
    }
    .brand {
      display: none;
    }
    .tab {
      padding: 0 9px;
      letter-spacing: 0;
    }
    header .wide {
      padding: 6px 9px;
    }
  }
  @media (max-width: 720px) {
    header .wide span {
      display: none;
    }
  }
  .wide {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    border-radius: 6px;
    color: var(--text-2);
    background: rgb(var(--tint) / 0.06);
  }
  .wide:hover,
  .wide.on {
    background: rgb(var(--tint) / 0.13);
    color: var(--text);
  }
  .middle {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  aside {
    flex: none;
    width: 270px;
    display: flex;
    flex-direction: column;
    background: rgb(var(--tint) / 0.025);
    border-right: 1px solid rgb(var(--tint) / 0.07);
  }
  .home {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 10px 0;
    padding: 9px 12px;
    border-radius: 6px;
    font-weight: 600;
    background: rgb(var(--tint) / 0.05);
  }
  .home:hover,
  .home.on {
    background: rgb(var(--tint) / 0.12);
  }
  .search {
    padding: 8px 10px;
  }
  .search input {
    width: 100%;
    padding: 7px 10px;
    font-size: 14px;
    border-radius: 6px;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .track {
    position: relative;
  }
  .line {
    position: absolute;
    left: 0;
    right: 0;
    height: 30px;
    padding: 1px 6px;
  }
  .group,
  .game,
  .note {
    display: flex;
    align-items: center;
    width: 100%;
    height: 28px;
    border-radius: 4px;
  }
  .group {
    color: var(--text-2);
    font-weight: 700;
    font-size: 13px;
  }
  .group:hover,
  .game:hover {
    background: rgb(var(--tint) / 0.07);
  }
  .group.on,
  .game.on {
    background: rgb(var(--accent-rgb) / 0.24);
    color: var(--text);
  }
  .fold {
    flex: none;
    width: 26px;
    height: 100%;
    padding: 0;
    color: var(--muted);
  }
  .name,
  .title {
    flex: 1;
    min-width: 0;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name {
    height: 100%;
    padding: 0;
    font-weight: inherit;
  }
  .n {
    flex: none;
    padding: 0 8px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .game {
    padding: 0 0 0 28px;
    color: var(--muted);
  }
  .game.installed {
    color: var(--text);
  }
  .note {
    padding-left: 28px;
    color: var(--muted);
  }
  main {
    flex: 1;
    min-width: 0;
    position: relative;
    display: flex;
    flex-direction: column;
    contain: layout paint;
  }
  .bottom {
    flex: none;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    height: 36px;
    padding: 0 10px;
    background: var(--surface);
    border-top: 1px solid rgb(var(--tint) / 0.07);
  }
  .bottom button {
    display: flex;
    align-items: center;
    gap: 8px;
    justify-self: start;
    height: 28px;
    padding: 0 10px;
    border-radius: 4px;
    color: var(--muted);
    font-size: 13px;
  }
  .bottom button:hover {
    color: var(--text);
  }
  .bar {
    width: 160px;
    height: 5px;
    border-radius: 3px;
    overflow: hidden;
    background: rgb(var(--tint) / 0.14);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 240ms linear;
  }
</style>
