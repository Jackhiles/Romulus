// Development only: stands in for the Rust backend so the UI can run in a normal
// browser. Enabled by `VITE_MOCK=<fixture url>` with `npm run dev`; never part of a
// build. The fixture is `library.json` ({platforms, roms: [{...row, data}]}) plus
// `assets.json` (server path → file name) and the files under `assets/`.
//
// Keyboard: arrows, Enter (A), Esc (B), x, y, q/e (LB/RB), [/] (LT/RT), Tab (Select),
// F1 (Start).

interface FixtureRom {
  id: number
  platform_id: number
  title: string
  updated_at: string | null
  cover_small: string | null
  data: Record<string, unknown>
  [k: string]: unknown
}

const base = String(import.meta.env.VITE_MOCK).replace(/\/$/, '')
const lib: { platforms: { id: number; slug: string }[]; roms: FixtureRom[] } = await (
  await fetch(`${base}/library.json`)
).json()
const assets: Record<string, string> = await (await fetch(`${base}/assets.json`)).json()

const settings = {
  server_url: 'https://romm.example/',
  username: null,
  log_level: 'info',
  check_updates: false,
  fullscreen: false,
  cover_cache_mb: 4096,
  web_gamepad: false,
  fast_renderer: true,
  save_sync: true,
  state_sync: true,
  music: true,
  music_volume: 40,
  menu_sounds: true,
  menu_sounds_volume: 50,
  sound_pack: '',
  menu_music: true,
  banners: true,
  banner_tunes: true,
  friend_alerts: true,
  share_activity: true,
  discord: false,
  keep_ready: [] as string[],
  systems_view: 'carousel',
  games_view: {} as Record<string, string>,
  theme: 'default',
  accent: 'auto',
  ui_scale: 100,
  clock: 'auto',
  status_bar: true,
  reduce_motion: false,
  ui_mode: 'library',
  desktop_mode: !new URLSearchParams(location.search).has('dual'),
  second_display: 'off',
  proton: null as string | null,
}
/** `?friends=2` in the address: that many friends are playing. */
const playing = () =>
  lib.roms.slice(0, Number(new URLSearchParams(location.search).get('friends') ?? 0)).map((r, i) => ({
    user_id: i + 2,
    username: ['Alex', 'Sam', 'A rather long username', 'Kim', 'Robin'][i % 5],
    rom_id: i === 1 ? -1 : r.id,
    rom_name: r.title,
    platform_name: 'Nintendo 64',
    device_id: `d${i}`,
    device_type: 'romulus',
    started_at: new Date(Date.now() - (i + 1) * 700_000).toISOString(),
    cover: r.cover_small,
    in_library: i !== 1,
    here: false,
    friend: true,
  }))
const sortKey = (t: string) => t.toLowerCase().replace(/^(the|a|an)\s+/, '')
const row = (r: FixtureRom) => {
  const { data: _data, ...rest } = r
  return rest
}

const eden = { supported: true, present: false, version: null as string | null, chosen: false, keys: true, firmware: false, installing: false }
const lichii = { supported: true, present: false, version: null as string | null, keys: false, firmware: false, installing: false }

// Events: listeners registered through `plugin:event|listen`, fired by emit().
const callbacks = new Map<number, (e: unknown) => void>()
const listeners: { event: string; handler: number }[] = []
function emit(event: string, payload: unknown) {
  for (const l of listeners) if (l.event === event) callbacks.get(l.handler)?.({ event, id: 0, payload })
}

const windows = new BroadcastChannel('mock-windows')
windows.onmessage = (e) => emit(e.data.event, e.data.payload)

// Device state: one game starts installed, downloads take a few seconds.
const installed = new Set<number>([lib.roms[0]?.id, lib.roms[5]?.id, lib.roms[9]?.id])
const userData = new Map<number, Record<string, unknown>>()
const conflicted = new Set<number>()
const playWith = new Map<number, string>()
const favourites = new Set<number>([lib.roms[40]?.id, lib.roms[120]?.id].filter((x): x is number => x !== undefined))
const downloading = new Map<number, ReturnType<typeof setInterval>>()

let closeGame = () => {}

