<script lang="ts">
  // Console shell "Showcase": one system's games. The focused game's screenshot and
  // details fill the top half, a grid of framed covers the bottom. LB/RB switch system.
  import { game, showOnTop } from '../lib/topScreen.svelte'
  import { onDestroy } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import GameInfo from '../components/GameInfo.svelte'
  import GamePicker from '../components/GamePicker.svelte'
  import Menu from '../components/Menu.svelte'
  import VirtualGrid from '../components/VirtualGrid.svelte'
  import GameTile from '../components/shell/GameTile.svelte'
  import Hero from '../components/shell/Hero.svelte'
  import type { Rom } from '../lib/api'
  import { DEVICE } from '../lib/app'
  import { isCollection } from '../lib/collections'
  import { hueOf } from '../lib/format'
  import { page, step } from '../lib/grid'
  import { onAction, type Action } from '../lib/input'
  import { picker } from '../lib/picker.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { device, progressText } from '../lib/play.svelte'
  import { openGame } from '../lib/shellData'
  import { GameList } from '../lib/shellGames.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()
  // App only mounts this screen for a 'games' entry.
  const g = $derived(entry as Extract<Screen, { name: 'games' }>)

  const list = new GameList(() => g)
  showOnTop(() => game(list.rom))
  let cols = $state(1)
  let rows = $state(1)

  const rom = $derived(list.rom)
  const dl = $derived(rom ? device.downloads[rom.id] : undefined)
  const hue = $derived(hueOf(g.platformSlug))

  const off = onAction(({ action }) => {
    const n = list.roms.length
    switch (action) {
      case 'up':
      case 'down':
      case 'left':
      case 'right':
        list.index = step(list.index, action, cols, n)
        return true
      case 'lb':
      case 'rb':
        list.switchSystem(action === 'rb' ? 1 : -1)
        return true
      case 'lt':
      case 'rt':
        if (list.sort === 'title') list.jumpLetter(action === 'rt' ? 1 : -1, 1)
        else list.index = page(list.index, action === 'rt' ? 1 : -1, cols, rows, n)
        return true
      case 'a':
        if (rom) openGame(rom, list.roms)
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

  const hints = $derived<[Action, string][]>([
    ['a', 'Details'],
    ['rb', 'System'],
    ['rt', list.sort === 'title' ? 'Letter' : 'Page'],
    ['x', 'Sort & filter'],
    ['y', 'Search'],
    ['start', 'Settings'],
    ['b', 'Back'],
  ])
</script>

<div class="screen">
  <Backdrop {hue} strength={0} />
  <Hero
    src={list.focus.shot}
    {hue}
    title={g.platformName}
    subtitle={list.subtitle}
    hints={picker.on ? picker.hints : hints}
  >
    {#if rom}
      {#if isCollection(g.platformId) && list.slugOf[rom.platform_id]}
        <div class="kicker">{list.slugOf[rom.platform_id]}</div>
      {/if}
      <GameInfo title={rom.title} detail={list.focus.detail} lines={2} size="lg" />
      {#if dl}<div class="note accent">{progressText(dl)}</div>
      {:else if device.installed.has(rom.id)}<div class="note ok">On this {DEVICE}</div>{/if}
    {:else}
      <h2>{g.platformName}</h2>
      <div class="note">No games here.</div>
    {/if}
  </Hero>

  <div class="lower">
    <div class="strip">
      <span class="tag">LB</span>
      <span class="name">{g.platformName}</span>
      <span class="count">{list.roms.length ? list.index + 1 : 0} / {list.roms.length}</span>
      <span class="tag">RB</span>
    </div>
    <div class="grid">
      {#key g.platformId}
        <VirtualGrid
          items={list.roms}
          index={list.index}
          bind:cols
          bind:rows
          tileWidth={138}
          tileHeight={138}
          gap={22}
          onactivate={(k) => (k === list.index && rom ? openGame(rom, list.roms) : (list.index = k))}
        >
          {#snippet tile(r: Rom, _k: number, focused: boolean)}
            <GameTile rom={r} {focused} />
          {/snippet}
        </VirtualGrid>
      {/key}
    </div>
    {#if list.letter}<div class="letter">{list.letter}</div>{/if}
  </div>
</div>
{#if picker.on}<GamePicker roms={list.roms} rom={list.rom} />{/if}
{#if list.filterMenu.open}
  <Menu title="Sort & filter" rows={list.filterMenu.rows} onclose={() => (list.filterMenu.open = false)} />
{/if}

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
  .strip {
    align-self: center;
    margin-top: 14px;
    display: flex;
    align-items: center;
    gap: 18px;
    height: 46px;
    padding: 0 16px;
    border-radius: 999px;
    background: rgb(var(--shell-pill-rgb) / 0.9);
    border: 2px solid rgb(var(--tint) / 0.16);
    font-weight: 800;
  }
  .name {
    font-size: 17px;
    max-width: 420px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    color: var(--muted);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }
  .tag {
    padding: 1px 7px;
    border-radius: 6px;
    background: var(--text);
    color: var(--bg);
    font-size: 11px;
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
  .letter {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: 140px;
    height: 140px;
    border-radius: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 72px;
    font-weight: 800;
    background: rgb(var(--shell-pill-rgb) / 0.92);
    animation: pop 160ms ease-out;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translate(-50%, -50%) scale(0.85);
    }
  }
</style>
