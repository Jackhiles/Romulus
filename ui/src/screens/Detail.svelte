<script lang="ts">
  import { onDestroy, untrack } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import Confirm from '../components/Confirm.svelte'
  import Badge from '../components/Badge.svelte'
  import GamePage from '../components/desktop/GamePage.svelte'
  import SaveIcon from '../components/SaveIcon.svelte'
  import RecompChoice from '../components/RecompChoice.svelte'
  import SaveConflict from '../components/SaveConflict.svelte'
  import Cover from '../components/Cover.svelte'
  import Footer from '../components/Footer.svelte'
  import GameInfo from '../components/GameInfo.svelte'
  import Menu, { type MenuRow } from '../components/Menu.svelte'
  import { NO_USER, nextRating, nextStatus, readUser, stars, statusLabel, userTags, type RomUser } from '../lib/playStatus'
  import {
    achievements,
    api,
    collections,
    romUser,
    music,
    assetUrl,
    type Achievements,
    type CloudSave,
    type FriendGame,
    type RecompStatus,
    type ResumePoint,
    recomps,
    rommSaves,
    social,
    games,
    type InstallStatus,
    type Rom,
    type RomDetail,
    type SaveChoice,
    type SaveSyncStatus,
    type SaveConflict as Conflict,
    type WindowsScreen,
  } from '../lib/api'
  import { gameLine } from '../lib/friendList'
  import { friends } from '../lib/friends.svelte'
  import { DEVICE, WINDOWS } from '../lib/app'
  import { device, progressText, removed, saveMessage, startDownload } from '../lib/play.svelte'
  import DualPage, { type PageAction } from '../components/dual/DualPage.svelte'
  import { saveBadge } from '../lib/saveStatus'
  import { screenshots } from '../lib/details.svelte'
  import { dual, game, showOnTop } from '../lib/topScreen.svelte'
  import { ago, fileTags, hueOf, size } from '../lib/format'
  import { onAction, type Action } from '../lib/input'
  import { here, look } from '../lib/look.svelte'
  import { current, push } from '../lib/nav.svelte'
  import { pad } from '../lib/pad.svelte'
  import { playTarget, recompLine } from '../lib/recomp'
  import { nextScreen, screenLabel } from '../lib/screenSize'
  import { toast } from '../lib/toast.svelte'

  let {
    romId,
    siblings = [],
    surprise = false,
    start = false,
  }: { romId: number; siblings?: number[]; surprise?: boolean; start?: boolean } = $props()

  // svelte-ignore state_referenced_locally
  let id = $state(romId)
  let rom = $state<RomDetail | null>(null)
  let shots = $state<string[]>([])
  let shot = $state(0)
  let status = $state<InstallStatus | null>(null)
  let confirmRemove = $state(false)
  let conflict = $state<Conflict | null>(null)
  let starting = $state(false)
  showOnTop(() => (rom?.id === id ? game(rom) : null))
  let sync = $state<SaveSyncStatus | null>(null)
  /** The save compared with RomM's: undefined while asking. */
  let cloud = $state<CloudSave | 'offline' | null | undefined>(undefined)
  let ra = $state<Achievements | null>(null)
  let versions = $state<Rom[]>([])
  let fav = $state(false)
  let favBusy = $state(false)
  let user = $state<RomUser>({ ...NO_USER })
  let menuOpen = $state(false)
  let winScreen = $state<WindowsScreen | null>(null)
  /** The save state Continue would start from. */
  let resume = $state<ResumePoint | null>(null)
  /** Continue goes on after the save conflict is answered. */
  let resuming = $state(false)
  let confirmResume = $state(false)
  let confirmSplit = $state(false)
  /** Undefined while asking. */
  let recomp = $state<RecompStatus | null | undefined>(undefined)
  let recompAsked: Promise<unknown> = Promise.resolve()
  /** Bumped to look again: RecompLauncher may have installed one meanwhile. */
  let recompCheck = $state(0)
  let chooseRecomp = $state(false)
  /** Offer "Play on two screens" (Gaming Mode with a second display). */
  let twoReady = $state(false)
  let confirmTwo = $state(false)
  let switching = $state(false)
  let history = $state.raw<FriendGame[]>([])
  let similar = $state<Rom[]>([])
  /** Focused game in the "More like this" row; null while the page itself has focus. */
  let simIndex = $state<number | null>(null)

  /** Change the play status on RomM: shown at once, undone if RomM refuses. */
  async function setUser(patch: Partial<RomUser>) {
    const want = id
    const before = user
    user = { ...user, ...patch }
    try {
      const now = readUser(await romUser.set(want, patch))
      if (want === id) user = now
    } catch (e) {
      if (want === id) user = before
      toast(String(e), 'error', 8000)
    }
  }

  const manualPath = $derived(
    rom?.data?.has_manual && typeof rom.data.path_manual === 'string' && rom.data.path_manual
      ? `/assets/romm/resources/${rom.data.path_manual.replace(/^\/+/, '')}`
      : null,
  )

  const menuRows = $derived.by<MenuRow[]>(() => {
    const rows: MenuRow[] = []
    if (resume) rows.push({ label: 'Continue', value: `State from ${ago(resume.at)}`, run: goOn })
    if (recomp?.installed)
      rows.push({
        label: 'Play with',
        value: target === 'ask' ? 'Ask' : target === 'recomp' ? 'Recomp' : 'Emulator',
        cycle: () => playWith(target === 'recomp' ? 'emulator' : 'recomp'),
      })
    else if (recomp?.available) rows.push({ label: 'Native PC version', value: 'Get it', run: getRecomp })
    if (recomp?.installed && recomp.rom === 'spare' && status?.state === 'installed') {
      const { name } = recomp.installed
      const bytes = recomp.rom_bytes
      rows.push({
        label: 'Free up space',
        value: size(bytes),
        run: () => (device.spare = { romId: id, title: rom?.title ?? 'the game', name, bytes }),
      })
    }
    if (twoReady) rows.push({ label: 'Play on two screens', value: switching ? 'Switching…' : 'Start', run: () => (confirmTwo = !switching) })
    rows.push(
      { label: 'Favourite', value: fav ? 'Yes' : 'No', run: toggleFavourite, stay: true },
      { label: 'Now playing', value: user.now_playing ? 'Yes' : 'No', run: () => setUser({ now_playing: !user.now_playing }), stay: true },
      { label: 'Backlog', value: user.backlogged ? 'Yes' : 'No', run: () => setUser({ backlogged: !user.backlogged }), stay: true },
      { label: 'Status', value: statusLabel(user.status), cycle: (d) => setUser({ status: nextStatus(user.status, d) }) },
      { label: 'Your rating', value: stars(user.rating), cycle: (d) => setUser({ rating: nextRating(user.rating, d) }) },
    )
    if (winScreen) rows.push({ label: 'Screen size', value: screenLabel(winScreen), cycle: cycleScreen })
    if (sync?.has_states && rom) {
      const title = rom.title
      const romId = id
      rows.push({ label: 'Save states', value: 'Choose', run: () => push({ name: 'states', romId, title }) })
    }
    if (sync?.syncs && rom) {
      const title = rom.title
      const romId = id
      rows.push({ label: 'Saves on RomM', value: 'Choose', run: () => push({ name: 'saves', romId, title }) })
    }
    if (sync?.shared_card) rows.push({ label: 'Separate PS2 saves', value: 'Set up', run: () => (confirmSplit = true) })
    if (manualPath && rom) {
      const title = rom.title
      const path = manualPath
      rows.push({ label: 'Manual', value: 'Read', run: () => push({ name: 'manual', title, path }) })
    }
    return rows
  })

  $effect(() => {
    const want = id
    collections
      .isFavourite(want)
      .then((f) => {
        if (want === id) fav = f
      })
      .catch(() => {})
  })

  $effect(() => {
    const want = id
    winScreen = null
    if (status?.state !== 'installed' || status.setup) return
    games
      .windowsScreen(want)
      .then((s) => {
        if (want === id) winScreen = s
      })
      .catch(() => {})
  })

  /** A small old game gets the screen it was made for, enlarged to fill this one. */
  async function cycleScreen(d: 1 | -1) {
    if (!winScreen) return
    if (!winScreen.available) {
      toast('Install gamescope to enlarge old games to the full screen.', 'error', 6000)
      return
    }
    const want = id
    const before = winScreen
    const size = nextScreen(before, d)
    winScreen = { ...before, size }
    try {
      await games.setWindowsScreen(want, size)
    } catch (e) {
      if (want === id) winScreen = before
      toast(String(e), 'error', 8000)
    }
  }

  async function toggleFavourite() {
    if (favBusy) return
    favBusy = true
    const want = id
    try {
      const now = await collections.setFavourite(want, !fav)
      if (want === id) fav = now
      toast(now ? 'Added to Favourites' : 'Removed from Favourites')
    } catch (e) {
      toast(String(e), 'error', 8000)
    } finally {
      favBusy = false
    }
  }

  $effect(() => {
    const want = id
    api
      .versions(want)
      .then((v) => {
        // Keep the list while switching between its versions.
        if (want === id && !versions.some((x) => x.id === want)) versions = v
      })
      .catch(() => {})
  })
  const vIndex = $derived(versions.findIndex((v) => v.id === id))

  function switchVersion(delta: number) {
    if (versions.length < 2) return
    const i = vIndex < 0 ? 0 : vIndex
    id = versions[(i + delta + versions.length) % versions.length].id
  }

  $effect(() => {
    const want = id
    similar = []
    simIndex = null
    api
      .similar(want)
      .then((s) => {
        if (want === id) similar = s
      })
      .catch(() => {})
  })

  function openSimilar(i: number) {
    const r = similar[i]
    if (r) push({ name: 'detail', romId: r.id, siblings: similar.map((x) => x.id) })
  }

  // The game's music (kept if it was already playing from the list).
  $effect(() => {
    const want = id
    const t = setTimeout(() => music.preview(want).catch(() => {}), 500)
    return () => clearTimeout(t)
  })

  $effect(() => {
    const want = id
    ra = null
    achievements(want)
      .then((a) => {
        if (want === id) ra = a
      })
      .catch(() => {})
  })

  $effect(() => {
    const want = id
    void device.revision
    sync = null
    cloud = undefined
    resume = null
    twoReady = false
    if (status?.state !== 'installed') return
    api.twoScreens
      .ready(want)
      .then((r) => {
        if (want === id) twoReady = r
      })
      .catch(() => {})
    if (!status.setup)
      games
        .resumePoint(want)
        .then((r) => {
          if (want === id) resume = r
        })
        .catch(() => {})
    games
      .saveCloudCheck(want)
      .then((c) => {
        if (want === id) cloud = c
      })
      .catch(() => {
        if (want === id) cloud = 'offline'
      })
    games
      .saveSyncStatus(want)
      .then((n) => {
        if (want === id) sync = n
      })
      .catch(() => {})
  })

  $effect(() => {
    const want = id
    history = []
    social
      .friendHistory(want)
      .then((h) => {
        if (want === id) history = h
      })
      .catch(() => {})
  })
  const friendLine = $derived(gameLine(id, friends.playing, history, ago))

  $effect(() => {
    const want = id
    void device.revision
    void recompCheck
    recompAsked = recomps
      .status(want)
      .catch(() => null)
      .then((r) => {
        if (want === id) recomp = r
      })
  })
  $effect(() => {
    void id
    recomp = undefined
  })
  const target = $derived(playTarget(status, recomp))
  const recompNote = $derived(recompLine(recomp, target))

  async function playWith(w: 'recomp' | 'emulator') {
    if (!recomp) return
    recomp = { ...recomp, play_with: w }
    try {
      await recomps.setPlayWith(id, w)
    } catch (e) {
      toast(String(e), 'error', 6000)
    }
  }

  async function getRecomp() {
    toast('Opening RecompLauncher…', 'info', 6000)
    device.playingTitle = rom?.title ?? ''
    try {
      await recomps.get(id)
    } catch (e) {
      toast(String(e), 'error', 8000)
    }
  }

  async function playRecomp() {
    if (!rom || starting) return
    starting = true
    device.playingTitle = rom.title
    try {
      await recomps.play(id)
    } catch (e) {
      toast(String(e), 'error', 6000)
    } finally {
      starting = false
    }
  }

  /** Give each PS2 game its own save, so they sync. */
  async function splitCard() {
    confirmSplit = false
    try {
      const r = await rommSaves.splitCard(id)
      const kept = r.skipped.length ? ` ${r.skipped.length} couldn't be copied and stay on the old card.` : ''
      toast(
        `PS2 games have separate saves now${r.saves ? `; ${r.saves} copied` : ''}. The old memory card is still there.${kept}`,
        r.skipped.length ? 'error' : 'info',
        9000,
      )
      device.revision++
    } catch (e) {
      toast(String(e), 'error', 8000)
    }
  }

  // Re-check whenever an install changes (download finished, removed, ...).
  $effect(() => {
    void device.revision
    const want = id
    games
      .status(want)
      .then((s) => {
        if (want === id) status = s
      })
      .catch((e) => toast(String(e), 'error'))
  })
  const progress = $derived(device.downloads[id])
  const busy = $derived(!!progress || status?.state === 'downloading')

  $effect(() => {
    const want = id
    api.rom(want).then((r) => {
      if (want !== id) return
      rom = r
      user = readUser(r?.data?.rom_user)
      shot = 0
      shots = []
      const paths = screenshots(r).slice(0, 8)
      Promise.all(paths.map((p) => assetUrl(p, () => want === id).catch(() => null))).then((urls) => {
        if (want === id) shots = urls.filter((u): u is string => !!u)
      })
    })
  })

  const saves = $derived(
    sync
      ? saveBadge(sync, cloud, { here: here(), ago: (iso) => ago(Date.parse(iso) / 1000), syncing: starting })
      : null,
  )
  /** Something to know about a save that does sync (e.g. a damaged memory card). */
  const saveWarning = $derived(sync?.syncs ? (sync.note ?? '') : '')

  function sibling(delta: number) {
    const i = siblings.indexOf(id)
    const next = i >= 0 ? siblings[i + delta] : undefined
    if (next) id = next
  }

  async function primary() {
    if (!rom || busy || !status) return
    const want = id
    await recompAsked
    if (want !== id || busy || !status) return
    if (target === 'recomp') {
      playRecomp()
    } else if (target === 'ask') {
      chooseRecomp = true
    } else if (status.state === 'installed') {
      play()
    } else if (status.state === 'not_installed') {
      startDownload(id)
    } else if (status.state === 'unavailable') {
      toast(status.reason, 'error', 5000)
    }
  }

  /** Continue from the newest save state. */
  function goOn() {
    if (!resume || starting || busy) return
    if (resume.behind_save) confirmResume = true
    else play(undefined, true)
  }

  /** Start the game. Saves sync first; a conflict asks before anything is launched. */
  async function play(choice?: SaveChoice, fromState = false) {
    if (!rom || starting) return
    conflict = null
    starting = true
    resuming = fromState
    device.playingTitle = rom.title
    try {
      const r = await games.play(id, choice, fromState)
      if (r.state === 'conflict') conflict = r.info
      else {
        const m = saveMessage(r.save, 'before')
        if (m) toast(m, r.save?.startsWith('failed') ? 'error' : 'info', 5000)
        if (r.states) toast(`Restored ${r.states === 1 ? 'a save state' : `${r.states} save states`} from RomM.`, 'info', 5000)
        if (r.warning) toast(r.warning, 'error', 15000)
      }
    } catch (e) {
      toast(String(e), 'error', 6000)
    } finally {
      starting = false
    }
  }

  // Opened to start the game: once, not again when coming back to this page.
  // svelte-ignore state_referenced_locally
  let startNow = start
  $effect(() => {
    if (!startNow || !rom || !status) return
    startNow = false
    const e = current()
    untrack(() => {
      if (e?.name === 'detail') e.start = false
      if (status?.state === 'installed' && !status.setup) primary()
    })
  })

  const dualActions = $derived.by<PageAction[]>(() => {
    const title = rom?.title ?? ''
    const out: PageAction[] = []
    if (resume && !busy) out.push({ label: 'Continue', note: `State from ${ago(resume.at)}`, run: goOn })
    out.push({ label: fav ? '★ Favourite' : '☆ Favourite', on: fav, run: toggleFavourite })
    if (ra) out.push({ label: 'Achievements', note: `${ra.earned} of ${ra.total}`, run: () => push({ name: 'achievements', romId: id, title }) })
    if (sync?.syncs) out.push({ label: 'Saves', note: 'On RomM', run: () => push({ name: 'saves', romId: id, title }) })
    if (sync?.has_states) out.push({ label: 'Save states', run: () => push({ name: 'states', romId: id, title }) })
    if (manualPath) out.push({ label: 'Manual', run: () => manualPath && push({ name: 'manual', title, path: manualPath }) })
    if (versions.length > 1) out.push({ label: 'Version', note: `${vIndex + 1} of ${versions.length}`, run: () => switchVersion(1) })
    if (recomp?.installed)
      out.push({ label: target === 'recomp' ? 'Use emulator' : 'Use recomp', run: () => playWith(target === 'recomp' ? 'emulator' : 'recomp') })
    if (busy) out.push({ label: 'Stop download', danger: true, run: () => games.cancel(id) })
    else if (status?.state === 'installed') out.push({ label: 'Remove', danger: true, run: () => (confirmRemove = true) })
    out.push({ label: 'More', note: 'Status, rating …', run: () => (menuOpen = true) })
    // Two rows fit; these are in the menu as well.
    for (const label of ['Manual', 'Use recomp', 'Use emulator']) {
      const i = out.findIndex((a) => a.label === label)
      if (out.length > 8 && i >= 0) out.splice(i, 1)
    }
    return out
  })

  async function playOnTwo() {
    confirmTwo = false
    switching = true
    toast('Switching to Desktop Mode…', 'info', 20000)
    try {
      await api.twoScreens.switch(id)
    } catch (e) {
      toast(String(e), 'error', 9000)
    } finally {
      switching = false
    }
  }

  async function remove() {
    confirmRemove = false
    try {
      await games.remove(id)
      removed(id)
      toast(`Removed from this ${here()}. Your saves were not touched.`)
    } catch (e) {
      toast(String(e), 'error', 6000)
    }
  }

  const off = onAction(({ action }) => {
    if (simIndex !== null) {
      switch (action) {
        case 'left':
        case 'right':
          simIndex = Math.min(Math.max(simIndex + (action === 'right' ? 1 : -1), 0), similar.length - 1)
          return true
        case 'a':
          openSimilar(simIndex)
          return true
        case 'up':
        case 'b':
          simIndex = null
          return true
        case 'down':
          return true
      }
    }
    switch (action) {
      case 'down':
        if (similar.length) simIndex = 0
        return true
      case 'a':
        primary()
        return true
      case 'x':
        if (busy) games.cancel(id)
        else if (status?.state === 'installed') confirmRemove = true
        return true
      case 'lb':
      case 'rb':
        sibling(action === 'rb' ? 1 : -1)
        return true
      case 'y':
        if (ra && rom) push({ name: 'achievements', romId: id, title: rom.title })
        return true
      case 'lt':
      case 'rt':
        switchVersion(action === 'rt' ? 1 : -1)
        return true
      case 'start':
        if (rom) menuOpen = true
        return true
      case 'select':
        // Opened by "Surprise me": another random game. Continue is in the menu then.
        if (surprise) api.randomRom().then((r) => r && (id = r.id))
        else goOn()
        return true
      case 'left':
      case 'right':
        if (shots.length > 1) shot = (shot + (action === 'right' ? 1 : -1) + shots.length) % shots.length
        return true
    }
    return false
  })
  onDestroy(off)

  const platform = $derived(typeof rom?.data?.platform_display_name === 'string' ? rom.data.platform_display_name : '')
  const primaryLabel = $derived.by(() => {
    if (busy) return 'Downloading…'
    if (target === 'recomp') return '▶ Play recomp'
    if (starting) return 'Syncing save…'
    switch (status?.state) {
      case 'installed':
        return status.setup ? '💿 Install' : '▶ Play'
      case 'not_installed':
        return `⬇ Download${rom && rom.size_bytes >= 1024 ? ` · ${size(rom.size_bytes)}` : ''}`
      case 'unavailable':
        return 'Not available'
      default:
        return '…'
    }
  })

  const hints = $derived.by(() => {
    const h: [Action, string][] = []
    if (simIndex !== null) return [['a', 'Details'], ['right', 'Move'], ['up', 'Back to game']] as [Action, string][]
    if (target === 'recomp' && !busy) {
      h.push(['a', 'Play recomp'])
      if (status?.state === 'installed') h.push(['x', 'Remove'])
    } else if (status?.state === 'installed') h.push(['a', status.setup ? 'Install' : 'Play'], ['x', 'Remove'])
    else if (busy) h.push(['x', progress?.queued ? 'Remove from queue' : 'Stop download'])
    else if (status?.state === 'not_installed') h.push(['a', 'Download'])
    if (shots.length > 1) h.push(['right', 'Screenshots'])
    if (siblings.length > 1) h.push(['rb', 'Next game'])
    if (ra) h.push(['y', 'Achievements'])
    if (versions.length > 1) h.push(['rt', 'Version'])
    if (similar.length) h.push(['down', 'More like this'])
    if (surprise) h.push(['select', 'Another'])
    else if (resume) h.push(['select', 'Continue'])
    if (rom) h.push(['start', 'Menu'])
    h.push(['b', 'Back'])
    return h
  })