const handlers: Record<string, (a: any) => unknown> = {
  install_status: ({ romId }) =>
    downloading.has(romId)
      ? { state: 'downloading' }
      : installed.has(romId)
        ? { state: 'installed', size_bytes: 1, path: '/mock' }
        : { state: 'not_installed' },
  installed_ids: () => [...installed],
  download_rom: ({ romId }) => {
    const total = 700 * 1024 * 1024
    let done = 0
    downloading.set(
      romId,
      setInterval(() => {
        done = Math.min(total, done + total / 16)
        emit('download', { stage: 'progress', rom_id: romId, done, total })
        if (done >= total) {
          clearInterval(downloading.get(romId))
          downloading.delete(romId)
          installed.add(romId)
          emit('download', { stage: 'done', rom_id: romId })
        }
      }, 250),
    )
  },
  cancel_download: ({ romId }) => {
    clearInterval(downloading.get(romId))
    downloading.delete(romId)
    emit('download', { stage: 'cancelled', rom_id: romId })
  },
  remove_rom: ({ romId }) => installed.delete(romId),
  eden_status: () => ({ ...eden }),
  proton_status: () => ({ builds: ['GE-Proton10-4', 'Proton 9.0 (Beta)', 'Proton - Experimental'], chosen: settings.proton ?? 'GE-Proton10-4' }),
  windows_screen: () => null,
  eden_latest: () => '0.2.1',
  install_eden: () =>
    new Promise((resolve) => {
      const total = 67544163
      let done = 0
      eden.installing = true
      const t = setInterval(() => {
        done = Math.min(total, done + total / 12)
        emit('eden-progress', done < total ? { stage: 'downloading', done, total } : { stage: 'unpacking' })
        if (done >= total) {
          clearInterval(t)
          setTimeout(() => {
            Object.assign(eden, { present: true, version: '0.2.1', chosen: true, installing: false })
            resolve('0.2.1')
          }, 600)
        }
      }, 200)
    }),
  lichii_status: () => ({ ...lichii }),
  lichii_latest: () => '2026.12.5',
  install_lichii: () =>
    new Promise((resolve) => {
      const total = 171543032
      let done = 0
      const t = setInterval(() => {
        done = Math.min(total, done + total / 8)
        emit('lichii-progress', done < total ? { stage: 'downloading', done, total } : { stage: 'unpacking' })
        if (done >= total) {
          clearInterval(t)
          Object.assign(lichii, { present: true, version: '2026.12.5', keys: true })
          resolve('2026.12.5')
        }
      }, 200)
    }),
  lichii_files: () => {
    lichii.firmware = true
    return 1
  },
  use_eden: () => {
    eden.chosen = true
  },
  // Every third game has an installed recomp, the one after it one to get.
  recomp_status: ({ romId }) => {
    const r = { id: 'port', name: 'Open Port', on_deck: true }
    const n = romId % 3
    return n === 2 ? null : { installed: n ? null : r, available: n ? r : null, play_with: playWith.get(romId) ?? null, rom: n ? null : 'spare', rom_bytes: 17e9 }
  },
  set_play_with: ({ romId, playWith: w }) => void playWith.set(romId, w),
  get_recomp: () => null,
  remove_spare_rom: () => null,
  keep_rom: () => null,
  play_recomp: ({ romId }) => {
    emit('game', { stage: 'started', rom_id: romId })
    emit('game', { stage: 'preparing', rom_id: romId, message: 'Starting Open Port with RecompLauncher…' })
    setTimeout(() => emit('game', { stage: 'preparing', rom_id: romId, message: null }), 2000)
    setTimeout(() => emit('game', { stage: 'ended', rom_id: romId, duration_ms: 95 * 60000, save: null }), 5000)
    setTimeout(() => emit('game', { stage: 'spare', rom_id: romId, name: 'Open Port', bytes: 17e9 }), 5200)
  },
  resume_point: () => ({ slot: 'Slot 1', at: Math.floor(Date.now() / 1000) - 7200, behind_save: !!(globalThis as { mockBehind?: boolean }).mockBehind }),
  romm_saves: () => [
    { id: 1, file_name: 'Game.srm', slot: 'autosave', emulator: 'retroarch-snes9x', at: 1798300000, size_bytes: 8192, current: true, problem: null },
    { id: 2, file_name: 'Game.srm', slot: 'Slot 1', emulator: 'emulatorjs', at: 1797900000, size_bytes: 8192, current: false, problem: null },
    { id: 3, file_name: 'Game.zip', slot: null, emulator: null, at: 1797000000, size_bytes: 120000, current: false, problem: 'it is for another emulator' },
  ],
  use_romm_save: () => null,
  split_ps2_card: () => ({ saves: 7, skipped: [] }),
  friend_history: ({ romId }) => {
    const now = Math.floor(Date.now() / 1000)
    return lib.roms
      .slice(4, 9)
      .map((r, i) => ({ user_id: (i % 3) + 2, username: ['Alex', 'Sam', 'Kim'][i % 3], rom_id: r.id, rom_name: r.title, platform: 'Arcade', started: now - 90000 * (i + 1) - 4000 * (i + 1), last_seen: now - 90000 * (i + 1), cover: r.cover_small, in_library: true }))
      .filter((g) => romId == null || g.rom_id === romId)
  },
  play_rom: ({ romId, choice }) => {
    // The first play of each game reports a save conflict, to preview the dialog.
    if (!choice && !conflicted.has(romId)) {
      conflicted.add(romId)
      return {
        state: 'conflict',
        info: { local_modified: '2026-11-27T21:14:00Z', server_updated: '2026-11-26T19:28:01', server_device: 'dev' },
      }
    }
    // On two displays it runs until the panel closes it.
    const dual = new URLSearchParams(location.search).has('dual')
    const panel = { controls: ['save_state', 'load_state', 'speed', 'menu', 'screenshot'], pause: true, volume: true }
    emit('game', { stage: 'started', rom_id: romId, ...(dual ? { companion: true, can_quit: true, panel } : {}) })
    closeGame = () => {
      setTimeout(() => emit('game', { stage: 'exited', rom_id: romId }), 1500)
      setTimeout(() => emit('game', { stage: 'ended', rom_id: romId, duration_ms: 95 * 60000, save: 'uploaded' }), 2500)
    }
    if (!dual) closeGame()
    return { state: 'started', save: choice === 'use_server' ? 'downloaded' : null, warning: null }
  },
  close_game: () => closeGame(),
  game_control: () => new Promise((r) => setTimeout(() => r(null), 600)),
  game_pause: () => null,
  game_volume: ({ set }) => set ?? 60,
  collection: ({ kind }) =>
    kind === 'installed'
      ? lib.roms.filter((r) => installed.has(r.id)).map(row)
      : kind === 'playing' || kind === 'backlog'
        ? lib.roms
            .filter((r) => userData.get(r.id)?.[kind === 'playing' ? 'now_playing' : 'backlogged'])
            .map(row)
        : [lib.roms[40], lib.roms[120], lib.roms[200], lib.roms[7]].filter(Boolean).map(row),
  set_rom_user: ({ romId, patch }) => {
    const u = { now_playing: false, backlogged: false, status: null, rating: 0, ...userData.get(romId), ...patch }
    userData.set(romId, u)
    const r = lib.roms.find((x) => x.id === romId)
    if (r) (r.data as Record<string, unknown>).rom_user = u
    return u
  },
  plan_download_all: ({ romIds }) => {
    const ids = (romIds as number[]).filter((id) => !installed.has(id))
    return { rom_ids: ids, bytes: ids.length * 3e8, free_bytes: 4e10, fits: true }
  },
  download_all: ({ romIds }) => (romIds as number[]).length,
  storage: () => ({
    free_bytes: 3.2e10,
    total_bytes: 1e12,
    games: lib.roms
      .filter((r) => installed.has(r.id))
      .map((r, i) => ({ ...row(r), platform: 'Arcade', disk_bytes: 5e8 / (i + 1), installed_at: 1795800000, last_played: i ? null : 1795830000, finished: i > 0 })),
  }),
  downloads: () => [...downloading.keys()].map((id, i) => ({ rom_id: id, title: lib.roms.find((r) => r.id === id)?.title ?? '?', platform: 'Arcade', state: i === 0 ? 'active' : 'queued', done: 1e8, total: 7e8 })),
  versions: () => [],
  romm_collections: () => [
    { id: 1, smart: false, name: 'Favourites', is_favorite: true, rom_ids: [...favourites] },
    { id: 2, smart: false, name: 'Couch co-op', is_favorite: false, rom_ids: [3, 9, 27] },
  ],
  collection_games: ({ id }) =>
    (id === 1 ? lib.roms.filter((r) => favourites.has(r.id)) : [lib.roms[3], lib.roms[9], lib.roms[27]].filter(Boolean)).map(row),
  is_favourite: ({ romId }) => favourites.has(romId),
  set_favourite: ({ romId, on }) => (on ? favourites.add(romId) : favourites.delete(romId), favourites.has(romId)),
  random_rom: () => row(lib.roms[Math.floor(Math.random() * lib.roms.length)]),
  discover: ({ pool }) =>
    lib.roms
      .filter((r) => r.cover_small && (pool !== 'installed' || installed.has(r.id)))
      .map((r) => r.id)
      .sort(() => Math.random() - 0.5),
  // `?banner=/file.scene`: that one for every game (see crates/banner's real_games test).
  game_banner: () => {
    const file = new URLSearchParams(location.search).get('banner')
    return file ? fetch(file).then((r) => r.arrayBuffer()) : new ArrayBuffer(0)
  },
  banner_tune: () => null,
  preview_music: () => false,
  stop_music: () => null,
  play_sound: () => false,
  sound_packs: () => ({
    folder: '/home/me/.local/share/romulus/sound-packs',
    packs: location.search.includes('nopacks') ? [] : [
      { name: 'Arcade', sounds: 6, music: false },
      { name: 'Lounge', sounds: 0, music: true },
      { name: 'Wii', sounds: 4, music: true },
    ],
    broken: settings.sound_pack === 'Wii' ? ['back.ogg'] : [],
  }),
  open_sound_packs: () => null,
  achievements: () => ({ total: 3, earned: 1, earned_hardcore: 0, points_total: 30, points_earned: 10, list: [
    { title: 'Piece Be With You', description: 'Clear the first area', points: 10, badge: null, earned: true, earned_at: '2026-10-09 02:54:14' },
    { title: 'Wise Guy', description: 'Talk to everyone', points: 10, badge: null, earned: false, earned_at: null },
    { title: 'Finisher', description: 'Beat the game', points: 10, badge: null, earned: false, earned_at: null },
  ] }),
  pc_emulators: () => ({ found: ['RetroArch', 'PCSX2'], missing: ['DuckStation', 'PPSSPP', 'Dolphin', 'Cemu', 'RPCS3', 'Eden'], folder: 'C:\\Users\\me\\Romulus\\Emulators' }),
  storage_access: () =>
    /Windows NT/.test(navigator.userAgent)
      ? { android: false, granted: true, roms: 'C:\\Users\\me\\Romulus\\roms', choices: ['C:\\Users\\me\\Romulus\\roms', 'D:\\Romulus\\roms'] }
      : { android: false, granted: true, roms: null, choices: [] },
  two_screens_ready: () => location.search.includes('two'),
  two_screens_pending: () => (location.search.includes('two=1') ? 1 : null),
  two_screens_check: () => new Promise((r, x) => setTimeout(() => (location.search.includes('nopad') ? x('Steam gives Romulus no controller in Desktop Mode, so the game wasn\'t started.') : r(null)), 1500)),
  two_screens_return: () => new Promise(() => {}),
  two_screens_stay: () => null,
  two_screens_switch: () => Promise.reject('The Deck didn\'t switch to Desktop Mode'),
  displays: () => ({ supported: true, count: 2 }),
  // ?dual: the two-screen interface (open ?top in another window for the big display).
  top_screen: () => new URLSearchParams(location.search).has('dual'),
  bios_status: () => [
    { platform_id: 1, name: 'PlayStation', slug: 'psx', supported: true, files: [
      { id: 1, name: 'scph1001.bin', size_bytes: 524288, verified: true, state: 'present' },
      { id: 2, name: 'scph5501.bin', size_bytes: 524288, verified: true, state: 'missing' },
      { id: 3, name: 'scph7001.bin', size_bytes: 524288, verified: true, state: 'different' },
    ] },
    { platform_id: 2, name: 'Nintendo Switch', slug: 'switch', supported: false, files: [
      { id: 4, name: 'prod.keys', size_bytes: 9000, verified: false, state: 'unsupported' },
    ] },
  ],
  download_bios: () => ({ installed: 1, failed: [] }),
  save_cloud_check: () => ({ elsewhere: 1, state: (globalThis as { mockCloud?: string }).mockCloud ?? 'synced', server_updated: null }),
  save_sync_status: () => ({ syncs: true, emulator: 'retroarch-swanstation', note: null, synced_at: new Date(Date.now() - 300000).toISOString(), pending: false, has_save: true, states: 'Save states sync too', has_states: true, shared_card: true }),
  save_states: () => ({
    offline: false,
    versions: Array.from({ length: 14 }, (_, i) => ({
      source: i % 7 === 0 ? { kind: 'device' } : i % 7 === 3 ? { kind: 'backup', label: '2026-12-01_10-00-00-before-download' } : { kind: 'romm', id: i },
      file_name: `Game.state${i < 7 ? '' : 1}`,
      slot: `Slot ${i < 7 ? 0 : 1}`,
      at: Math.floor(Date.now() / 1000) - i * 90000,
      size_bytes: 400000 + i * 1000,
      synced: i % 7 === 0,
      screenshot: i % 2 ? null : (Object.keys(assets)[i] ?? null),
    })),
  }),
  use_state: () => null,
  save_backups: () => [
    { rom_id: 1, title: 'A Windows game', syncs: false, versions: Array.from({ length: 30 }, (_, i) => ({ label: `2026-11-${String(30 - i).padStart(2, '0')}_10-00-00-after-playing` })) },
    { rom_id: 2, title: 'Another game', syncs: true, versions: [{ label: '2026-11-27_05-20-33-before-download' }] },
  ],
  restore_backup: () => null,
  status: () => ({
    app_name: 'Romulus',
    version: 'dev',
    server_url: settings.server_url,
    signed_in: true,
    credential_store: 'file',
    rom_count: lib.roms.length,
    last_sync_at: Math.floor(Date.now() / 1000) - 600,
    refreshing: false,
    updatable: false,
    fullscreen: false,
    in_steam: true,
    gaming_mode: false,
    discord: true,
  }),
  settings: () => settings,
  system_status: () => ({ battery: 68, charging: false, network: 'wifi' }),
  update_settings: ({ patch }) => Object.assign(settings, patch),
  set_games_view: ({ platform, view }) => (settings.games_view[platform] = view),
  platforms: () => lib.platforms,
  platform_covers: ({ perPlatform }) => {
    const out: Record<number, string[]> = {}
    for (const r of lib.roms) {
      if (!r.cover_small || !assets[r.cover_small]) continue
      const l = (out[r.platform_id] ??= [])
      if (l.length < perPlatform) l.push(r.cover_small)
    }
    return out
  },
  roms: ({ platformId, order }) => {
    const l = lib.roms.filter((r) => r.platform_id === platformId).map(row)
    return order === 'newest'
      ? l.sort((a, b) => b.id - a.id)
      : l.sort((a, b) => sortKey(a.title).localeCompare(sortKey(b.title)))
  },
  rom: ({ id }) => {
    const r = lib.roms.find((x) => x.id === id)
    return r ? { ...row(r), data: r.data } : null
  },
  filter_roms: ({ ids }) => ids,
  play_stats: () => ({ total_ms: 0, sessions: 0, games: 0, week_ms: 0, weeks: Array(12).fill(0), streak_days: 0, top: [], systems: [] }),
  activity: () => playing(),
  friends: () => playing().filter((a) => a.friend),
  notifications: () => [],
  mark_notifications_read: () => null,
  similar: ({ romId }) => lib.roms.filter((r) => r.id !== romId).slice(0, 8).map(row),
  filter_options: () => ({ genres: [], regions: [], multiplayer: false, rated: false }),
  search: ({ query }) => {
    const words = String(query).toLowerCase().split(/\W+/).filter(Boolean)
    if (!words.length) return []
    return lib.roms
      .filter((r) => words.every((w) => r.title.toLowerCase().split(/\W+/).some((t) => t.startsWith(w))))
      .slice(0, 200)
      .map(row)
  },
  asset: ({ path }) => {
    const f = assets[path]
    if (!f) throw new Error('not in fixture')
    return `${base}/assets/${f}`
  },
  refresh_library: () => false,
  whats_new: () => null,
  check_update: () => null,
  open_keyboard: () => null,
  log_ui: ({ level, message }) => console[level === 'error' ? 'error' : 'warn'](message),
  debug_info: () => 'mock',
  'plugin:event|listen': ({ event, handler }) => {
    listeners.push({ event, handler })
    return listeners.length
  },
  'plugin:event|unlisten': () => null,
  // Events between the two windows of the two-screen interface.
  'plugin:event|emit': ({ event, payload }) => windows.postMessage({ event, payload }),
  'plugin:event|emit_to': ({ event, payload }) => windows.postMessage({ event, payload }),
}

// For trying event-driven dialogs from the console.
;(window as any).mockEmit = emit

let cb = 1
;(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} }
;(window as any).__TAURI_INTERNALS__ = {
  transformCallback: (f: (e: unknown) => void) => {
    callbacks.set(cb, f)
    return cb++
  },
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, args: unknown) => {
    const h = handlers[cmd]
    if (!h) {
      console.warn('mock: unhandled command', cmd)
      return null
    }
    // A little latency, like the real IPC.
    await new Promise((r) => setTimeout(r, 4))
    return h(args)
  },
}
console.info(`mock backend: ${lib.platforms.length} platforms, ${lib.roms.length} roms`)
