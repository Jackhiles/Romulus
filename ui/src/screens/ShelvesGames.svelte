<script lang="ts">
  // Console shell "Shelves": one system's games as a single shelf of big covers along the
  // bottom; the focused game's screenshot fills the background and its details sit above.
  import { game, showOnTop } from '../lib/topScreen.svelte'
  import { onDestroy } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import Footer from '../components/Footer.svelte'
  import GameInfo from '../components/GameInfo.svelte'
  import GamePicker from '../components/GamePicker.svelte'
  import Menu from '../components/Menu.svelte'
  import Bar from '../components/shell/Bar.svelte'
  import GameTile from '../components/shell/GameTile.svelte'
  import Shelf from '../components/shell/Shelf.svelte'
  import type { Rom } from '../lib/api'
  import { DEVICE } from '../lib/app'
  import { isCollection } from '../lib/collections'
  import { hueOf } from '../lib/format'
  import { onAction, type Action } from '../lib/input'
  import { picker } from '../lib/picker.svelte'
  import { push, type Screen } from '../lib/nav.svelte'
  import { device, progressText } from '../lib/play.svelte'
  import { GameList } from '../lib/shellGames.svelte'
  import { openGame } from '../lib/shellData'

  let { entry = $bindable() }: { entry: Screen } = $props()
  // App only mounts this screen for a 'games' entry.
  const g = $derived(entry as Extract<Screen, { name: 'games' }>)

  const list = new GameList(() => g)
  showOnTop(() => game(list.rom))
  const PAGE = 5

  const rom = $derived(list.rom)
  const dl = $derived(rom ? device.downloads[rom.id] : undefined)

  const off = onAction(({ action }) => {
    switch (action) {
      case 'left':
      case 'right':
        list.move(action === 'right' ? 1 : -1)
        return true
      case 'lb':
      case 'rb':
        list.move(action === 'rb' ? PAGE : -PAGE)
        return true
      case 'lt':
      case 'rt':
        list.jumpLetter(action === 'rt' ? 1 : -1, PAGE * 4)
        return true
      case 'up':
      case 'down':
        list.switchSystem(action === 'down' ? 1 : -1)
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
    ['down', 'System'],
    ['rb', 'Skip'],
    ['rt', list.sort === 'title' ? 'Letter' : 'Skip more'],
    ['x', 'Sort & filter'],
    ['y', 'Search'],
    ['start', 'Settings'],
    ['b', 'Back'],
  ])
</script>

<div class="screen">
  <Backdrop src={list.focus.shot} hue={hueOf(g.platformSlug)} strength={0.45} />
  <Bar
    title={g.platformName}
    subtitle={list.subtitle}
  />

  <main>
    {#if rom}
      <div class="info">
        {#if isCollection(g.platformId) && list.slugOf[rom.platform_id]}
          <div class="kicker">{list.slugOf[rom.platform_id]}</div>
        {/if}
        <GameInfo title={rom.title} detail={list.focus.detail} lines={3} size="lg" />
        <div class="status">
          {#if dl}
            <span class="chip accent">{progressText(dl)}</span>
          {:else if device.installed.has(rom.id)}
            <span class="chip ok">On this {DEVICE}</span>
          {/if}
        </div>
      </div>
    {:else if list.roms.length === 0}
      <div class="info"><p class="none">No games here.</p></div>
    {/if}

    <div class="row">
      <div class="position">{list.roms.length ? list.index + 1 : 0} / {list.roms.length}</div>
      <Shelf
        items={list.roms}
        index={list.index}
        pitch={204}
        height={236}
        key={(r: Rom) => r.id}
        onpick={(k) => (k === list.index ? rom && openGame(rom, list.roms) : (list.index = k))}
      >
        {#snippet tile(r: Rom, _k: number, focused: boolean)}
          <div class="cell"><GameTile rom={r} {focused} origin="center bottom" /></div>
        {/snippet}
      </Shelf>
    </div>
    {#if list.letter}<div class="letter">{list.letter}</div>{/if}
  </main>

  <Footer hints={picker.on ? picker.hints : hints} />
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
  main {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    overflow: hidden;
    padding: 8px 0 8px 56px;
  }
  .info {
    max-width: 640px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .kicker {
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.18em;
    color: var(--accent);
  }
  .status {
    min-height: 30px;
  }
  .chip {
    display: inline-block;
    padding: 4px 14px;
    border-radius: 999px;
    font-size: 14px;
    font-weight: 700;
  }
  .chip.ok {
    background: rgb(76 175 125 / 0.2);
    color: var(--ok);
  }
  .chip.accent {
    background: rgb(var(--accent-rgb) / 0.2);
    color: var(--accent);
  }
  .none {
    color: var(--muted);
    font-size: 18px;
  }
  .row {
    position: relative;
    padding-top: 30px;
  }
  .position {
    position: absolute;
    top: 0;
    right: 56px;
    color: var(--muted);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }
  .cell {
    width: 176px;
    height: 236px;
  }
  .letter {
    position: absolute;
    left: 50%;
    top: 40%;
    transform: translate(-50%, -50%);
    width: 140px;
    height: 140px;
    border-radius: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 72px;
    font-weight: 800;
    background: rgb(var(--shell-pill-rgb) / 0.88);
    animation: pop 160ms ease-out;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translate(-50%, -50%) scale(0.85);
    }
  }
</style>
