<script lang="ts" module>
  /** Where the cursor was in each tab, for as long as the app runs. */
  const last: number[] = []
</script>

<script lang="ts">
  // Home of the two-screen interface, on the display with the controls (and touch): a wall
  // of tiles with the games on this device, or folders for systems and collections. The
  // big display shows the selected one (components/TopScreen.svelte). Only used while that
  // is on; the interface chosen in Settings otherwise.
  import { onDestroy } from 'svelte'
  import Folder from '../components/dual/Folder.svelte'
  import GameSquare from '../components/dual/GameSquare.svelte'
  import TileWall from '../components/dual/TileWall.svelte'
  import TouchBar from '../components/dual/TouchBar.svelte'
  import Icon, { type IconName } from '../components/shell/Icon.svelte'
  import { music, type Platform, type Rom } from '../lib/api'
  import { dualRows, moreRows } from '../lib/dualRows.svelte'
  import { moveOnWall } from '../lib/dual'
  import { friends } from '../lib/friends.svelte'
  import { onAction, type Action } from '../lib/input'
  import { library } from '../lib/library.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { device, downloadCount } from '../lib/play.svelte'
  import { TOOLS, lastHome, loadHome, openGame, openSystem, runTool, type HomeData, type Tool } from '../lib/shellData'
  import { WALL, game, showOnTop, wall, wallOnTop } from '../lib/topScreen.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()

  type Item = { kind: 'game'; rom: Rom } | { kind: 'system'; platform: Platform } | { kind: 'tool'; tool: Tool }
  const TABS: { label: string; icon: IconName }[] = [
    { label: 'Games', icon: 'deck' },
    { label: 'Systems', icon: 'systems' },
    { label: 'Collections', icon: 'star' },
    { label: 'Tools', icon: 'tools' },
  ]

  let data = $state.raw<HomeData | null>(lastHome(WALL))
  $effect(() => {
    void library.revision
    void device.revision
    let stale = false
    loadHome(WALL).then((d) => {
      if (!stale) data = d
    })
    return () => {
      stale = true
    }
  })

  // The entry's position may come from another interface.
  // svelte-ignore state_referenced_locally
  let tab = $state(Math.min(entry.row ?? 0, TABS.length - 1))
  // svelte-ignore state_referenced_locally
  let index = $state(entry.index ?? 0)
  let cols = $state(1)

  /** This device's games, the ones played last first. */
  const games = $derived.by<Rom[]>(() => {
    if (!data) return []
    const here = new Set(data.installed.map((r) => r.id))
    const recent = data.recent.filter((r) => here.has(r.id))
    const seen = new Set(recent.map((r) => r.id))
    const all = [...recent, ...data.installed.filter((r) => !seen.has(r.id))]
    return all.length ? all : data.recent
  })
  const items = $derived.by<Item[]>(() => {
    if (tab === 0) return games.map((rom) => ({ kind: 'game', rom }))
    if (tab === 3) return TOOLS.map((tool) => ({ kind: 'tool', tool }))
    return (tab === 1 ? data?.systems : data?.collections)?.map((platform) => ({ kind: 'system', platform })) ?? []
  })
  const i = $derived(Math.min(index, Math.max(items.length - 1, 0)))
  const item = $derived(items[i])
  $effect(() => {
    entry.row = tab
    entry.index = last[tab] = i
  })

  showOnTop(() => {
    if (item?.kind === 'game') return game(item.rom)
    if (item?.kind === 'tool') return { kind: 'tool', name: item.tool.label, note: item.tool.note, icon: item.tool.icon, hue: item.tool.hue }
    if (item?.kind === 'system') {
      const p = item.platform
      return { kind: 'system', name: p.name, slug: p.slug, count: p.rom_count, covers: data?.covers[p.id] ?? [] }
    }
    return null
  })

  // Behind it: this device's games filled up with others, or what is in the selected folder.
  const everything = $derived([...new Set([...wall(games), ...Object.values(data?.covers ?? {}).flat()])].slice(0, WALL))
  wallOnTop(() => (item?.kind === 'system' ? (data?.covers[item.platform.id] ?? []) : everything))

  function toTab(t: number) {
    tab = (t + TABS.length) % TABS.length
    index = last[tab] ?? 0
  }

  const canStart = $derived(item?.kind === 'game' && device.installed.has(item.rom.id))
  function open(k: number) {
    const it = items[k]
    if (it?.kind === 'game') {
      // Like a console: the game starts. Its page (X) has everything else.
      if (device.installed.has(it.rom.id)) push({ name: 'detail', romId: it.rom.id, siblings: games.map((r) => r.id), start: true })
      else openGame(it.rom, games)
    } else if (it?.kind === 'system') openSystem(it.platform)
    else if (it) runTool(it.tool.id)
  }

  const off = onAction(({ action }) => {
    switch (action) {
      case 'up':
      case 'down':
      case 'left':
      case 'right':
        index = moveOnWall(i, action, dualRows.n, items.length)
        return true
      case 'lt':
      case 'rt':
        index = Math.min(Math.max(i + (action === 'rt' ? 1 : -1) * cols * dualRows.n, 0), Math.max(items.length - 1, 0))
        return true
      case 'lb':
      case 'rb':
        toTab(tab + (action === 'rb' ? 1 : -1))
        return true
      case 'a':
        open(i)
        return true
      case 'x':
        if (item?.kind === 'game') openGame(item.rom, games)
        return true
      case 'y':
        push({ name: 'search' })
        return true
      case 'select':
        moreRows()
        return true
      case 'start':
        push({ name: 'settings' })
        return true
    }
    return false
  })
  onDestroy(off)
  // The home screen is quiet.
  music.stop().catch(() => {})

  const name = $derived(!item ? '' : item.kind === 'game' ? item.rom.title : item.kind === 'system' ? item.platform.name : item.tool.label)
  const right = $derived<[Action, string][]>(item?.kind === 'game' ? [['x', 'Details'], ['start', 'Settings']] : [['start', 'Settings']])
  const note = $derived.by(() => {
    if (downloadCount()) return `Downloading ${downloadCount()}`
    if (library.refreshing) return library.progress || 'Syncing…'
    if (friends.playing.length) return `${friends.playing.length === 1 ? friends.playing[0].username : `${friends.playing.length} friends`} playing`
    return ''
  })
