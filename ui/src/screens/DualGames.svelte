<script lang="ts">
  // An opened folder of the two-screen interface: one system's or collection's games.
  import { onDestroy } from 'svelte'
  import GameSquare from '../components/dual/GameSquare.svelte'
  import TileWall from '../components/dual/TileWall.svelte'
  import TouchBar from '../components/dual/TouchBar.svelte'
  import Menu from '../components/Menu.svelte'
  import type { Rom } from '../lib/api'
  import { moveOnWall } from '../lib/dual'
  import { dualRows, moreRows } from '../lib/dualRows.svelte'
  import { dispatch, onAction, type Action } from '../lib/input'
  import type { GamesScreen, Screen } from '../lib/nav.svelte'
  import { openGame } from '../lib/shellData'
  import { GameList } from '../lib/shellGames.svelte'
  import { game, showOnTop, wall, wallOnTop } from '../lib/topScreen.svelte'

  let { entry = $bindable() }: { entry: Screen } = $props()
  const g = $derived(entry as GamesScreen)

  const list = new GameList(() => g)
  let cols = $state(1)
  showOnTop(() => game(list.rom))
  wallOnTop(() => wall(list.roms))

  const open = (k: number) => list.roms[k] && openGame(list.roms[k], list.roms)
  const off = onAction(({ action }) => {
    switch (action) {
      case 'up':
      case 'down':
      case 'left':
      case 'right':
        list.index = moveOnWall(list.index, action, dualRows.n, list.roms.length)
        return true
      case 'lt':
      case 'rt':
        list.jumpLetter(action === 'rt' ? 1 : -1, cols * dualRows.n)
        return true
      case 'lb':
      case 'rb':
        list.switchSystem(action === 'rb' ? 1 : -1)
        return true
      case 'a':
        open(list.index)
        return true
      case 'x':
        list.filterMenu.show()
        return true
      case 'select':
        moreRows()
        return true
    }
    return false
  })
  onDestroy(off)

  const press = (action: Action) => dispatch({ action, repeat: false })
</script>

<div class="dual">
  <header>
    <button tabindex="-1" onclick={() => press('lb')}>LB</button>
    <div class="name">
      <h1>{g.platformName}</h1>
      <span>{list.loading ? '' : `${list.roms.length ? `${list.index + 1} of ` : ''}${list.subtitle}`}</span>
    </div>
    <button tabindex="-1" onclick={() => press('rb')}>RB</button>
  </header>
  {#if !list.loading && !list.roms.length}
    <div class="none">No games here.</div>
  {:else}
    {#key `${g.platformId}/${list.sort}`}
      <TileWall items={list.roms} bind:index={list.index} rows={dualRows.n} bind:cols onactivate={open}>
        {#snippet tile(r: Rom)}<GameSquare rom={r} />{/snippet}
      </TileWall>
    {/key}
  {/if}
  {#if list.letter}<div class="letter">{list.letter}</div>{/if}
  <TouchBar
    main={list.rom ? 'Open' : ''}
    title={list.rom?.title}
    left={[['b', 'Back'], ['select', 'Tile size']]}
    right={[['x', 'Sort & filter'], ['rt', list.sort === 'title' ? 'Letter' : 'Skip']]}
  />
</div>
{#if list.filterMenu.open}
  <Menu title="Sort & filter" rows={list.filterMenu.rows} onclose={() => (list.filterMenu.open = false)} />
{/if}

<style>
  .dual {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: radial-gradient(rgb(var(--tint) / 0.06) 1.5px, transparent 1.6px) 0 0 / 22px 22px;
  }
  header {
    flex: none;
    height: 72px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
  }
  header button {
    width: 76px;
    height: 48px;
    border: 0;
    border-radius: 24px;
    font: inherit;
    font-size: 15px;
    font-weight: 800;
    color: var(--text-2);
    background: rgb(var(--tint) / 0.1);
    cursor: pointer;
  }
  .name {
    min-width: 0;
    text-align: center;
  }
  h1 {
    margin: 0;
    font-size: 23px;
    line-height: 1.2;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name span {
    font-size: 14px;
    color: var(--muted);
  }
  .none {
    flex: 1;
    display: grid;
    place-items: center;
    font-size: 20px;
    color: var(--muted);
  }
  .letter {
    position: absolute;
    left: 50%;
    top: 45%;
    width: 150px;
    height: 150px;
    margin: -75px;
    display: grid;
    place-items: center;
    border-radius: 36px;
    font-size: 84px;
    font-weight: 800;
    color: #fff;
    background: rgb(0 0 0 / 0.75);
    pointer-events: none;
  }
</style>
