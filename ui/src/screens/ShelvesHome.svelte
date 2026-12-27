<script lang="ts">
  // Console shell "Shelves" home: rows of big tiles stacked on top of each other. Up and
  // down move between shelves (the focused one slides to the top), left and right along
  // one. Shelves: recently played, on this device, systems and collections, tools.
  import { onDestroy, untrack } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import Footer from '../components/Footer.svelte'
  import Bar from '../components/shell/Bar.svelte'
  import GameTile from '../components/shell/GameTile.svelte'
  import Shelf from '../components/shell/Shelf.svelte'
  import SystemTile from '../components/shell/SystemTile.svelte'
  import ToolTile from '../components/shell/ToolTile.svelte'
  import { music, type Platform, type Rom } from '../lib/api'
  import { APP_NAME, DEVICE } from '../lib/app'
  import { FocusedDetail } from '../lib/details.svelte'
  import { game, showOnTop } from '../lib/topScreen.svelte'
  import { hueOf } from '../lib/format'
  import { onAction, type Action } from '../lib/input'
  import { library, refresh } from '../lib/library.svelte'
  import { device } from '../lib/play.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { clampIndex, greeting, shelfTops } from '../lib/shell'
  import { TOOLS, lastHome, loadHome, openGame, openSystem, runTool, surprise, type HomeData, type Tool } from '../lib/shellData'

  let { entry = $bindable() }: { entry: Screen } = $props()

  type Kind = 'games' | 'systems' | 'tools'
  type Item = { kind: 'game'; rom: Rom } | { kind: 'system'; platform: Platform } | { kind: 'tool'; tool: Tool }
  interface ShelfDef {
    id: string
    label: string
    kind: Kind
    items: Item[]
  }

  /** Per kind: tile size, distance between tiles, and the shelf's whole height. */
  const SIZE: Record<Kind, { w: number; h: number; pitch: number; block: number }> = {
    games: { w: 156, h: 208, pitch: 184, block: 300 },
    systems: { w: 230, h: 150, pitch: 256, block: 240 },
    tools: { w: 112, h: 148, pitch: 146, block: 230 },
  }

  let data = $state.raw<HomeData | null>(lastHome())
  // svelte-ignore state_referenced_locally
  let row = $state(entry.row ?? 0)
  // svelte-ignore state_referenced_locally
  let index = $state(entry.index ?? 0)
  /** Where the cursor was on each shelf, so coming back to one returns there. */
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

  const shelves = $derived.by<ShelfDef[]>(() => {
    if (!data) return []
    const games = (roms: Rom[]): Item[] => roms.map((rom) => ({ kind: 'game', rom }))
    const out: ShelfDef[] = [
      { id: 'recent', label: 'Jump back in', kind: 'games', items: games(data.recent.slice(0, 30)) },
      { id: 'deck', label: `On this ${DEVICE}`, kind: 'games', items: games(data.installed) },
      {
        id: 'library',
        label: 'Library',
        kind: 'systems',
        items: [...data.collections, ...data.systems].map((platform) => ({ kind: 'system', platform })),
      },
      { id: 'tools', label: 'Tools', kind: 'tools', items: TOOLS.map((tool) => ({ kind: 'tool', tool })) },
    ]
    return out.filter((s) => s.items.length > 0)
  })

  // The saved position may point past what is there now.
  const r = $derived(Math.min(row, Math.max(shelves.length - 1, 0)))
  const shelf = $derived(shelves[r])
  const i = $derived(shelf ? Math.min(index, Math.max(shelf.items.length - 1, 0)) : 0)
  const item = $derived(shelf?.items[i])
  const tops = $derived(shelfTops(shelves.map((s) => SIZE[s.kind].block)))

  $effect(() => {
    entry.row = r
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
    return 250
  })

  const caption = $derived.by(() => {
    if (!item) return ''
    if (item.kind === 'game') return item.rom.title
    if (item.kind === 'system') return `${item.platform.name} · ${item.platform.rom_count} games`
    return `${item.tool.label} · ${item.tool.note}`
  })

  function gamesOf(s: ShelfDef): Rom[] {
    return s.items.flatMap((x) => (x.kind === 'game' ? [x.rom] : []))
  }

  function activate(k = i) {
    const it = shelf?.items[k]
    if (!it || !shelf) return
    if (it.kind === 'game') openGame(it.rom, gamesOf(shelf))
    else if (it.kind === 'system') openSystem(it.platform)
    else runTool(it.tool.id)
  }

  function toShelf(next: number) {
    if (!shelf || next === r || next < 0 || next >= shelves.length) return
    pos[shelf.id] = i
    row = next
    index = pos[shelves[next].id] ?? 0
  }

  function pick(s: number, k: number) {
    if (s !== r) toShelf(s)
    else if (k === i) activate(k)
    else index = k
  }

  const off = onAction(({ action }) => {
    const n = shelf?.items.length ?? 0
    switch (action) {
      case 'left':
      case 'right':
        index = clampIndex(i, action === 'right' ? 1 : -1, n)
        return true
      case 'lb':
      case 'rb':
        index = clampIndex(i, action === 'rb' ? 5 : -5, n)
        return true
      case 'up':
      case 'down':
        toShelf(r + (action === 'down' ? 1 : -1))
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
    ['down', 'Shelves'],
    ['rb', 'Skip'],
    ['y', 'Search'],
    ['x', 'Sync'],
    ['start', 'Settings'],
  ])
  const hour = new Date().getHours()
  const total = $derived(data ? data.systems.reduce((s, p) => s + p.rom_count, 0) : 0)
</script>

<div class="screen">
  <Backdrop src={focus.shot} {hue} strength={0.4} />
  <Bar
    title={APP_NAME}
    subtitle={library.refreshing ? '' : `${greeting(hour)}${total ? ` · ${total} games` : ''}`}
    leftTag="LT Discover"
    rightTag="RT Surprise me"
  />

  <main>
    {#if data && shelves.length <= 1}
      <div class="empty">
        {#if library.refreshing}Loading your library…{:else}No games yet. Press <strong>X</strong> to sync with RomM.{/if}
      </div>
    {/if}
    <div class="column" style:transform="translate3d(0, {-(tops[r] ?? 0)}px, 0)">
      {#each shelves as s, si (s.id)}
        {@const size = SIZE[s.kind]}
        <section class:active={si === r} style:height="{size.block}px">
          <h3>
            <span class="label">{s.label}</span>
            {#if si === r && caption}<span class="caption">{caption}</span>{/if}
            {#if si === r}<span class="count">{i + 1} / {s.items.length}</span>{/if}
          </h3>
          <Shelf
            items={s.items}
            index={si === r ? i : (pos[s.id] ?? 0)}
            pitch={size.pitch}
            height={size.h}
            active={si === r}
            key={(x) => (x.kind === 'game' ? `g${x.rom.id}` : x.kind === 'system' ? `s${x.platform.id}` : x.tool.id)}
            onpick={(k) => pick(si, k)}
          >
            {#snippet tile(x: Item, _k: number, focused: boolean)}
              <div class="cell" style:width="{size.w}px" style:height="{size.h}px">
                {#if x.kind === 'game'}
                  <GameTile rom={x.rom} {focused} origin="center bottom" />
                {:else if x.kind === 'system'}
                  <SystemTile platform={x.platform} covers={data?.covers[x.platform.id] ?? []} {focused} />
                {:else}
                  <ToolTile tool={x.tool} {focused} />
                {/if}
              </div>
            {/snippet}
          </Shelf>
        </section>
      {/each}
    </div>
  </main>

  <Footer {hints} />
</div>

<style>
  .screen {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  main {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    padding: 12px 0 0 56px;
  }
  .column {
    transition: transform 320ms cubic-bezier(0.2, 0.8, 0.2, 1);
    will-change: transform;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 14px;
    opacity: 0.6;
    transition: opacity 200ms ease-out;
  }
  section.active {
    opacity: 1;
  }
  h3 {
    margin: 0;
    height: 30px;
    display: flex;
    align-items: baseline;
    gap: 16px;
    padding-right: 56px;
    font-size: 14px;
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
    white-space: nowrap;
  }
  .active .label {
    color: var(--accent);
  }
  .caption {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 22px;
    font-weight: 800;
    letter-spacing: 0;
    text-transform: none;
    color: var(--text);
  }
  .count {
    margin-left: auto;
    font-size: 14px;
    letter-spacing: 0;
    font-variant-numeric: tabular-nums;
  }
  .cell {
    position: relative;
  }
  .empty {
    position: absolute;
    inset: auto 0 40% 0;
    z-index: 2;
    text-align: center;
    font-size: 20px;
    color: var(--muted);
  }
</style>
