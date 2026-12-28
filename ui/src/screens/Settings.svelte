<script lang="ts">
  // Settings, laid out like a console menu: a main menu of categories, each opening a
  // page of uppercase rows with switches, ◀ value ▶ selectors and sliders. Every page is
  // its own stack entry, so B goes back one page and each page remembers its row.
  import { whoPlays } from '../lib/friendList'
  import { friends, showFriends } from '../lib/friends.svelte'
  import { writeText } from '@tauri-apps/plugin-clipboard-manager'
  import { onDestroy, tick } from 'svelte'
  import Backdrop from '../components/Backdrop.svelte'
  import Footer from '../components/Footer.svelte'
  import Header from '../components/Header.svelte'
  import { api, soundPacks, type SoundPacks, onEdenProgress, onLichiiProgress, onUpdateProgress, type EdenStatus, type LichiiStatus, type ProtonStatus, type Release, type FolderAccess, type Settings, type Status, type PcEmulators, type SecondDisplay, type RommCollection, type StorageInfo, collections } from '../lib/api'
  import { ANDROID, WINDOWS } from '../lib/app'
  import { ago, size } from '../lib/format'
  import { onAction, setWebGamepad, type Action } from '../lib/input'
  import { library, refresh } from '../lib/library.svelte'
  import { ACCENTS, CLOCKS, THEMES, UI_MODES, UI_SCALES, applyLook, cycle, here, look } from '../lib/look.svelte'
  import { applySounds } from '../lib/sounds'
  import { nextPack, packNote } from '../lib/soundPacks'
  import { back, push, type Screen, type SettingsPage } from '../lib/nav.svelte'
  import { downloadCount } from '../lib/play.svelte'
  import { toast } from '../lib/toast.svelte'

  let { entry = $bindable(), onsignout }: { entry: Screen; onsignout: () => void } = $props()

  // svelte-ignore state_referenced_locally
  const page: SettingsPage | undefined = entry.name === 'settings' ? entry.page : undefined

  let status = $state<Status | null>(null)
  let settings = $state<Settings | null>(null)
  let storage = $state<StorageInfo | null>(null)
  let access = $state<FolderAccess | null>(null)
  let release = $state<Release | null>(null)
  let checking = $state(false)
  let installing = $state<string | null>(null)
  let installed = $state(false)
  let eden = $state<EdenStatus | null>(null)
  let edenLatest = $state<string | null>(null)
  let edenInstalling = $state<string | null>(null)
  let lichii = $state<LichiiStatus | null>(null)
  let lichiiLatest = $state<string | null>(null)
  let lichiiInstalling = $state<string | null>(null)
  let lichiiGetting = $state(false)
  // svelte-ignore state_referenced_locally
  let index = $state(entry.index ?? 0)
  let listEl: HTMLElement | undefined = $state()
  let canUp = $state(false)
  let canDown = $state(false)

  $effect(() => {
    entry.index = index
  })

  const TITLES: Record<SettingsPage, string> = {
    library: 'Library & account',
    ready: 'Keep ready',
    appearance: 'Appearance',
    sound: 'Sound',
    saves: 'Saves, BIOS & emulators',
    switch: 'Switch emulator',
    switch2: 'Switch 2 emulator',
    system: 'System',
  }
  const UI_MODE_NOTES: Record<Settings['ui_mode'], string> = {
    library: 'Systems on the left; covers, or a list with details, on the right',
    classic: 'Lists and carousels with a top bar',
    shelves: 'Console style: rows of big tiles for games, systems and tools',
    showcase: 'Console style: game art on top, tabs and a grid of covers below',
  }
  const LEVELS = ['error', 'warn', 'info', 'debug', 'trace']
  const SYSTEMS_VIEWS: { id: Settings['systems_view']; label: string }[] = [
    { id: 'carousel', label: 'Carousel' },
    { id: 'list', label: 'List' },
    { id: 'grid', label: 'Grid' },
  ]

  async function load() {
    ;[status, settings, storage, access] = await Promise.all([
      api.status(),
      api.settings(),
      api.storageAccess().catch(() => null),
      api.folderAccess().catch(() => null),
    ])
  }
  load()

  let lists = $state.raw<RommCollection[]>([])
  if (page === 'ready')
    collections
      .list()
      .then((l) => (lists = l.filter((c) => !c.is_favorite)))
      .catch(() => {})

  function readyRows(s: Settings): Row[] {
    const row = (id: string, label: string, note?: string): Row => ({
      kind: 'toggle',
      label,
      note,
      on: s.keep_ready.includes(id),
      set: (on) => patch({ keep_ready: on ? [...s.keep_ready, id] : s.keep_ready.filter((x) => x !== id) }),
    })
    return [
      row('playing', 'Now playing', `New games in a list you switch on are downloaded to this ${here()} by themselves, while they fit`),
      row('backlog', 'Backlog'),
      row('favourites', 'Favourites', 'Finished games are skipped, and a game you remove stays removed'),
      ...lists.map((c) => row(`${c.smart ? 'smart' : 'collection'}:${c.id}`, c.name, `${c.rom_ids.length} games`)),
      { kind: 'link', label: 'Storage', note: 'Free space, and removing finished games', run: () => push({ name: 'storage' }) },
    ]
  }

  let displays = $state.raw<{ supported: boolean; count: number } | null>(null)
  if ((page === 'appearance' || page === 'sound') && !ANDROID)
    api
      .displays()
      .then((d) => (displays = d))
      .catch(() => {})

  let packs = $state.raw<SoundPacks | null>(null)
  const loadPacks = () =>
    soundPacks
      .list()
      .then((p) => (packs = p))
      .catch(() => {})
  if (page === 'sound' && !ANDROID) loadPacks()

  async function choosePack(d: 1 | -1) {
    if (!packs || !settings) return
    await patch({ sound_pack: nextPack(packs, settings.sound_pack, d) })
    await loadPacks()
  }

  async function openPacks() {
    try {
      await soundPacks.openFolder()
    } catch (e) {
      toast(String(e), 'error')
    }
  }

  let emulators = $state.raw<PcEmulators | null>(null)
  if (page === 'saves' && WINDOWS)
    api
      .pcEmulators()
      .then((e) => (emulators = e))
      .catch(() => {})

  function emulatorsRow(): Row {
    const e = emulators
    return {
      kind: 'action',
      label: 'Emulators',
      note: e ? `Romulus finds installed ones by itself; ones without an installer can go in ${e.folder}` : undefined,
      value: e ? e.found.join(', ') || 'None found' : 'Looking…',
      run: e
        ? () =>
            toast(
              e.missing.length ? `Not installed: ${e.missing.join(', ')}. You only need the ones for the systems you play.` : 'Every emulator Romulus knows is installed.',
              'info',
              7000,
            )
        : undefined,
    }
  }

  let proton = $state<ProtonStatus | null>(null)
  if (page === 'saves' && !ANDROID && !WINDOWS)
    api
      .protonStatus()
      .then((p) => (proton = p))
      .catch(() => {})

  async function cycleProton(d: 1 | -1) {
    if (!proton?.builds.length) return
    const i = proton.builds.indexOf(proton.chosen ?? '')
    const next = proton.builds[(i + d + proton.builds.length) % proton.builds.length]
    // The first is the preferred one: store none, so a newer build is used once Steam has it.
    await patch({ proton: next === proton.builds[0] ? '' : next })
    proton = { ...proton, chosen: next }
  }

  async function loadEden() {
    eden = await api.edenStatus().catch(() => null)
  }
  if (page === 'switch') {
    loadEden()
    api
      .edenLatest()
      .then((v) => (edenLatest = v))
      .catch(() => {})
  }

  async function installEden() {
    if (edenInstalling || eden?.installing) return
    edenInstalling = 'Starting…'
    const off = await onEdenProgress((p) => {
      edenInstalling = p.stage === 'unpacking' ? 'Unpacking…' : `${Math.floor((p.done / p.total) * 100)}%`
    })
    try {
      const v = await api.installEden()
      toast(`Eden ${v} is installed and RetroDECK starts Switch games with it.`)
    } catch (e) {
      toast(`Could not install Eden: ${e}`, 'error', 7000)
    } finally {
      off()
      edenInstalling = null
      await loadEden()
    }
  }

  async function useEden() {
    try {
      await api.useEden()
      toast('RetroDECK now starts Switch games with Eden.')
    } catch (e) {
      toast(String(e), 'error')
    }
    await loadEden()
  }

  async function loadLichii() {
    lichii = await api.lichiiStatus().catch(() => null)
  }
  if (page === 'switch2') {
    loadLichii()
    api
      .lichiiLatest()
      .then((v) => (lichiiLatest = v))
      .catch(() => {})
  }

  async function installLichii() {
    if (lichiiInstalling || lichii?.installing) return
    lichiiInstalling = 'Starting…'
    const off = await onLichiiProgress((p) => {
      lichiiInstalling = p.stage === 'unpacking' ? 'Unpacking…' : `${Math.floor((p.done / p.total) * 100)}%`
    })
    try {
      const v = await api.installLichii()
      toast(`Lichii ${v} is installed. Romulus starts Switch 2 games with it.`)
    } catch (e) {
      toast(`Could not install Lichii: ${e}`, 'error', 7000)
    } finally {
      off()
      lichiiInstalling = null
      await loadLichii()
    }
  }

  async function getLichiiFiles() {
    if (lichiiGetting) return
    lichiiGetting = true
    try {
      const n = await api.lichiiFiles()
      await loadLichii()
      if (lichii?.keys && lichii.firmware) toast('Lichii has its keys and firmware.')
      else if (n) toast('Got some of the files; the rest aren’t in RomM’s Switch BIOS files.', 'error', 7000)
      else toast('No keys or firmware found in RomM’s Switch BIOS files.', 'error', 7000)
    } catch (e) {
      toast(`Could not get keys and firmware: ${e}`, 'error', 7000)
    } finally {
      lichiiGetting = false
    }
  }

  // Android: back from the system settings page (storage access, installing apps).
  const onVisible = () => {
    if (document.visibilityState === 'visible') load()
  }
  document.addEventListener('visibilitychange', onVisible)
  // Back from the file manager.
  const onFocus = () => page === 'sound' && !ANDROID && loadPacks()
  window.addEventListener('focus', onFocus)
  onDestroy(() => window.removeEventListener('focus', onFocus))
  onDestroy(() => document.removeEventListener('visibilitychange', onVisible))

  async function patch(p: Partial<Settings>) {
    try {
      await api.updateSettings(p)
    } catch (e) {
      toast(String(e), 'error')
      return
    }
    if (p.web_gamepad !== undefined) setWebGamepad(p.web_gamepad)
    applyLook(p)
    applySounds(p)
    await load()
  }

  async function allowStorage() {
    try {
      await api.requestStorageAccess()
      toast('Allow access to all files for Romulus, then come back.', 'info', 7000)
    } catch (e) {
      toast(String(e), 'error')
    }
  }

  async function cycleRomsFolder(d: 1 | -1) {
    if (!storage?.roms || storage.choices.length < 2) return
    const i = storage.choices.indexOf(storage.roms)
    const next = storage.choices[(i + d + storage.choices.length) % storage.choices.length]
    try {
      await api.setRomsFolder(next)
      toast('New downloads go here. Games already downloaded stay where they are.')
      await load()
    } catch (e) {
      toast(String(e), 'error')
    }
  }

  async function checkUpdate() {
    checking = true
    try {
      release = await api.checkUpdate()
      if (!release) toast(`You have the latest version (${status?.version}).`)
    } catch (e) {
      toast(`Could not check for updates: ${e}`, 'error')
    } finally {
      checking = false
    }
  }

  async function installUpdate() {
    if (!release || installing) return
    installing = 'Starting…'
    const off = await onUpdateProgress((done, total) => {
      installing = total ? `${Math.floor((done / total) * 100)}%` : size(done)
    })
    try {
      await api.installUpdate()
      if (WINDOWS) {
        installed = true
        toast(`Version ${release.version} is ready. Press A to install it and restart.`, 'info', 6000)
      } else if (ANDROID) {
        toast(`Android's installer opened: confirm there to update to ${release.version}.`, 'info', 8000)
      } else {
        installed = true
        toast(`Version ${release.version} installed. Press A to restart.`)
      }
    } catch (e) {
      toast(`Update failed: ${e}`, 'error', 6000)
    } finally {
      off()
      installing = null
    }
  }

  let addingToSteam = false
  async function addToSteam() {
    if (addingToSteam || status?.in_steam) return
    addingToSteam = true
    toast('Adding to Steam…')
    try {
      toast(await api.addToSteam(), 'info', 6000)
      await load()
    } catch (e) {
      toast(String(e), 'error', 7000)
    } finally {
      addingToSteam = false
    }
  }

  async function copyFix() {
    if (!access?.read_only.length) return
    if (!access.fix) {
      toast(`Check the folder's owner and permissions: ${access.read_only.map((f) => f.path).join(', ')}`, 'error', 10000)
      return
    }
    try {
      await writeText(access.fix)
      toast('Command copied. Run it in a terminal, then restart Romulus.', 'info', 8000)
    } catch (e) {
      toast(`Could not copy: ${e}`, 'error')
    }
  }

  async function copyDebug() {
    try {
      await writeText(await api.debugInfo())
      toast('Debug info copied to the clipboard.')
    } catch (e) {
      toast(`Could not copy: ${e}`, 'error')
    }
  }

  async function changeRenderer(s: Settings) {
    await patch({ fast_renderer: !s.fast_renderer })
    toast(
      s.fast_renderer
        ? 'Compatible renderer after a restart.'
        : 'Fast renderer after a restart. If the window stays blank, add ROMULUS_RENDERER=compatible %command% to the Steam launch options.',
      'info',
      8000,
    )
  }

  type Row =
    /** Opens a page or screen. */
    | { kind: 'link'; label: string; note?: string; run: () => void }
    | { kind: 'toggle'; label: string; note?: string; on: boolean; set: (on: boolean) => void }
    | { kind: 'select'; label: string; note?: string; value: string; cycle: (d: 1 | -1) => void }
    | { kind: 'slider'; label: string; note?: string; level: number; value: string; cycle: (d: 1 | -1) => void }
    /** Does something; `value` says what or how it stands. */
    | { kind: 'action'; label: string; note?: string; value: string; run?: () => void; danger?: boolean }
    | { kind: 'back'; label: string }

  const sub = (p: SettingsPage) => () => push({ name: 'settings', page: p })
  const desktop = !ANDROID

  function mainRows(st: Status): Row[] {
    const rows: Row[] = [
      { kind: 'link', label: 'Activity', note: friends.playing.length ? `${whoPlays(friends.playing)} playing now` : 'Play stats, who is playing now and RomM notifications', run: () => (friends.playing.length ? showFriends() : push({ name: 'activity' })) },
      { kind: 'link', label: TITLES.library, note: 'Server, sync, downloads, friends and storage', run: sub('library') },
      { kind: 'link', label: TITLES.appearance, note: 'Theme, colour, size, clock and effects', run: sub('appearance') },
      { kind: 'link', label: TITLES.sound, note: desktop ? 'Menu sounds and game music' : 'Menu sounds', run: sub('sound') },
    ]
    rows.push({
      kind: 'link',
      label: desktop ? TITLES.saves : 'Saves',
      note: desktop ? 'Save sync, backups, BIOS files, Switch and Windows games' : 'Save sync and backups',
      run: sub('saves'),
    })
    rows.push(
      { kind: 'link', label: TITLES.system, note: 'Updates, controller, Steam and troubleshooting', run: sub('system') },
      {
        kind: 'action',
        label: 'Sign out',
        note: 'Forget this device’s RomM credentials',
        value: '',
        run: async () => {
          await api.signOut()
          onsignout()
        },
      },
      { kind: 'action', label: `Quit ${st.app_name}`, value: '', run: () => api.quit(), danger: true },
    )
    return rows
  }

  function libraryRows(st: Status, s: Settings): Row[] {
    const rows: Row[] = [
      { kind: 'action', label: 'Server', value: st.server_url ?? 'Not set' },
      {
        kind: 'action',
        label: 'Account',
        value: st.signed_in ? (s.username ? `Signed in as ${s.username}` : 'Paired device') : 'Not signed in',
      },
      {
        kind: 'action',
        label: 'Sync library now',
        note: library.refreshing ? library.progress : `${st.rom_count} games · synced ${ago(library.lastSync ?? st.last_sync_at)}`,
        value: library.refreshing ? 'Syncing…' : '',
        run: () => refresh(),
      },
      {
        kind: 'link',
        label: 'Downloads',
        note: downloadCount() ? `${downloadCount()} running or waiting` : 'None running',
        run: () => push({ name: 'downloads' }),
      },
      {
        kind: 'link',
        label: TITLES.ready,
        note: s.keep_ready.length
          ? `Downloads new games from ${s.keep_ready.length} ${s.keep_ready.length === 1 ? 'list' : 'lists'} by itself`
          : 'Download the games in lists you choose, by itself',
        run: sub('ready'),
      },
      {
        kind: 'toggle',
        label: 'Friend pop-ups',
        note: 'Says when someone else on your RomM server starts a game',
        on: s.friend_alerts,
        set: (on) => patch({ friend_alerts: on }),
      },
      {
        kind: 'toggle',
        label: 'Show what I’m playing',
        note: 'Everyone on your RomM server can see it; takes effect with the next game you start',
        on: s.share_activity,
        set: (on) => patch({ share_activity: on }),
      },
      ...(status?.discord
        ? [
            {
              kind: 'toggle',
              label: 'Show games in Discord',
              note: 'Your Discord status shows the game, its system and how long you’ve played',
              on: s.discord,
              set: (on) => patch({ discord: on }),
            } satisfies Row,
          ]
        : []),
      { kind: 'link', label: 'Storage', note: 'Space used by downloaded games; free some up', run: () => push({ name: 'storage' }) },
    ]
    if (access?.read_only.length) {
      rows.push({
        kind: 'action',
        label: 'Folder access',
        note: `Can't write to ${access.read_only.map((f) => f.path).join(', ')}`,
        value: access.fix ? 'Copy the fix' : 'Show why',
        run: copyFix,
      })
    }
    if (storage?.android) {
      rows.push(
        {
          kind: 'action',
          label: 'Storage access',
          value: storage.granted ? 'Allowed' : 'Allow',
          note: storage.granted ? undefined : 'Needed to download games',
          run: storage.granted ? undefined : allowStorage,
        },
        storage.choices.length > 1
          ? { kind: 'select', label: 'ROMs folder', value: storage.roms ?? '', cycle: cycleRomsFolder }
          : { kind: 'action', label: 'ROMs folder', value: storage.roms ?? '' },
      )
    }
    if (WINDOWS && storage?.choices.length) {
      rows.push(
        storage.choices.length > 1
          ? { kind: 'select', label: 'Games folder', note: 'For new downloads; games already here stay where they are', value: storage.roms ?? '', cycle: cycleRomsFolder }
          : { kind: 'action', label: 'Games folder', value: storage.roms ?? '' },
      )
    }
    return rows
  }

  function appearanceRows(s: Settings): Row[] {
    const label = <T,>(list: { id: T; label: string }[], id: T) => list.find((x) => x.id === id)?.label ?? String(id)
    const rows: Row[] = []
    if (look.can_desktop) {
      rows.push({
        kind: 'toggle',
        label: 'Desktop mode',
        note: 'A window with a launcher layout for mouse and keyboard; off is Big Picture. Gaming Mode always uses Big Picture',
        on: s.desktop_mode,
        set: (on) => patch({ desktop_mode: on }),
      })
    }
    if (displays?.supported)
      rows.push({
        kind: 'select',
        label: 'Second display',
        note:
          displays.count < 2
            ? 'Connect a TV or monitor in Desktop Mode to use both screens'
            : s.second_display === 'off'
              ? 'Romulus on both screens, and Wii U, 3DS and DS games too'
              : `The game on ${s.second_display === 'auto' ? 'the big display' : "the device's own screen"}; the Wii U GamePad, 3DS or DS touch screen, or Romulus on the other`,
        value: { off: 'Off', auto: 'On', swapped: 'On, swapped' }[s.second_display],
        cycle: (d) => {
          const all: SecondDisplay[] = ['off', 'auto', 'swapped']
          return patch({ second_display: all[(all.indexOf(s.second_display) + d + all.length) % all.length] })
        },
      })
    if (displays?.supported && s.second_display !== 'off')
      rows.push({
        kind: 'toggle',
        label: 'Console menu banners',
        note: '3DS, Wii and Wii U games on this device look as in their console’s menu on the big display',
        on: s.banners,
        set: (on) => patch({ banners: on }),
      })
    rows.push(
      {
        kind: 'select',
        label: look.can_desktop ? 'Big Picture interface' : 'Interface',
        note: UI_MODE_NOTES[s.ui_mode],
        value: label(UI_MODES, s.ui_mode),
        cycle: (d) => patch({ ui_mode: cycle(UI_MODES, s.ui_mode, d) }),
      },
      {
        kind: 'select',
        label: 'Theme',
        note: s.theme === 'handheld' ? 'Bright and rounded, like a handheld home menu' : 'Dark, easy on the eyes',
        value: label(THEMES, s.theme),
        cycle: (d) => patch({ theme: cycle(THEMES, s.theme, d) }),
      },
      {
        kind: 'select',
        label: 'Highlight colour',
        value: label(ACCENTS, s.accent),
        cycle: (d) => patch({ accent: cycle(ACCENTS, s.accent, d) }),
      },
    )
    if (desktop) {
      rows.push({
        kind: 'select',
        label: 'UI size',
        value: `${s.ui_scale}%`,
        cycle: (d) => {
          const i = Math.max(0, UI_SCALES.indexOf(s.ui_scale))
          patch({ ui_scale: UI_SCALES[Math.min(UI_SCALES.length - 1, Math.max(0, i + d))] })
        },
      })
    }
    // The others have their own home instead of the systems screen.
    if (s.ui_mode === 'classic') {
      rows.push({
        kind: 'select',
        label: 'Systems screen',
        value: label(SYSTEMS_VIEWS, s.systems_view),
        cycle: (d) => patch({ systems_view: cycle(SYSTEMS_VIEWS, s.systems_view, d) }),
      })
    }
    rows.push({ kind: 'select', label: 'Clock', value: label(CLOCKS, s.clock), cycle: (d) => patch({ clock: cycle(CLOCKS, s.clock, d) }) })
    if (desktop) {
      rows.push({
        kind: 'toggle',
        label: 'Battery and network',
        note: 'In the top bar',
        on: s.status_bar,
        set: (on) => patch({ status_bar: on }),
      })
    }
    rows.push({
      kind: 'toggle',
      label: 'Reduce effects',
      note: 'No screenshot backdrops or animations',
      on: s.reduce_motion,
      set: (on) => patch({ reduce_motion: on }),
    })
    // Desktop mode is always a window.
    if (desktop && !look.desktop) {
      rows.push({ kind: 'toggle', label: 'Fullscreen', on: s.fullscreen, set: (on) => patch({ fullscreen: on }) })
    }
    return rows
  }

  function soundRows(s: Settings): Row[] {
    const rows: Row[] = [
      { kind: 'toggle', label: 'Menu sounds', note: 'Clicks and chimes as you move around and choose', on: s.menu_sounds, set: (on) => patch({ menu_sounds: on }) },
      {
        kind: 'slider',
        label: 'Menu sound volume',
        level: s.menu_sounds_volume / 100,
        value: `${s.menu_sounds_volume}%`,
        cycle: (d) => patch({ menu_sounds_volume: Math.min(100, Math.max(0, s.menu_sounds_volume + d * 10)) }),
      },
    ]
    // Sound files and music are desktop only.
    if (!desktop) return rows
    rows.push({
      kind: 'select',
      label: 'Sound pack',
      note: packNote(packs, s.sound_pack),
      value: s.sound_pack || 'Built-in',
      cycle: choosePack,
    })
    if (packs?.packs.find((p) => p.name === s.sound_pack)?.music)
      rows.push({
        kind: 'toggle',
        label: 'Menu music',
        note: 'The pack’s music, at the music volume; it stops for games and their own music',
        on: s.menu_music,
        set: (on) => patch({ menu_music: on }),
      })
    if (packs)
      rows.push({
        kind: 'action',
        label: 'Sound packs folder',
        // There is no file manager in Gaming Mode.
        note: status?.gaming_mode ? `In Desktop Mode, put a folder for each pack in ${packs.folder}` : packs.folder,
        value: status?.gaming_mode ? '' : 'Open',
        run: status?.gaming_mode ? undefined : openPacks,
      })
    rows.push(
      { kind: 'toggle', label: 'Game music', note: 'Plays a game’s soundtrack on its page, when RomM has one', on: s.music, set: (on) => patch({ music: on }) },
      {
        kind: 'slider',
        label: 'Music volume',
        level: s.music_volume / 100,
        value: `${s.music_volume}%`,
        cycle: (d) => patch({ music_volume: Math.min(100, Math.max(0, s.music_volume + d * 10)) }),
      },
    )
    if (displays?.supported && s.second_display !== 'off' && s.banners)
      rows.push({
        kind: 'toggle',
        label: 'Console menu tunes',
        note: 'Plays a 3DS, Wii or Wii U game’s short tune with its banner, at the music volume',
        on: s.banner_tunes,
        set: (on) => patch({ banner_tunes: on }),
      })
    return rows
  }

  function savesRows(s: Settings): Row[] {
    return [
      { kind: 'toggle', label: 'Save sync', note: desktop ? 'Before and after playing' : 'RetroArch and PPSSPP: when you press Play, and when you come back', on: s.save_sync, set: (on) => patch({ save_sync: on }) },
      { kind: 'link', label: 'Save backups', note: 'Replaced saves and Windows games’ saves; restore one', run: () => push({ name: 'backups' }) },
      ...(desktop
        ? [
            { kind: 'toggle', label: 'Save state sync', note: 'Same emulator only', on: s.state_sync, set: (on) => patch({ state_sync: on }) } satisfies Row,
            { kind: 'link', label: 'BIOS files', note: 'Get BIOS files from RomM', run: () => push({ name: 'bios' }) } satisfies Row,
            ...(WINDOWS
              ? [emulatorsRow()]
              : [
                  { kind: 'link', label: TITLES.switch, note: 'Install Eden into RetroDECK', run: sub('switch') } satisfies Row,
                  { kind: 'link', label: TITLES.switch2, note: 'Install Lichii (experimental)', run: sub('switch2') } satisfies Row,
                  protonRow(),
                ]),
          ]
        : []),
    ]
  }

  function protonRow(): Row {
    if (!proton) return { kind: 'action', label: 'Proton for Windows games', value: 'Checking…' }
    if (!proton.builds.length)
      return {
        kind: 'action',
        label: 'Proton for Windows games',
        note: 'Install "Proton Experimental" from Steam\'s library to play Windows games',
        value: 'Not found',
      }
    return {
      kind: 'select',
      label: 'Proton for Windows games',
      note: proton.chosen === proton.builds[0] ? 'The newest Steam has (GE-Proton first)' : 'Chosen in Settings',
      value: proton.chosen ?? proton.builds[0],
      cycle: cycleProton,
    }
  }

  function switchRows(e: EdenStatus | null): Row[] {
    if (!e) return [{ kind: 'action', label: 'Eden', value: 'Checking…' }]
    if (!e.supported) return [{ kind: 'action', label: 'Eden', note: 'Needs RetroDECK on this device', value: 'Unavailable' }]
    const busy = edenInstalling ?? (e.installing ? 'Installing…' : null)
    const update = e.version && edenLatest && edenLatest !== e.version
    const install: Row = busy
      ? { kind: 'action', label: 'Eden', note: 'Downloading from eden-emu.dev', value: busy }
      : e.version
        ? {
            kind: 'action',
            label: 'Eden',
            note: update ? `Version ${e.version} installed` : 'Installed by Romulus; A reinstalls',
            value: update ? `Update to ${edenLatest}` : `Version ${e.version}`,
            run: installEden,
          }
        : {
            kind: 'action',
            label: 'Eden',
            note: e.present ? 'An Eden from elsewhere is installed; A replaces it (the old one is kept)' : 'Switch emulator, downloaded from eden-emu.dev',
            value: edenLatest ? `Install ${edenLatest}` : 'Install',
            run: installEden,
          }
    const rows: Row[] = [install]
    if (e.present)
      rows.push({
        kind: 'action',
        label: 'Use for Switch games',
        note: 'ES-DE\'s alternative emulator for Switch',
        value: e.chosen ? 'Yes' : 'Set',
        run: e.chosen ? undefined : useEden,
      })
    rows.push(
      { kind: 'action', label: 'Keys', value: e.keys ? 'Present' : 'Missing' },
      { kind: 'action', label: 'Firmware', value: e.firmware ? 'Present' : 'Missing' },
      { kind: 'link', label: 'Get keys and firmware', note: 'From RomM\'s Switch BIOS files', run: () => push({ name: 'bios' }) },
    )
    return rows
  }

  function switch2Rows(l: LichiiStatus | null): Row[] {
    if (!l) return [{ kind: 'action', label: 'Lichii', value: 'Checking…' }]
    if (!l.supported) return [{ kind: 'action', label: 'Lichii', note: 'Needs RetroDECK on a Steam Deck or Linux PC', value: 'Unavailable' }]
    const busy = lichiiInstalling ?? (l.installing ? 'Installing…' : null)
    const update = l.version && lichiiLatest && lichiiLatest !== l.version
    const install: Row = busy
      ? { kind: 'action', label: 'Lichii', note: 'Downloading from GitHub', value: busy }
      : l.version
        ? {
            kind: 'action',
            label: 'Lichii',
            note: update ? `Version ${l.version} installed` : 'Installed by Romulus; A reinstalls',
            value: update ? `Update to ${lichiiLatest}` : `Version ${l.version}`,
            run: installLichii,
          }
        : {
            kind: 'action',
            label: 'Lichii',
            note: 'Experimental Switch 2 emulator, downloaded from GitHub',
            value: lichiiLatest ? `Install ${lichiiLatest}` : 'Install',
            run: installLichii,
          }
    return [
      install,
      { kind: 'action', label: 'Keys', value: l.keys ? 'Present' : 'Missing' },
      { kind: 'action', label: 'Firmware', value: l.firmware ? 'Present' : 'Missing' },
      {
        kind: 'action',
        label: 'Get keys and firmware',
        note: 'The same files as the Switch, from Eden or RomM',
        value: lichiiGetting ? 'Getting…' : l.keys && l.firmware ? 'Done' : 'Get',
        run: l.keys && l.firmware ? undefined : getLichiiFiles,
      },
    ]
  }

  function systemRows(st: Status, s: Settings): Row[] {
    const update: Row = installed
      ? { kind: 'action', label: 'Update', value: 'Restart to finish', run: () => api.restartApp() }
      : release
        ? {
            kind: 'action',
            label: 'Update',
            note: st.updatable || ANDROID ? undefined : 'Updates only work in the AppImage or Flatpak',
            value: installing ? `Installing ${installing}` : `Install ${release.version}`,
            run: installUpdate,
          }
        : { kind: 'action', label: 'Check for updates', note: `Version ${st.version}`, value: checking ? 'Checking…' : '', run: checkUpdate }
    const rows: Row[] = [
      update,
      { kind: 'toggle', label: 'Check for updates on start', on: s.check_updates, set: (on) => patch({ check_updates: on }) },
    ]
    if (desktop) {
      rows.push(
        {
          kind: 'select',
          label: 'Controller input',
          note: s.web_gamepad ? 'Fallback for controllers the native input misses' : 'Recommended',
          value: s.web_gamepad ? 'Browser' : 'Native',
          cycle: () => patch({ web_gamepad: !s.web_gamepad }),
        },
        ...(WINDOWS
          ? []
          : ([
            {
              kind: 'select',
              label: 'Renderer',
              note: 'Applies after a restart',
              value: s.fast_renderer ? 'Fast' : 'Compatible',
              cycle: () => changeRenderer(s),
            },
            {
              kind: 'action',
              label: 'Add to Steam',
              note: st.in_steam ? undefined : st.gaming_mode ? 'Do this once from Desktop Mode' : 'One shortcut for Romulus; restarts Steam',
              value: st.in_steam ? 'Done' : '',
              run: addToSteam,
            },
            ] satisfies Row[])),
      )
    }
    rows.push(
      {
        kind: 'select',
        label: 'Log level',
        value: s.log_level,
        cycle: (d) => patch({ log_level: LEVELS[(LEVELS.indexOf(s.log_level) + d + LEVELS.length) % LEVELS.length] }),
      },
      { kind: 'action', label: 'Copy debug info', note: 'Versions, paths and recent log lines', value: '', run: copyDebug },
    )
    return rows
  }

  const rows = $derived.by<Row[]>(() => {
    if (!status || !settings) return []
    let rows: Row[]
    switch (page) {
      case 'library':
        rows = libraryRows(status, settings)
        break
      case 'ready':
        rows = readyRows(settings)
        break
      case 'appearance':
        rows = appearanceRows(settings)
        break
      case 'sound':
        rows = soundRows(settings)
        break
      case 'saves':
        rows = savesRows(settings)
        break
      case 'switch':
        rows = switchRows(eden)
        break
      case 'switch2':
        rows = switch2Rows(lichii)
        break
      case 'system':
        rows = systemRows(status, settings)
        break
      default:
        return mainRows(status)
    }
    return [...rows, { kind: 'back', label: 'Back' }]
  })

  const title = $derived(page ? TITLES[page] : 'Main menu')

  function updateArrows() {
    if (!listEl) return
    canUp = listEl.scrollTop > 2
    canDown = listEl.scrollTop + listEl.clientHeight < listEl.scrollHeight - 2
  }

  $effect(() => {
    const el = listEl?.children[index] as HTMLElement | undefined
    void rows.length
    el?.scrollIntoView({ block: 'nearest' })
    tick().then(updateArrows)
  })

  function activate(r: Row | undefined) {
    if (!r) return
    switch (r.kind) {
      case 'link':
        r.run()
        break
      case 'toggle':
        r.set(!r.on)
        break
      case 'select':
      case 'slider':
        r.cycle(1)
        break
      case 'action':
        r.run?.()
        break
      case 'back':
        back()
        break
    }
  }

  const off = onAction(({ action }) => {
    const r = rows[index]
    switch (action) {
      case 'up':
        index = (index - 1 + rows.length) % Math.max(rows.length, 1)
        return true
      case 'down':
        index = (index + 1) % Math.max(rows.length, 1)
        return true
      case 'left':
      case 'right': {
        const d = action === 'right' ? 1 : -1
        if (r?.kind === 'select' || r?.kind === 'slider') r.cycle(d)
        else if (r?.kind === 'toggle') r.set(d === 1)
        return true
      }
      case 'a':
        activate(r)
        return true
      case 'start':
        return true
    }
    return false
  })
  onDestroy(off)

  /** With a mouse or a finger: the arrows step their way, a slider towards the click. */
  function stepAt(part: Element, x: number): 1 | -1 {
    const kind = part.getAttribute('data-step')
    if (kind !== 'side') return kind === 'back' ? -1 : 1
    const fill = part.firstElementChild?.getBoundingClientRect()
    return fill && x < fill.right ? -1 : 1
  }

  const hints = $derived.by<[Action, string][]>(() => {
    const r = rows[index]
    const h: [Action, string][] = []
    if (r?.kind === 'select' || r?.kind === 'slider') h.push(['left', 'Choose'])
    if (r?.kind === 'toggle') h.push(['a', 'Toggle'])
    else if (r?.kind === 'link' || r?.kind === 'back' || (r?.kind === 'action' && r.run)) h.push(['a', 'Select'])
    else if (r?.kind === 'select' || r?.kind === 'slider') h.push(['a', 'Next'])
    h.push(['b', 'Back'])
    return h
  })