</script>

<div class="dual">
  <nav>
    <span class="key">LB</span>
    {#each TABS as t, k (t.label)}
      <button class:on={k === tab} tabindex="-1" onclick={() => toTab(k)}>
        <Icon name={t.icon} size={28} /><span>{t.label}</span>
      </button>
    {/each}
    <span class="key">RB</span>
    <span class="note">{note}</span>
  </nav>
  {#if data && !items.length}
    <div class="none">
      {tab === 0 ? 'No games on this device yet. Pick one under Systems to download it.' : library.refreshing ? 'Loading your library…' : 'Nothing here yet.'}
    </div>
  {:else}
    {#key tab}
      <div class="page">
        <TileWall {items} bind:index={() => i, (v) => (index = v)} rows={dualRows.n} bind:cols onactivate={open}>
          {#snippet tile(it: Item, selected: boolean)}
            {#if it.kind === 'game'}
              <GameSquare rom={it.rom} mark={false} />
            {:else if it.kind === 'system'}
              <Folder platform={it.platform} covers={data?.covers[it.platform.id] ?? []} />
            {:else}
              <div class="tool" class:selected style:--h={it.tool.hue}><Icon name={it.tool.icon} size={64} /><span>{it.tool.label}</span></div>
            {/if}
          {/snippet}
        </TileWall>
      </div>
    {/key}
  {/if}
  <TouchBar main={canStart ? 'Start' : item ? 'Open' : ''} title={name} left={[['y', 'Search'], ['select', 'Tile size']]} {right} />
</div>

<style>
  .dual {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: radial-gradient(rgb(var(--tint) / 0.06) 1.5px, transparent 1.6px) 0 0 / 22px 22px;
  }
  nav {
    flex: none;
    height: 72px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  nav button {
    height: 52px;
    padding: 0 20px;
    border: 0;
    border-radius: 26px;
    display: flex;
    align-items: center;
    gap: 10px;
    font: inherit;
    font-size: 17px;
    font-weight: 700;
    color: var(--muted);
    background: none;
    cursor: pointer;
  }
  nav button.on {
    color: var(--text);
    background: rgb(var(--tint) / 0.13);
  }
  .key {
    font-size: 13px;
    font-weight: 800;
    color: var(--muted);
    padding: 4px 8px;
    border-radius: 7px;
    background: rgb(var(--tint) / 0.08);
  }
  .note {
    margin-left: auto;
    font-size: 15px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .page {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    animation: arrive 200ms ease-out;
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(12px);
    }
  }
  .none {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 0 60px;
    font-size: 20px;
    color: var(--muted);
    text-align: center;
  }
  .tool {
    position: absolute;
    inset: 0;
    border-radius: 24px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    font-size: 17px;
    font-weight: 800;
    background: var(--shell-frame);
    color: hsl(var(--h) 65% 40%);
  }
</style>