</script>

<svelte:window onfocus={() => recompCheck++} />
{#if look.desktop}
  {#if rom}
    {@const r = rom}
    <GamePage
      {rom}
      {platform}
      {shots}
      bind:shot
      {status}
      {busy}
      {progress}
      playLabel={primaryLabel}
      {fav}
      {user}
      {saves}
      saveWarning={target === 'recomp' ? '' : saveWarning}
      statesLine={target === 'recomp' ? '' : (sync?.states ?? '')}
      {friendLine}
      resumeLabel={resume && !starting ? `Continue · ${ago(resume.at)}` : ''}
      onresume={goOn}
      {ra}
      {versions}
      version={vIndex}
      {similar}
      manual={!!manualPath}
      onplay={primary}
      oncancel={() => games.cancel(id)}
      onremove={() => (confirmRemove = true)}
      onfavourite={toggleFavourite}
      onmenu={() => (menuOpen = true)}
      recomp={target === 'recomp'}
      {recompNote}
      recompLabel={recomp?.installed ? (target === 'recomp' ? 'Use emulator' : 'Use recomp') : recomp?.available ? 'Get PC version' : ''}
      onrecomp={() => (recomp?.installed ? playWith(target === 'recomp' ? 'emulator' : 'recomp') : getRecomp())}
      onmanual={() => manualPath && push({ name: 'manual', title: r.title, path: manualPath })}
      onachievements={() => push({ name: 'achievements', romId: id, title: r.title })}
      onversion={switchVersion}
      onsimilar={openSimilar}
    />
  {/if}
{:else if dual.on}
  {#if rom}
    <DualPage
      title={rom.title}
      {platform}
      primary={primaryLabel.replace(/^\S+ (?=Play)/, '').replace('Play', 'Start')}
      note={target === 'recomp' ? recompNote : status?.state === 'unavailable' ? status.reason : versions.length > 1 ? fileTags(rom.fs_name) : ''}
      ready={target === 'recomp' || status?.state === 'installed' || status?.state === 'not_installed'}
      progress={busy ? { share: progress?.total ? progress.done / progress.total : 0, text: progressText(progress ?? { done: 0, total: 0 }) } : null}
      actions={dualActions}
      {similar}
      more={[['x', busy ? 'Stop' : status?.state === 'installed' ? 'Remove' : ''], ['start', 'Menu']].filter((h) => h[1]) as [Action, string][]}
      onprimary={primary}
      onsimilar={openSimilar}
    >
      {#snippet savesLine()}
        <div class="dual-saves">
          {#if saves && target !== 'recomp'}
            <SaveIcon kind={saves.kind} size={28} />
            <span class="saves-label">Cloud save <b class={saves.kind}>{saves.label}</b></span>
            {#if saves.detail}<span class="saves-detail">{saves.detail}</span>{/if}
          {/if}
          {#if saveWarning && target !== 'recomp'}<span class="sync-line warn">{saveWarning}</span>{:else if friendLine}<span class="sync-line">{friendLine}</span>{/if}
        </div>
      {/snippet}
    </DualPage>
  {/if}
{:else}
<div class="detail">
  <Backdrop src={shots[shot] ?? null} hue={hueOf(String(rom?.data?.platform_slug ?? ''))} strength={0.3} />
  {#if rom}
    <div class="body">
      <div class="cover"><Cover path={rom.cover_large ?? rom.cover_small} fallback={rom.cover_small} title={rom.title} /></div>
      <div class="info">
        {#if platform}<div class="platform">{platform}</div>{/if}
        <GameInfo title={rom.title} detail={rom} lines={recompNote ? 5 : 7} size="lg" />
        <!-- Multi-disc games report the size of their small playlist file only. -->
        <div class="file">{rom.fs_name}{rom.size_bytes >= 1024 ? ` · ${size(rom.size_bytes)}` : ''}</div>
        {#if versions.length > 1}
          <div class="version">
            Version {vIndex + 1} of {versions.length}{fileTags(rom.fs_name) ? ` · ${fileTags(rom.fs_name)}` : ''} · LT/RT to switch
          </div>
        {/if}
        <div class="actions">
          {#if busy}
            <div class="progress">
              <div class="bar"><div class="fill" style:transform="scaleX({progress?.total ? progress.done / progress.total : 0})"></div></div>
              <span>{progressText(progress ?? { done: 0, total: 0 })}</span>
            </div>
          {:else}
            <button
              class="play"
              class:disabled={status?.state === 'unavailable' && target !== 'recomp'}
              tabindex="-1"
              onclick={primary}>{primaryLabel}</button
            >
            {#if status?.state === 'installed'}
              <span class="on-device">{resume ? `⧉ Continue from ${ago(resume.at)}` : `On this ${DEVICE}`}</span>
            {/if}
            {#if fav}<span class="fav">★ Favourite</span>{/if}
            {#each userTags(user) as t (t)}<span class="user-tag">{t}</span>{/each}
            {#if status?.state === 'unavailable' && target !== 'recomp'}<span class="reason">{status.reason}</span>{/if}
          {/if}
          {#if shots.length > 1}
            <div class="dots">
              {#each shots as _, i (i)}<span class:on={i === shot}></span>{/each}
            </div>
          {/if}
        </div>
        {#if status?.state === 'installed' && status.setup}
          <div class="sync-line">
            Install runs the installer from the game's discs once, with Proton: click through it with the
            touchscreen or trackpad. After that, Play starts the game.
          </div>
        {/if}
        {#if recompNote}<div class="sync-line">{recompNote}</div>{/if}
        {#if target !== 'recomp'}
          <div class="saves">
            {#if saves}
              <SaveIcon kind={saves.kind} size={34} />
              <div>
                <div class="saves-label">Cloud save <b class={saves.kind}>{saves.label}</b></div>
                {#if saves.detail}<div class="saves-detail">{saves.detail}</div>{/if}
              </div>
            {/if}
          </div>
          {#if saveWarning}<div class="sync-line warn">{saveWarning}</div>{/if}
          {#if sync?.states}<div class="sync-line">{sync.states}</div>{/if}
        {/if}
        {#if friendLine}<div class="sync-line">{friendLine}</div>{/if}
        {#if ra}
          <div class="ra">
            <div class="ra-sum">
              <span class="trophy">🏆</span>
              {ra.earned} of {ra.total} achievements · {ra.points_earned} / {ra.points_total} points
            </div>
            <div class="badges">
              {#each ra.list.slice(0, 12) as a, i (i)}<Badge path={a.badge} size={40} title={a.title} />{/each}
            </div>
          </div>
        {/if}
        {#if similar.length}
          <div class="similar" class:active={simIndex !== null}>
            <div class="similar-title">More like this</div>
            <div class="similar-row">
              <div class="similar-track" style:transform="translateX({-Math.max(0, (simIndex ?? 0) - 4) * 110}px)">
                {#each similar as s, i (s.id)}
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <div
                    class="similar-tile"
                    class:focused={simIndex === i}
                    role="button"
                    tabindex="-1"
                    title={s.title}
                    onclick={() => openSimilar(i)}
                  >
                    <Cover path={s.cover_small} title={s.title} />
                  </div>
                {/each}
              </div>
            </div>
            {#if simIndex !== null && similar[simIndex]}<div class="similar-name">{similar[simIndex].title}</div>{/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>
{/if}
{#if look.desktop ? pad.active : !dual.on}<Footer {hints} />{/if}
{#if conflict && rom}
  <SaveConflict title={rom.title} info={conflict} onchoose={(c) => play(c, resuming)} oncancel={() => (conflict = null)} />
{/if}
{#if chooseRecomp && rom && recomp?.installed}
  <RecompChoice
    title={rom.title}
    name={recomp.installed.name}
    onchoose={(w) => {
      chooseRecomp = false
      playWith(w)
      if (w === 'recomp') playRecomp()
      else play()
    }}
    oncancel={() => (chooseRecomp = false)}
  />
{/if}
{#if confirmResume && rom && resume}
  <Confirm
    title="Continue from an older moment?"
    message={`This save state is from ${ago(resume.at)}, but the game's save is newer. Continuing goes back to the state, and saving in the game then replaces the newer save (Romulus keeps a backup). Play starts from your save instead.`}
    confirm="Continue anyway"
    onconfirm={() => {
      confirmResume = false
      play(undefined, true)
    }}
    oncancel={() => (confirmResume = false)}
  />
{/if}
{#if confirmTwo}
  <Confirm
    title="Play on two screens?"
    message="The Deck switches to Desktop Mode, starts the game on the big display with its second screen on the Deck, and comes back when you quit. Hold View + Menu to quit the game. Anything else that is running closes."
    confirm="Switch and play"
    onconfirm={playOnTwo}
    oncancel={() => (confirmTwo = false)}
  />
{/if}
{#if confirmSplit}
  <Confirm
    title="Give every PS2 game its own save?"
    message="PCSX2 keeps all games on one memory card file, which can't sync per game. Romulus copies the saves to a new card with a folder for each game and tells PCSX2 to use it. The old card is backed up and stays where it is. Close PCSX2 first if it is open."
    confirm="Set up"
    onconfirm={splitCard}
    oncancel={() => (confirmSplit = false)}
  />
{/if}
{#if menuOpen && rom}
  <Menu title={rom.title} rows={menuRows} onclose={() => (menuOpen = false)} />
{/if}
{#if confirmRemove && rom}
  <Confirm
    title="Remove from this {here()}?"
    message={`${rom.title} will be deleted from ${look.desktop || WINDOWS ? 'your games folder' : 'the SD card'}. Your saves and save states stay, and you can download it again any time.${recomp?.installed && recomp.rom === 'needed' ? ` ${recomp.installed.name} still needs this file and won't start or update without it.` : ''}`}
    confirm="Remove"
    onconfirm={remove}
    oncancel={() => (confirmRemove = false)}
  />
{/if}

<style>
  .detail {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .body {
    position: relative;
    z-index: 1;
    height: 100%;
    display: flex;
    gap: 44px;
    padding: 56px 56px 16px;
  }
  .cover {
    flex: none;
    width: 300px;
    height: 400px;
  }
  .info {
    flex: 1;
    min-width: 0;
    max-width: 720px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .platform {
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.18em;
    text-transform: uppercase;
    color: var(--accent);
  }
  .file {
    color: var(--muted);
    font-size: 13px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .actions {
    margin-top: 12px;
    display: flex;
    align-items: center;
    gap: 24px;
  }
  .play {
    padding: 14px 40px;
    font-size: 19px;
    font-weight: 700;
    color: #fff;
    background: var(--accent);
    border: 0;
    border-radius: 12px;
    box-shadow:
      0 0 0 3px var(--bg),
      0 0 0 6px var(--accent);
    cursor: pointer;
  }
  .play.disabled {
    background: rgb(var(--tint) / 0.12);
    box-shadow: none;
    color: var(--muted);
  }
  .ra {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ra-sum {
    color: var(--text-2);
    font-size: 14px;
  }
  .trophy {
    margin-right: 4px;
  }
  .badges {
    display: flex;
    gap: 8px;
    overflow: hidden;
  }
  .version {
    color: var(--accent);
    font-size: 14px;
    font-weight: 600;
  }
  .saves {
    min-height: 42px;
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .dual-saves {
    min-height: 30px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
  }
  .saves-label {
    color: var(--muted);
    font-size: 15px;
  }
  .saves-label b {
    margin-left: 4px;
    color: var(--text-2);
  }
  .saves-label .ok {
    color: var(--ok);
  }
  .saves-label .up,
  .saves-label .down {
    color: var(--accent);
  }
  .saves-label .warn {
    color: var(--danger);
  }
  .saves-detail {
    color: var(--muted);
    font-size: 14px;
  }
  .sync-line {
    min-height: 20px;
    color: var(--muted);
    font-size: 14px;
  }
  .sync-line.warn {
    color: var(--danger);
  }
  .on-device,
  .reason {
    color: var(--muted);
    font-size: 14px;
  }
  .fav {
    color: #f5c451;
    font-size: 14px;
  }
  .user-tag {
    font-size: 13px;
    padding: 2px 10px;
    border-radius: 999px;
    background: rgb(var(--tint) / 0.1);
    color: var(--text-2);
  }
  .progress {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 360px;
    color: var(--text-2);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }
  .bar {
    height: 10px;
    border-radius: 5px;
    background: rgb(var(--tint) / 0.12);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 240ms linear;
  }
  .similar {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    opacity: 0.75;
    transition: opacity 160ms ease-out;
  }
  .similar.active {
    opacity: 1;
  }
  .similar-title {
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .similar.active .similar-title {
    color: var(--accent);
  }
  .similar-row {
    overflow: hidden;
    padding: 12px 10px;
    margin: -6px -6px;
  }
  .similar-track {
    display: flex;
    gap: 14px;
    transition: transform 180ms ease-out;
  }
  .similar-tile {
    flex: none;
    width: 96px;
    height: 128px;
    border-radius: 8px;
    transition: transform 140ms ease-out;
    cursor: pointer;
  }
  .similar-tile.focused {
    transform: scale(1.08);
    box-shadow: 0 0 0 3px var(--accent);
  }
  .similar-name {
    font-size: 14px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dots {
    display: flex;
    gap: 7px;
  }
  .dots span {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: rgb(var(--tint) / 0.25);
  }
  .dots .on {
    background: var(--accent);
  }
</style>