</script>

<Backdrop hue={220} />
<Header title="Settings" />
<main>
  <section class="panel">
    <div class="head">
      <span class="arrow" class:show={canUp}>▲</span>
      <h2>{title}</h2>
      <span class="arrow" class:show={canDown}>▼</span>
    </div>
    <div class="list" bind:this={listEl} onscroll={updateArrows}>
      {#each rows as row, i (row.label)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row {row.kind}"
          class:focused={i === index}
          class:danger={row.kind === 'action' && row.danger}
          class:inert={row.kind === 'action' && !row.run}
          role="button"
          tabindex="-1"
          onclick={(e) => {
            index = i
            const part = (e.target as Element).closest('[data-step]')
            if (part && (row.kind === 'select' || row.kind === 'slider')) row.cycle(stepAt(part, e.clientX))
            else activate(row)
          }}
        >
          {#if row.kind === 'back'}
            <span class="label">{row.label}</span>
          {:else}
            <span class="text">
              <span class="label">{row.label}</span>
              {#if row.note}<span class="note">{row.note}</span>{/if}
            </span>
            {#if row.kind === 'link'}
              <span class="chev">›</span>
            {:else if row.kind === 'toggle'}
              <span class="switch" class:on={row.on}><span class="knob"></span></span>
            {:else if row.kind === 'select'}
              <span class="select"
                ><span class="tri" data-step="back">◀</span><span class="v">{row.value}</span><span class="tri" data-step="on">▶</span></span
              >
            {:else if row.kind === 'slider'}
              <span class="slider">
                <span class="track" data-step="side"><span class="fill" style:transform="scaleX({row.level})"></span></span>
                <span class="v">{row.value}</span>
              </span>
            {:else if row.value}
              <span class="value">{row.value}</span>
            {/if}
          {/if}
        </div>
      {/each}
    </div>
  </section>
</main>
<Footer {hints} />

<style>
  main {
    position: relative;
    z-index: 1;
    flex: 1;
    min-height: 0;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: 4px 32px 8px;
  }
  .panel {
    width: min(940px, 100%);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--panel);
    border: 1px solid var(--panel-border);
    border-radius: calc(var(--radius) + 6px);
    box-shadow: 0 18px 50px rgb(0 0 0 / 0.35);
    overflow: hidden;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 18px;
    padding: 20px 24px 14px;
    border-bottom: 1px solid rgb(var(--tint) / 0.08);
  }
  h2 {
    margin: 0;
    font-family: var(--font-display);
    font-size: 26px;
    font-weight: 800;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    text-align: center;
  }
  .arrow {
    color: var(--accent);
    font-size: 14px;
    opacity: 0;
    transition: opacity 150ms;
  }
  .arrow.show {
    opacity: 1;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    scrollbar-width: none;
    padding: 6px 0;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    min-height: 58px;
    padding: 8px 28px;
    border-bottom: 1px solid rgb(var(--tint) / 0.05);
    cursor: pointer;
  }
  .row:last-child {
    border-bottom: 0;
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .label {
    font-size: 18px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .note {
    font-size: 13px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row.inert .label {
    color: var(--text-2);
  }
  .row.danger .label {
    color: var(--danger);
  }
  .value,
  .v {
    font-size: 16px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 440px;
  }
  .value {
    text-transform: none;
    color: var(--muted);
  }
  .chev {
    font-size: 28px;
    line-height: 1;
    color: var(--muted);
  }
  .select {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: none;
  }
  .tri {
    /* Easy to hit. */
    padding: 12px;
    margin: -12px;
    font-size: 12px;
    color: var(--accent);
  }
  .switch {
    position: relative;
    flex: none;
    width: 52px;
    height: 28px;
    border-radius: 14px;
    background: rgb(var(--tint) / 0.16);
    transition: background-color 150ms;
  }
  .switch.on {
    background: var(--accent);
  }
  .knob {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.3);
    transition: transform 150ms ease-out;
  }
  .switch.on .knob {
    transform: translateX(24px);
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
  }
  .track {
    width: 220px;
    height: 8px;
    border-radius: 4px;
    background: rgb(var(--tint) / 0.16);
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 150ms ease-out;
  }
  .slider .v {
    width: 52px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .row.back {
    justify-content: center;
  }
  .row.back .label {
    letter-spacing: 0.14em;
  }

  /* Focus: a solid bar in the highlight colour; everything on it turns white. */
  .row.focused {
    background: var(--accent);
    color: var(--on-accent);
  }
  .row.focused .label,
  .row.focused .note,
  .row.focused .value,
  .row.focused .v,
  .row.focused .chev,
  .row.focused .tri {
    color: var(--on-accent);
  }
  .row.focused .note {
    opacity: 0.85;
  }
  .row.focused .switch {
    background: rgb(0 0 0 / 0.22);
  }
  .row.focused .switch.on {
    background: rgb(255 255 255 / 0.4);
  }
  .row.focused .track {
    background: rgb(0 0 0 / 0.22);
  }
  .row.focused .fill {
    background: #fff;
  }

  :global(:root[data-theme='handheld']) .panel {
    box-shadow:
      0 10px 30px rgb(30 40 60 / 0.12),
      inset 0 1px 0 #fff;
  }
  :global(:root[data-theme='handheld']) .row.focused {
    margin: 0 10px;
    padding: 8px 18px;
    border-radius: 14px;
    box-shadow: 0 4px 14px rgb(var(--accent-rgb) / 0.35);
  }
</style>
