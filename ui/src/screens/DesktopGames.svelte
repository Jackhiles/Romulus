<script lang="ts">
  // Desktop mode's library page for one system or collection: a scrolling grid of covers.
  import { onDestroy, untrack } from 'svelte'
  import Tile from '../components/desktop/Tile.svelte'
  import Footer from '../components/Footer.svelte'
  import GamePicker from '../components/GamePicker.svelte'
  import Menu from '../components/Menu.svelte'
  import { columns, rowsInView, scrollToShow } from '../lib/desktop'
  import { isFiltered } from '../lib/filter'
  import { onAction } from '../lib/input'
  import { picker } from '../lib/picker.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { pad } from '../lib/pad.svelte'
  import { openGame } from '../lib/shellData'
  import { GameList } from '../lib/shellGames.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()
  // App only mounts this screen for a 'games' entry.
  const g = $derived(entry as Extract<Screen, { name: 'games' }>)
  // No music: with a mouse, no game has the focus while browsing.
  const list = new GameList(() => g, { music: false })

  const TILE = 150
  const GAP = 20
  const ROW = 244 + 14
  let box: HTMLDivElement | undefined = $state()
  let width = $state(0)
  let height = $state(0)
  let scroll = $state(0)
  const cols = $derived(columns(width, TILE, GAP))
  const total = $derived(Math.ceil(list.roms.length / cols))
  const range = $derived(rowsInView(scroll, height, ROW, total, 1))
  const shown = $derived(list.roms.slice(range[0] * cols, range[1] * cols))

  // Follow the focused game (the controller's, or the one just come back from), but only
  // when it changes: resizing the window must not undo scrolling with the mouse.
  let followed = -1
  $effect(() => {
    const i = list.index
    if (!box || !total || !width || !height || i === followed) return
    followed = i
    const from = untrack(() => scroll)
    const to = scrollToShow(from, height, Math.floor(i / cols) * ROW, ROW)
    if (to !== from) box.scrollTop = to
  })

  let used = $state(false)
  function open(i: number) {
    list.index = i
    // Saved here too: the list's own effect would run after this screen is gone.
    g.index = i
    const r = list.roms[i]
    if (r) openGame(r, list.roms)
  }

  const off = onAction(({ action }) => {
    switch (action) {
      case 'left':
      case 'right':
        used = true
        list.move(action === 'right' ? 1 : -1)
        return true
      case 'up':
      case 'down':
        used = true
        list.move(action === 'down' ? cols : -cols)
        return true
      case 'lb':
      case 'rb':
        list.switchSystem(action === 'rb' ? 1 : -1)
        // The new system gets a fresh screen, which starts from the entry.
        g.index = 0
        g.filter = list.filter
        return true
      case 'lt':
      case 'rt':
        used = true
        list.jumpLetter(action === 'rt' ? 1 : -1, cols * 4)
        return true
      case 'a':
        open(list.index)
        return true
      case 'x':
        list.filterMenu.show()
        return true
      case 'y':
        push({ name: 'search' })
        return true
      case 'start':
        push({ name: 'settings' })
        return true
    }
    return false
  })
  onDestroy(off)
</script>

<div class="head">
  <h1>{g.platformName}</h1>
  <span class="sub">{list.subtitle}</span>
  <span class="space"></span>
  <button onclick={() => (list.sort = list.sort === 'title' ? 'newest' : 'title')}>
    Sort: {list.sort === 'title' ? 'A–Z' : 'Newest'}
  </button>
  <button onclick={() => picker.start()}>Select…</button>
  <button class:on={isFiltered(list.filter)} onclick={() => list.filterMenu.show()}>Filter…</button>
</div>
<div class="grid" bind:this={box} bind:clientHeight={height} onscroll={() => (scroll = box?.scrollTop ?? 0)}>
  <div class="track" style:height="{total * ROW}px" bind:clientWidth={width}>
    {#each shown as r, k (r.id)}
      {@const i = range[0] * cols + k}
      <div class="cell" style:transform="translate({(i % cols) * (TILE + GAP)}px, {Math.floor(i / cols) * ROW}px)">
        <Tile rom={r} focused={(used || pad.active) && i === list.index} onopen={() => open(i)} />
      </div>
    {/each}
  </div>
  {#if !list.roms.length}<p class="none">No games here.</p>{/if}
</div>
{#if picker.on}<GamePicker roms={list.roms} rom={list.rom} />{/if}
{#if pad.active}
  <Footer
    hints={picker.on ? picker.hints : [['a', 'Open'], ['rb', 'Next system'], ['rt', 'Letter'], ['x', 'Sort & filter'], ['y', 'Search'], ['start', 'Settings'], ['b', 'Back']]}
  />
{/if}
{#if list.filterMenu.open}
  <Menu title="Sort & filter" rows={list.filterMenu.rows} onclose={() => (list.filterMenu.open = false)} />
{/if}

<style>
  .head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 18px 26px 12px;
  }
  h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 700;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    color: var(--muted);
    white-space: nowrap;
  }
  .space {
    flex: 1;
  }
  .head button {
    flex: none;
    padding: 7px 14px;
    border: 0;
    border-radius: 6px;
    background: rgb(var(--tint) / 0.07);
    color: var(--text-2);
    cursor: pointer;
  }
  .head button:hover {
    background: rgb(var(--tint) / 0.14);
    color: var(--text);
  }
  .head button.on {
    color: var(--accent);
  }
  .grid {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px 26px 20px;
  }
  .track {
    position: relative;
  }
  .cell {
    position: absolute;
    top: 0;
    left: 0;
  }
  .none {
    color: var(--muted);
  }
</style>
