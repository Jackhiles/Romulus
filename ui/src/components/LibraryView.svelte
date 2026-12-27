<script lang="ts">
  // The "Library" interface: a rail of collections and systems on the left, and the
  // chosen one's games on the right, as a wall of covers or as a list with details
  // (Select switches). The games follow the rail's cursor, so there is nothing to open:
  // Right (or A) goes in, Left (or B) comes back out.
  //
  // Flat on purpose: no backdrop pictures, blur or shadows behind the covers, which keeps
  // scrolling smooth on the Deck.
  import { onDestroy, untrack } from 'svelte'
  import { api, music, type Platform, type Rom } from '../lib/api'
  import { DEVICE } from '../lib/app'
  import { isCollection } from '../lib/collections'
  import { size } from '../lib/format'
  import { whoPlays } from '../lib/friendList'
  import { friends, openPlayed, showFriends } from '../lib/friends.svelte'
  import { step } from '../lib/grid'
  import { onAction, type Action } from '../lib/input'
  import { library, refresh } from '../lib/library.svelte'
  import type { GamesScreen } from '../lib/nav.svelte'
  import { push } from '../lib/nav.svelte'
  import { picker } from '../lib/picker.svelte'
  import { device, progressText } from '../lib/play.svelte'
  import { railIndex, railRows, railStep, type RailRow } from '../lib/rail'
  import { openGame, surprise } from '../lib/shellData'
  import { GameList } from '../lib/shellGames.svelte'
  import { TopStatus } from '../lib/topStatus.svelte'
  import Cover from './Cover.svelte'
  import { game, showOnTop, wall } from '../lib/topScreen.svelte'
  import Footer from './Footer.svelte'
  import GameInfo from './GameInfo.svelte'
  import GamePicker from './GamePicker.svelte'
  import Menu, { type MenuRow } from './Menu.svelte'
  import PickMark from './PickMark.svelte'
  import VirtualGrid from './VirtualGrid.svelte'
  import VirtualList from './VirtualList.svelte'

  let { g, systems, home }: { g: GamesScreen; systems: Platform[]; home: boolean } = $props()

  /** Where the Library's layout is kept among the per-system ones. */
  const VIEW_KEY = '*'
  /** The games follow the rail's cursor once it rests this long (ms). */
  const FOLLOW = 130

  // svelte-ignore state_referenced_locally
  let inRail = $state(g.rail ?? false)
  $effect(() => {
    g.rail = inRail
  })
  const list = new GameList(() => g, { music: () => !inRail })
  const status = new TopStatus()

  let view = $state<'covers' | 'list' | null>(null)
  api.settings().then(
    (s) => (view = s.games_view?.[VIEW_KEY] === 'list' ? 'list' : 'covers'),
    () => (view = 'covers'),
  )
  function switchView() {
    view = view === 'list' ? 'covers' : 'list'
    api.setGamesView(VIEW_KEY, view).catch(() => {})
  }

  // ---- the rail ----

  const rows = $derived(railRows(systems))
  // Ahead of the games while the cursor moves.
  // svelte-ignore state_referenced_locally
  let cursor = $state(g.platformId)
  $effect(() => {
    cursor = g.platformId
  })
  const at = $derived(railIndex(rows, cursor))
  let follow: ReturnType<typeof setTimeout> | undefined
  onDestroy(() => clearTimeout(follow))

  function show(p: Platform | undefined, now = false) {
    if (!p) return
    cursor = p.id
    clearTimeout(follow)
    if (now) list.show(p)
    else follow = setTimeout(() => list.show(p), FOLLOW)
  }
  function toGames() {
    show(systems.find((p) => p.id === cursor), true)
    if (list.roms.length || list.loading) inRail = false
  }
  function toRail() {
    inRail = true
    music.stop().catch(() => {})
  }
  function clickRail(i: number) {
    const r = rows[i]
    if (!r || !('platform' in r)) return
    if (!inRail) toRail()
    show(r.platform, true)
  }
  function clickGame(i: number) {
    inRail = false
    list.index = i
  }
  // Picking several games happens among the games.
  $effect(() => {
    if (picker.on) untrack(() => inRail && toGames())
  })
  // Nothing to stand on (a filter, or the last game was removed): back to the rail.
  $effect(() => {
    if (!list.loading && !list.roms.length && !untrack(() => inRail)) inRail = true
  })

  // ---- the games ----

  let cols = $state(1)
  let gridRows = $state(1)
  let listRows = $state(1)
  const rom = $derived(list.rom)
  const detail = $derived(rom && list.focus.detail?.id === rom.id ? list.focus.detail : null)
  const summary = $derived(typeof detail?.data?.summary === 'string' ? detail.data.summary : '')
  showOnTop(() =>
    inRail || !rom
      ? { kind: 'system', name: g.platformName, slug: g.platformSlug, count: list.loading ? null : list.roms.length, covers: wall(list.roms) }
      : game(rom),
  )
  const systemOf = (r: Rom) => (isCollection(g.platformId) ? (list.slugOf[r.platform_id] ?? '') : '')
  const open = (i: number) => list.roms[i] && openGame(list.roms[i], list.roms)

  let menu = $state(false)
  const menuRows = $derived<MenuRow[]>([
    { label: 'Settings', run: () => push({ name: 'settings' }) },
    { label: 'Discover', run: () => push({ name: 'discover' }) },
    { label: 'Surprise me', run: surprise },
    { label: 'Downloads', run: () => push({ name: 'downloads' }) },
    { label: 'Friends', value: friends.playing.length ? `${whoPlays(friends.playing)} playing` : undefined, run: showFriends },
    { label: 'Activity', run: () => push({ name: 'activity' }) },
    { label: library.refreshing ? 'Syncing with RomM…' : 'Sync with RomM', run: () => refresh() },
  ])

  function onRail(action: Action): boolean {
    switch (action) {
      case 'up':
      case 'down':
        show(railStep(rows, cursor, action === 'down' ? 1 : -1))
        return true
      case 'right':
      case 'a':
        toGames()
        return true
      case 'left':
        return true
    }
    return false
  }

  function onGames(action: Action): boolean {
    const n = list.roms.length
    const covers = view === 'covers'
    switch (action) {
      case 'up':
      case 'down':
        if (covers) list.index = step(list.index, action, cols, n)
        else list.move(action === 'down' ? 1 : -1)
        return true
      case 'left':
        if (covers && list.index % cols) list.move(-1)
        else toRail()
        return true
      case 'right':
        if (covers) list.move(1)
        return true
      case 'lt':
      case 'rt':
        list.jumpLetter(action === 'rt' ? 1 : -1, covers ? cols * gridRows : listRows)
        return true
      case 'a':
        open(list.index)
        return true
      case 'b':
        if (!home) return false
        toRail()
        return true
    }
    return false
  }

  const off = onAction(({ action }) => {
    if (inRail ? onRail(action) : onGames(action)) return true
    switch (action) {
      case 'lb':
      case 'rb':
        show(railStep(rows, cursor, action === 'rb' ? 1 : -1), true)
        return true
      case 'select':
        switchView()
        return true
      case 'x':
        list.filterMenu.show()
        return true
      case 'y':
        push({ name: 'search' })
        return true
      case 'start':
        menu = true
        return true
    }
    return false
  })
  onDestroy(off)

  // A large UI size leaves room for the main hints only.
  let width = $state(window.innerWidth)
  const hints = $derived<[Action, string][]>([
    ['a', inRail ? 'Games' : 'Open'],
    ...(inRail || width < 1100 ? [] : ([['rb', 'System'], ['rt', list.sort === 'title' ? 'Letter' : 'Skip']] as [Action, string][])),
    ['select', view === 'list' ? 'Covers' : 'List'],
    ['x', width < 1100 ? 'Filter' : 'Sort & filter'],
    ['y', 'Search'],
    ['start', 'Menu'],
    ...(inRail && home ? [] : ([['b', home ? 'Systems' : 'Back']] as [Action, string][])),
  ])
