<script lang="ts">
  // Console shell "Showcase" home: the focused thing's artwork fills the top half, a tab
  // bar and a grid of framed tiles fill the bottom. LB/RB change tab: recently played,
  // systems, collections, on this device, tools.
  import { onDestroy, untrack } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import Cover from '../components/Cover.svelte'
  import GameInfo from '../components/GameInfo.svelte'
  import VirtualGrid from '../components/VirtualGrid.svelte'
  import GameTile from '../components/shell/GameTile.svelte'
  import Hero from '../components/shell/Hero.svelte'
  import Icon, { type IconName } from '../components/shell/Icon.svelte'
  import SystemTile from '../components/shell/SystemTile.svelte'
  import Tabs from '../components/shell/Tabs.svelte'
  import ToolTile from '../components/shell/ToolTile.svelte'
  import { api, music, type Platform, type Rom } from '../lib/api'
  import { APP_NAME, DEVICE } from '../lib/app'
  import { FocusedDetail } from '../lib/details.svelte'
  import { game, showOnTop } from '../lib/topScreen.svelte'
  import { hueOf } from '../lib/format'
  import { step } from '../lib/grid'
  import { onAction, type Action } from '../lib/input'
  import { library, refresh } from '../lib/library.svelte'
  import { device, progressText } from '../lib/play.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { greeting } from '../lib/shell'
  import { TOOLS, lastHome, loadHome, openGame, openSystem, runTool, surprise, type HomeData, type Tool } from '../lib/shellData'

  let { entry = $bindable() }: { entry: Screen } = $props()

  type Item = { kind: 'game'; rom: Rom } | { kind: 'system'; platform: Platform } | { kind: 'tool'; tool: Tool }
  type Kind = 'games' | 'systems' | 'tools'
  interface Tab {
    id: string
    label: string
    icon: IconName
    hue: number
    kind: Kind
    empty: string
  }

  const TABS: Tab[] = [
    { id: 'recent', label: 'Continue playing', icon: 'home', hue: 255, kind: 'games', empty: 'Games you play show up here.' },
    { id: 'systems', label: 'Systems', icon: 'systems', hue: 205, kind: 'systems', empty: 'No systems yet. Press X to sync with RomM.' },
    { id: 'collections', label: 'Collections', icon: 'star', hue: 45, kind: 'systems', empty: 'Favourites and your RomM collections show up here.' },
    { id: 'deck', label: `On this ${DEVICE}`, icon: 'deck', hue: 160, kind: 'games', empty: 'Games you download show up here.' },
    { id: 'tools', label: 'Tools', icon: 'tools', hue: 350, kind: 'tools', empty: '' },
  ]
  const SIZE: Record<Kind, { w: number; h: number; gap: number }> = {
    games: { w: 138, h: 138, gap: 22 },
    systems: { w: 236, h: 138, gap: 24 },
    tools: { w: 118, h: 150, gap: 30 },
  }

  let data = $state.raw<HomeData | null>(lastHome())
  // svelte-ignore state_referenced_locally
  let tab = $state(Math.min(entry.row ?? 0, TABS.length - 1))
  // svelte-ignore state_referenced_locally
  let index = $state(entry.index ?? 0)
  let cols = $state(1)
  let slugOf = $state<Record<number, string>>({})
  /** Where the cursor was on each tab. */
  const pos: Record<string, number> = {}

  $effect(() => {
    void library.revision
    void device.revision
    let stale = false
    loadHome().then((d) => {
      if (!stale) data = d
    })
    return () => {
      stale = true
    }
  })
  api.platforms().then((ps) => (slugOf = Object.fromEntries(ps.map((p) => [p.id, p.slug.toUpperCase()]))))

  const current = $derived(TABS[tab])
  const items = $derived.by<Item[]>(() => {
    if (!data) return []
    const games = (roms: Rom[]): Item[] => roms.map((rom) => ({ kind: 'game', rom }))
    const systems = (ps: Platform[]): Item[] => ps.map((platform) => ({ kind: 'system', platform }))
    switch (current.id) {
      case 'recent':
        return games(data.recent)
      case 'systems':
        return systems(data.systems)
      case 'collections':
        return systems(data.collections)
      case 'deck':
        return games(data.installed)
      default:
        return TOOLS.map((tool) => ({ kind: 'tool', tool }))
    }
  })
  const i = $derived(Math.min(index, Math.max(items.length - 1, 0)))
  const item = $derived(items[i])

  $effect(() => {
    entry.row = tab
    entry.index = i
  })

  const focus = new FocusedDetail()
  $effect(() => {
    const id = item?.kind === 'game' ? item.rom.id : null
    untrack(() => focus.set(id))
  })
  showOnTop(() => (item?.kind === 'game' ? game(item.rom) : null))
  onDestroy(() => focus.destroy())

  const hue = $derived.by(() => {
    if (item?.kind === 'system') return hueOf(item.platform.slug)
    if (item?.kind === 'tool') return item.tool.hue
    if (item?.kind === 'game') return hueOf(slugOf[item.rom.platform_id] ?? '')
    return current.hue
  })

  function games(): Rom[] {
    return items.flatMap((x) => (x.kind === 'game' ? [x.rom] : []))
  }

  function activate(k = i) {
    const it = items[k]
    if (!it) return
    if (it.kind === 'game') openGame(it.rom, games())
    else if (it.kind === 'system') openSystem(it.platform)
    else runTool(it.tool.id)
  }

  function toTab(d: 1 | -1) {
    pos[current.id] = i
    tab = (tab + d + TABS.length) % TABS.length
    index = pos[TABS[tab].id] ?? 0
  }

  const off = onAction(({ action }) => {
    switch (action) {
      case 'up':
      case 'down':
      case 'left':
      case 'right':
        index = step(i, action, cols, items.length)
        return true
      case 'lb':
      case 'rb':
        toTab(action === 'rb' ? 1 : -1)
        return true
      case 'a':
        activate()
        return true
      case 'y':
        push({ name: 'search' })
        return true
      case 'x':
        refresh()
        return true
      case 'lt':
        push({ name: 'discover' })
        return true
      case 'rt':
        surprise()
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

  const hints = $derived<[Action, string][]>([
    ['a', item?.kind === 'game' ? 'Details' : item?.kind === 'tool' ? item.tool.label : 'Open'],
    ['rb', 'Tab'],
    ['y', 'Search'],
    ['x', 'Sync'],
    ['start', 'Settings'],
  ])
  const hour = new Date().getHours()
  const total = $derived(data ? data.systems.reduce((s, p) => s + p.rom_count, 0) : 0)
</script>

<div class="screen">
  <Backdrop {hue} strength={0} />
  <Hero
    src={focus.shot}
    {hue}
    title={APP_NAME}
    subtitle={library.refreshing ? '' : `${greeting(hour)}${total ? ` · ${total} games` : ''}`}
    leftTag="LT Discover"
    rightTag="RT Surprise me"
    {hints}
  >
    {#if item?.kind === 'game'}
      {@const dl = device.downloads[item.rom.id]}
      {#if slugOf[item.rom.platform_id]}<div class="kicker">{slugOf[item.rom.platform_id]}</div>{/if}
      <GameInfo title={item.rom.title} detail={focus.detail} lines={0} size="lg" />
      {#if dl}<div class="note accent">{progressText(dl)}</div>
      {:else if device.installed.has(item.rom.id)}<div class="note ok">On this {DEVICE}</div>{/if}
    {:else if item?.kind === 'system'}
      <div class="kicker">{item.platform.id < 0 ? 'Collection' : item.platform.slug.toUpperCase()}</div>
      <h2>{item.platform.name}</h2>
      <div class="note">{item.platform.rom_count} {item.platform.rom_count === 1 ? 'game' : 'games'}</div>
    {:else if item?.kind === 'tool'}
      <div class="tool-title"><Icon name={item.tool.icon} size={40} /><h2>{item.tool.label}</h2></div>
      <div class="note">{item.tool.note}</div>
    {:else if data}
      <h2>{current.label}</h2>
      <div class="note">{current.empty}</div>
    {/if}
    {#snippet aside()}
      {#if item?.kind === 'system'}
        <div class="fan">
          {#each (data?.covers[item.platform.id] ?? []).slice(0, 4) as c, k (c)}
            <div class="fan-cover" style:transform="translateX({k * -70}px) rotate({(k - 1.5) * 5}deg)" style:z-index={4 - k}>
              <Cover path={c} title="" />
            </div>
          {/each}
        </div>
      {/if}
    {/snippet}
  </Hero>

  <div class="lower">
    <Tabs tabs={TABS} index={tab} label={current.label} />
    <div class="grid">
      {#if items.length}
        {@const size = SIZE[current.kind]}
        {#key current.id}
          <VirtualGrid {items} index={i} bind:cols tileWidth={size.w} tileHeight={size.h} gap={size.gap} onactivate={activate}>
            {#snippet tile(x: Item, _k: number, focused: boolean)}
              {#if x.kind === 'game'}
                <GameTile rom={x.rom} {focused} />
              {:else if x.kind === 'system'}
                <SystemTile platform={x.platform} covers={data?.covers[x.platform.id] ?? []} {focused} />
              {:else}
                <ToolTile tool={x.tool} {focused} />
              {/if}
            {/snippet}
          </VirtualGrid>
        {/key}
      {/if}
    </div>
  </div>
</div>

<style>
  .screen {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .lower {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: rgb(var(--bg-rgb) / 0.55);
  }
  .grid {
    flex: 1;
    min-height: 0;
    padding: 16px 40px 0;
  }
  .kicker {
    font-size: 14px;
    font-weight: 800;
    letter-spacing: 0.18em;
    color: var(--accent);
    margin-bottom: 4px;
  }
  h2 {
    margin: 0;
    font-size: 38px;
    font-weight: 800;
    line-height: 1.1;
  }
  .note {
    margin-top: 8px;
    font-size: 16px;
    color: rgb(255 255 255 / 0.75);
  }
  .note.ok {
    color: var(--ok);
    font-weight: 700;
  }
  .note.accent {
    color: var(--accent);
    font-weight: 700;
  }
  .tool-title {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .fan {
    position: relative;
    width: 150px;
    height: 200px;
  }
  .fan-cover {
    position: absolute;
    inset: 0;
    transform-origin: bottom center;
    box-shadow: 0 10px 24px rgb(0 0 0 / 0.5);
    border-radius: var(--radius);
  }
</style>