</script>

<svelte:window bind:innerWidth={width} />

<div class="screen">
  <nav class:active={inRail}>
    <div class="top">
      <span>{status.clock}</span>
      {#if status.battery !== null}
        <span class="dim" class:low={status.battery <= 15 && !status.sys?.charging}>{status.battery}%{status.sys?.charging ? ' ⚡' : ''}</span>
      {/if}
    </div>
    <div class="rail">
      <VirtualList items={rows} bind:index={() => Math.max(at, 0), clickRail} rowHeight={44} onactivate={toGames}>
        {#snippet row(r: RailRow, _i: number, focused: boolean)}
          {#if 'platform' in r}
            <div class="system" class:focused><span class="t">{r.platform.name}</span><span class="n">{r.platform.rom_count}</span></div>
          {:else}
            <div class="heading">{r.heading}</div>
          {/if}
        {/snippet}
      </VirtualList>
    </div>
    {#if friends.playing.length}
      <div class="friends">
        <div class="friends-title">Friends playing</div>
        {#each friends.playing.slice(0, 3) as a (`${a.user_id}:${a.rom_id}`)}
          <button tabindex="-1" onclick={() => openPlayed(a)}>
            <span class="who">{a.username}</span><span class="what">{a.rom_name}</span>
          </button>
        {/each}
        {#if friends.playing.length > 3}
          <button tabindex="-1" onclick={showFriends}><span class="what">{friends.playing.length - 3} more</span></button>
        {/if}
      </div>
    {/if}
    <div class="work">
      {#if status.downloads}Downloading {status.downloads}{:else if library.refreshing}{library.progress || 'Syncing…'}{/if}
    </div>
  </nav>

  <section class:active={!inRail} style:--side={view === 'list' ? '34px' : '48px'}>
    <header>
      <h1>{g.platformName}</h1>
      <span class="dim">{list.loading ? '' : list.subtitle}</span>
      {#if list.roms.length}<span class="dim position">{list.index + 1} of {list.roms.length}</span>{/if}
    </header>

    {#if !list.roms.length}
      {#if !list.loading}<p class="none">No games here.</p>{/if}
    {:else if view === 'covers'}
      <div class="wall">
        <VirtualGrid items={list.roms} bind:index={() => list.index, clickGame} bind:cols bind:rows={gridRows} tileWidth={168} tileHeight={224} gap={20} onactivate={open}>
          {#snippet tile(r: Rom, _i: number, focused: boolean)}
            <Cover path={r.cover_small} title={r.title} focused={focused && !inRail} />
            <PickMark id={r.id} />
            {#if device.installed.has(r.id)}<span class="here on-cover" title="On this {DEVICE}"></span>{/if}
          {/snippet}
        </VirtualGrid>
      </div>
      <div class="caption">
        {#if rom && !inRail}
          <span class="name">{rom.title}</span>
          <span class="dim">{[systemOf(rom), device.downloads[rom.id] ? progressText(device.downloads[rom.id]) : device.installed.has(rom.id) ? `On this ${DEVICE}` : size(rom.size_bytes)].filter(Boolean).join(' · ')}</span>
        {/if}
      </div>
    {:else if view === 'list'}
      <div class="split">
        <div class="titles">
          <VirtualList items={list.roms} bind:index={() => list.index, clickGame} bind:rows={listRows} rowHeight={46} onactivate={open}>
            {#snippet row(r: Rom, _i: number, focused: boolean)}
              <div class="game" class:focused>
                <PickMark id={r.id} inline />
                <span class="t">{r.title}</span>
                {#if systemOf(r)}<span class="n">{systemOf(r)}</span>{/if}
                {#if device.installed.has(r.id)}<span class="here" title="On this {DEVICE}"></span>{/if}
              </div>
            {/snippet}
          </VirtualList>
        </div>
        {#if rom}
          <aside>
            <div class="about">
              <div class="box"><Cover path={rom.cover_large ?? rom.cover_small} fallback={rom.cover_small} title={rom.title} /></div>
              <div class="facts">
                <GameInfo title={rom.title} {detail} lines={0} />
                <span class="dim">{size(rom.size_bytes)}</span>
                {#if device.downloads[rom.id]}
                  <span class="busy">{progressText(device.downloads[rom.id])}</span>
                {:else if device.installed.has(rom.id)}
                  <span class="ok">On this {DEVICE}</span>
                {/if}
              </div>
            </div>
            {#if list.focus.shot}<img class="shot" src={list.focus.shot} alt="" decoding="async" />{/if}
            {#if summary}<p class="summary">{summary}</p>{/if}
          </aside>
        {/if}
      </div>
    {/if}
    {#if list.letter}<div class="letter">{list.letter}</div>{/if}
    <Footer hints={picker.on ? picker.hints : hints} />
  </section>
</div>
{#if picker.on}<GamePicker roms={list.roms} rom={inRail ? undefined : rom} />{/if}
{#if list.filterMenu.open}
  <Menu title="Sort & filter" rows={list.filterMenu.rows} onclose={() => (list.filterMenu.open = false)} />
{/if}
{#if menu}<Menu title="Menu" rows={menuRows} onclose={() => (menu = false)} />{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  nav {
    flex: none;
    width: 264px;
    display: flex;
    flex-direction: column;
    background: var(--surface);
  }
  .top {
    flex: none;
    height: 60px;
    padding: 0 24px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 17px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .rail {
    flex: 1;
    min-height: 0;
  }
  .friends {
    flex: none;
    margin: 0 12px;
    padding: 12px 0 4px;
    border-top: 1px solid rgb(var(--tint) / 0.1);
  }
  .friends-title {
    padding: 0 14px 6px;
    font-size: 13px;
    font-weight: 700;
    color: var(--muted);
  }
  .friends button {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 5px 14px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--text-2);
    font: inherit;
    font-size: 14px;
    text-align: left;
    cursor: pointer;
  }
  .friends button:hover {
    background: rgb(var(--tint) / 0.1);
  }
  .who {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 45%;
    font-weight: 700;
    color: var(--ok);
  }
  .what {
    flex: 1;
    min-width: 0;
  }
  .who,
  .what {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .work {
    flex: none;
    height: 40px;
    padding: 0 24px;
    line-height: 40px;
    font-size: 13px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .system,
  .game,
  .heading {
    height: 100%;
    margin: 0 12px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    gap: 10px;
    border-radius: 8px;
    font-size: 16px;
    color: var(--text-2);
  }
  .heading {
    align-items: flex-end;
    padding-bottom: 8px;
    font-size: 13px;
    font-weight: 700;
    color: var(--muted);
  }
  .t {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .n {
    flex: none;
    font-size: 13px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  /* Where you are, while the cursor is on the other side. */
  .focused {
    background: rgb(var(--tint) / 0.1);
    color: var(--text);
    font-weight: 700;
  }
  .active .focused {
    background: var(--text);
    color: var(--bg);
  }
  .active .focused .n {
    color: inherit;
    opacity: 0.65;
  }
  section {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    flex: none;
    height: 60px;
    /* In line with the covers, or the titles of the list. */
    padding: 0 var(--side);
    display: flex;
    align-items: baseline;
    gap: 14px;
    line-height: 60px;
    white-space: nowrap;
  }
  h1 {
    margin: 0;
    font-size: 24px;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--muted);
    font-size: 15px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }
  .low {
    color: var(--danger);
  }
  .position {
    margin-left: auto;
  }
  .wall {
    flex: 1;
    min-height: 0;
    padding: 0 12px;
  }
  .caption {
    flex: none;
    height: 44px;
    padding: 0 var(--side);
    display: flex;
    align-items: baseline;
    gap: 14px;
    line-height: 44px;
    white-space: nowrap;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 20px;
    font-weight: 700;
  }
  .caption .dim {
    flex: none;
  }
  .here {
    flex: none;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--ok);
  }
  .on-cover {
    position: absolute;
    right: 9px;
    top: 9px;
    z-index: 2;
    width: 14px;
    height: 14px;
    border: 2px solid #fff;
  }
  .split {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .titles {
    flex: 0 0 47%;
    min-width: 0;
    padding-left: 8px;
  }
  aside {
    flex: 1;
    min-width: 0;
    min-height: 0;
    padding: 30px 32px 0 20px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    overflow: hidden;
  }
  .about {
    flex: none;
    display: flex;
    gap: 20px;
  }
  .box {
    flex: none;
    width: 150px;
    height: 200px;
  }
  .facts {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .facts :global(h2) {
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }
  .ok,
  .busy {
    font-size: 15px;
    font-weight: 700;
    color: var(--ok);
  }
  .busy {
    color: var(--accent);
  }
  .shot {
    flex: 0 1 auto;
    width: 100%;
    min-height: 0;
    max-height: 250px;
    aspect-ratio: 16 / 9;
    object-fit: cover;
    border-radius: 8px;
    background: var(--surface);
  }
  .summary {
    flex: none;
    margin: 0;
    font-size: 15px;
    line-height: 1.5;
    color: var(--text-2);
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 5;
    line-clamp: 5;
  }
  .none {
    flex: 1;
    margin: 0;
    padding: 20px var(--side);
    color: var(--muted);
    font-size: 18px;
  }
  .letter {
    position: absolute;
    left: 50%;
    top: 45%;
    transform: translate(-50%, -50%);
    width: 120px;
    height: 120px;
    border-radius: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 64px;
    font-weight: 700;
    background: var(--surface-2);
  }
  /* Large UI sizes: the same screen with fewer pixels. */
  @media (max-width: 1100px) {
    nav {
      width: 212px;
    }
    .box {
      width: 111px;
      height: 148px;
    }
    .facts :global(h2) {
      font-size: 20px;
    }
  }
  @media (max-height: 660px) {
    .shot {
      display: none;
    }
  }
</style>
