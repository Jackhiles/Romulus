// Typed wrappers around the Rust commands (src-tauri/src/commands.rs).
import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { FilterOptions, RomFilter } from './filter'
import type { GamesView } from './views'

export interface Status {
  app_name: string
  version: string
  server_url: string | null
  signed_in: boolean
  credential_store: 'file' | null
  rom_count: number
  last_sync_at: number | null
  refreshing: boolean
  updatable: boolean
  fullscreen: boolean
  in_steam: boolean
  gaming_mode: boolean
  /** Rust's target OS: "linux", "android", ... */
  platform: string
  /** The running game can show in Discord. */
  discord: boolean
}

/** RetroDECK folders Romulus can't write to (a Flatpak without access to them). */
export interface FolderAccess {
  read_only: { name: string; path: string; error: string }[]
  flatpak: boolean
  fix: string | null
}

/** Android: shared storage access and the ROMs folder (`android: false` elsewhere). */
export interface StorageInfo {
  android: boolean
  granted: boolean
  roms: string | null
  choices: string[]
}

/** Emulators on a Windows PC. */
export interface PcEmulators {
  found: string[]
  missing: string[]
  /** Where ones that need no installer can go. */
  folder: string
}

export interface Platform {
  id: number
  slug: string
  fs_slug: string
  name: string
  rom_count: number
  logo: string | null
}

export interface Rom {
  id: number
  platform_id: number
  title: string
  fs_name: string
  size_bytes: number
  cover_small: string | null
  cover_large: string | null
  updated_at: string | null
  /** Other versions of this game (regions, revisions); 0 when none. */
  versions?: number
}

export interface RomDetail extends Rom {
  data: Record<string, any>
}

export interface PairInfo {
  device_code: string
  user_code: string
  url: string
  expires_in: number
  interval: number
}

export interface Release {
  version: string
  url: string
  sha256_url: string | null
  notes: string
}

export interface Settings {
  server_url: string | null
  username: string | null
  log_level: string
  check_updates: boolean
  fullscreen: boolean
  cover_cache_mb: number
  web_gamepad: boolean
  fast_renderer: boolean
  save_sync: boolean
  state_sync: boolean
  music: boolean
  music_volume: number
  menu_sounds: boolean
  menu_sounds_volume: number
  /** Name of the sound pack in use; '' for the built-in sounds. */
  sound_pack: string
  /** Play the pack's music in the menus. */
  menu_music: boolean
  /** On two displays, 3DS, Wii and Wii U games as on their console's menu, and the tune with it. */
  banners: boolean
  banner_tunes: boolean
  /** Say when a friend starts a game. */
  friend_alerts: boolean
  /** Let others on the RomM server see what is being played. */
  share_activity: boolean
  discord: boolean
  /** Lists whose games are downloaded by themselves: playing, backlog, favourites, collection:ID, smart:ID. */
  keep_ready: string[]
  systems_view: SystemsView
  games_view: Record<string, GamesView>
  theme: Theme
  accent: Accent
  ui_scale: number
  clock: ClockFormat
  status_bar: boolean
  reduce_motion: boolean
  ui_mode: UiMode
  /** Outside Gaming Mode: a window with a launcher layout instead of Big Picture. */
  desktop_mode: boolean
  /** A second display in Desktop Mode: the game on the big one, its second screen or Romulus on the other. */
  second_display: SecondDisplay
  /** Proton build for Windows games; null for the preferred one. */
  proton: string | null
}

/** Proton builds Steam has installed, preferred first, and the one in use. */
export interface ProtonStatus {
  builds: string[]
  chosen: string | null
}

export type Theme = 'default' | 'handheld'
export type Accent = 'auto' | 'orange' | 'blue' | 'green' | 'purple' | 'red' | 'pink'
export type ClockFormat = 'auto' | '12h' | '24h' | 'off'
/** classic: header, lists and carousels. The console shells: shelves (rows of big
 *  tiles) and showcase (game art on top, a grid of covers below). */
export type UiMode = 'library' | 'classic' | 'shelves' | 'showcase'

/** Battery and network for the top bar (empty when unknown). */
export interface SystemStatus {
  battery: number | null
  charging: boolean
  network: 'wifi' | 'ethernet' | null
}

export type SystemsView = 'carousel' | 'list' | 'grid'
export type { GamesView } from './views'
export type DiscoverPool = 'all' | 'installed' | 'unplayed'

export type SecondDisplay = 'off' | 'auto' | 'swapped'

export type Sort = 'title' | 'newest'

export type RefreshEvent =
  | { stage: 'platforms' }
  | { stage: 'roms'; done: number; total: number | null }
  | { stage: 'cleanup' }
  | { stage: 'done'; stats: { full: boolean; roms_updated: number; roms_removed: number } }
  | { stage: 'error'; message: string }

export interface TopGame extends Rom {
  ms: number
  sessions: number
  /** Unix seconds. */
  last_played: number
}

export interface PlayStats {
  total_ms: number
  sessions: number
  games: number
  week_ms: number
  /** Per week, oldest first; the last is the current seven days. */
  weeks: number[]
  streak_days: number
  top: TopGame[]
  /** [system name, ms] */
  systems: [string, number][]
}

export interface Activity {
  user_id: number
  username: string
  rom_id: number
  rom_name: string
  platform_name: string
  device_id: string
  device_type: string
  started_at: string
  cover: string | null
  in_library: boolean
  /** This device. */
  here: boolean
  /** Someone else on the server. */
  friend: boolean
}

/** A game a friend was seen playing while Romulus was open here. Times in unix seconds. */
export interface FriendGame {
  user_id: number
  username: string
  rom_id: number
  rom_name: string
  platform: string
  started: number
  last_seen: number
  cover: string | null
  in_library: boolean
}

export interface RommNotification {
  id: number
  kind: string
  level: string
  title: string | null
  body: string | null
  read_at: string | null
  created_at: string
}

export const social = {
  /** Days end at midnight here: the time zone goes along, in seconds east of UTC. */
  playStats: () => invoke<PlayStats>('play_stats', { offset: -new Date().getTimezoneOffset() * 60 }),
  activity: () => invoke<Activity[]>('activity'),
  /** Friends playing, as last checked. */
  friends: () => invoke<Activity[]>('friends'),
  /** What friends were seen playing in the last four weeks, latest first. */
  friendHistory: (romId?: number) => invoke<FriendGame[]>('friend_history', { romId: romId ?? null }),
  notifications: () => invoke<RommNotification[]>('notifications'),
  markRead: (ids: number[]) => invoke<void>('mark_notifications_read', { ids }),
}

export const api = {
  status: () => invoke<Status>('status'),
  setServer: (url: string) => invoke<{ url: string; version: string }>('set_server', { url }),
  pairStart: () => invoke<PairInfo>('pair_start'),
  pairPoll: (deviceCode: string) =>
    invoke<'pending' | 'slow_down' | 'approved' | 'denied' | 'expired'>('pair_poll', { deviceCode }),
  passwordLogin: (username: string, password: string) => invoke<void>('password_login', { username, password }),
  signOut: () => invoke<void>('sign_out'),
  platforms: () => invoke<Platform[]>('platforms'),
  roms: (platformId: number, order: Sort) => invoke<Rom[]>('roms', { platformId, order }),
  rom: (id: number) => invoke<RomDetail | null>('rom', { id }),
  search: (query: string) => invoke<Rom[]>('search', { query }),
  filterRoms: (ids: number[], filter: RomFilter) => invoke<number[]>('filter_roms', { ids, filter }),
  filterOptions: (ids: number[]) => invoke<FilterOptions>('filter_options', { ids }),
  collection: (kind: 'recent' | 'installed' | 'playing' | 'backlog' | 'recommended') => invoke<Rom[]>('collection', { kind }),
  randomRom: () => invoke<Rom | null>('random_rom'),
  discover: (pool: DiscoverPool) => invoke<number[]>('discover', { pool }),
  versions: (romId: number) => invoke<Rom[]>('versions', { romId }),
  similar: (romId: number) => invoke<Rom[]>('similar', { romId }),
  refreshLibrary: () => invoke<boolean>('refresh_library'),
  checkUpdate: () => invoke<Release | null>('check_update'),
  installUpdate: () => invoke<void>('install_update'),
  edenStatus: () => invoke<EdenStatus>('eden_status'),
  protonStatus: () => invoke<ProtonStatus>('proton_status'),
  edenLatest: () => invoke<string>('eden_latest'),
  installEden: () => invoke<string>('install_eden'),
  useEden: () => invoke<void>('use_eden'),
  lichiiStatus: () => invoke<LichiiStatus>('lichii_status'),
  /** Lichii's newest stable version (asks GitHub). */
  lichiiLatest: () => invoke<string>('lichii_latest'),
  installLichii: () => invoke<string>('install_lichii'),
  /** Get the keys and firmware Lichii lacks, from Eden or RomM; how many files were placed. */
  lichiiFiles: () => invoke<number>('lichii_files'),
  restartApp: () => invoke<void>('restart_app'),
  whatsNew: () => invoke<string | null>('whats_new'),
  settings: () => invoke<Settings>('settings'),
  updateSettings: (patch: Partial<Settings>) => invoke<void>('update_settings', { patch }),
  setGamesView: (platform: string, view: GamesView) => invoke<void>('set_games_view', { platform, view }),
  platformCovers: (perPlatform: number) =>
    invoke<Record<string, string[]>>('platform_covers', { perPlatform }),
  debugInfo: () => invoke<string>('debug_info'),
  openKeyboard: () => invoke<void>('open_keyboard'),
  addToSteam: () => invoke<string>('add_to_steam'),
  folderAccess: () => invoke<FolderAccess>('folder_access'),
  storageAccess: () => invoke<StorageInfo>('storage_access'),
  requestStorageAccess: () => invoke<void>('request_storage_access'),
  /** Play a Wii U or 3DS game on two screens from Gaming Mode, by way of Desktop Mode. */
  /** The running game, from the panel on the other display (only in Desktop Mode). */
  running: {
    close: () => invoke<void>('close_game'),
    control: (control: GameControl) => invoke<void>('game_control', { control }),
    pause: (paused: boolean) => invoke<void>('game_pause', { paused }),
    /** The system's volume, 0-100; sets it first when `set` is given. */
    volume: (set: number | null = null) => invoke<number | null>('game_volume', { set }),
  },
  twoScreens: {
    ready: (romId: number) => invoke<boolean>('two_screens_ready', { romId }),
    /** Ends Romulus when it works; rejects when it didn't. */
    switch: (romId: number) => invoke<void>('two_screens_switch', { romId }),
    /** The game Romulus was started for, asked once. */
    pending: () => invoke<number | null>('two_screens_pending'),
    check: () => invoke<void>('two_screens_check'),
    return: () => invoke<void>('two_screens_return'),
    stay: () => invoke<void>('two_screens_stay'),
  },
  /** Can a second display be used here, and how many displays are there? */
  displays: () => invoke<{ supported: boolean; count: number }>('displays'),
  /** Open or close Romulus' window on the second display; true when it is open. */
  topScreen: (show: boolean) => invoke<boolean>('top_screen', { show }),
  /** Null anywhere but on Windows. */
  pcEmulators: () => invoke<PcEmulators | null>('pc_emulators'),
  setRomsFolder: (path: string) => invoke<void>('set_roms_folder', { path }),
  systemStatus: () => invoke<SystemStatus>('system_status'),
  quit: () => invoke<void>('quit'),
}

export function onRefresh(f: (e: RefreshEvent) => void): Promise<UnlistenFn> {
  return listen<RefreshEvent>('refresh', (e) => f(e.payload))
}

/** Eden (the Switch emulator) as installed in RetroDECK. */
export interface EdenStatus {
  /** Romulus can install Eden here (a desktop with RetroDECK). */
  supported: boolean
  /** Some Eden is installed as a RetroDECK component. */
  present: boolean
  /** The version Romulus installed, if it did. */
  version: string | null
  /** ES-DE starts Switch games with Eden. */
  chosen: boolean
  keys: boolean
  firmware: boolean
  installing: boolean
}

/** Lichii (the Switch 2 emulator) as Romulus installs it. */
export interface LichiiStatus {
  supported: boolean
  present: boolean
  version: string | null
  keys: boolean
  firmware: boolean
  installing: boolean
}

export type EdenProgress = { stage: 'downloading'; done: number; total: number } | { stage: 'unpacking' }

export function onEdenProgress(f: (p: EdenProgress) => void): Promise<UnlistenFn> {
  return listen<EdenProgress>('eden-progress', (e) => f(e.payload))
}

export function onLichiiProgress(f: (p: EdenProgress) => void): Promise<UnlistenFn> {
  return listen<EdenProgress>('lichii-progress', (e) => f(e.payload))
}

export function onUpdateProgress(f: (done: number, total: number | null) => void): Promise<UnlistenFn> {
  return listen<{ done: number; total: number | null }>('update-progress', (e) => f(e.payload.done, e.payload.total))
}

// ---- assets (covers, screenshots) ------------------------------------------------------
//
// Each request goes through Rust (auth header, disk cache, retries). Files already on disk
// are asked for directly; downloads go through a queue where at most a few run at once,
// and requests for tiles that scrolled away before their turn are dropped. A download
// that has started runs to the end, so the queue can be full of slow ones (large covers
// while scrolling): cached art must not wait behind them.

const urls = new Map<string, string>()
/** Requests not answered yet, one per path, with everyone waiting for it. */
const inflight = new Map<string, { promise: Promise<string>; wanted: (() => boolean)[] }>()
const queue: { path: string; resolve: (u: string) => void; reject: (e: unknown) => void }[] = []
let running = 0
const MAX_PARALLEL = 8

function pump() {
  while (running < MAX_PARALLEL && queue.length > 0) {
    // Newest first: the tiles the user is looking at now.
    const job = queue.pop()!
    // Dropped only when nobody wants it any more: a tile that scrolled away and a new
    // one for the same game (scrolled back) share the request.
    if (!inflight.get(job.path)?.wanted.some((w) => w())) {
      inflight.delete(job.path)
      job.reject(new Error('cancelled'))
      continue
    }
    running++
    invoke<string>('asset', { path: job.path })
      .then((file) => {
        const u = convertFileSrc(file)
        urls.set(job.path, u)
        job.resolve(u)
      })
      .catch(job.reject)
      .finally(() => {
        inflight.delete(job.path)
        running--
        pump()
      })
  }
}

/** Forget the URL for a path whose file failed to load (pruned or broken), so the next
 *  request goes back to Rust, which downloads it again. */
export function forgetAsset(path: string) {
  urls.delete(path)
}

/** URL for a server asset path, or null if it is not loaded yet. */
export function assetUrlCached(path: string | null): string | null {
  return path ? (urls.get(path) ?? null) : null
}

/** Load a server asset. `wanted` is checked just before the request starts. */
export function assetUrl(path: string, wanted: () => boolean = () => true): Promise<string> {
  const hit = urls.get(path)
  if (hit) return Promise.resolve(hit)
  const existing = inflight.get(path)
  if (existing) {
    existing.wanted.push(wanted)
    // Asked for again: it is on screen now, so it goes to the front if still waiting.
    const i = queue.findIndex((j) => j.path === path)
    if (i >= 0) queue.push(...queue.splice(i, 1))
    return existing.promise
  }
  let resolve!: (u: string) => void
  let reject!: (e: unknown) => void
  const promise = new Promise<string>((res, rej) => {
    resolve = res
    reject = rej
  })
  inflight.set(path, { promise, wanted: [wanted] })
  const job = { path, resolve, reject }
  queue.push(job)
  pump()
  // Still waiting for a free slot: answer from disk if the file is there.
  if (queue.includes(job))
    invoke<string | null>('asset_cached', { path })
      .catch(() => null)
      .then((file) => {
        const i = queue.indexOf(job)
        if (!file || i < 0) return
        queue.splice(i, 1)
        const u = convertFileSrc(file)
        urls.set(path, u)
        inflight.delete(path)
        resolve(u)
      })
  return promise
}

// ---- Phase 2: installs and playing --------------------------------------------------

export type InstallStatus =
  /** `setup`: a Windows game on installer discs, not installed yet; Play runs the installer. */
  | { state: 'installed'; size_bytes: number; path: string; setup?: boolean }
  | { state: 'downloading' }
  | { state: 'not_installed' }
  | { state: 'unavailable'; reason: string }

export type DownloadEvent =
  | { stage: 'queued'; rom_id: number; position: number }
  | { stage: 'progress'; rom_id: number; done: number; total: number }
  | { stage: 'done'; rom_id: number }
  | { stage: 'cancelled'; rom_id: number }
  | { stage: 'failed'; rom_id: number; message: string }

export type GameControl = 'save_state' | 'load_state' | 'menu' | 'speed' | 'screenshot'
/** What the panel can do with the running game. */
export interface PanelOffer {
  controls: GameControl[]
  pause: boolean
  volume: boolean
}

export type GameEvent =
  /** `companion`: Romulus stays visible on a second display. `can_quit`: View + Menu closes the game. */
  | { stage: 'started'; rom_id: number; companion?: boolean; can_quit?: boolean; panel?: PanelOffer }
  /** Set-up before the first start, e.g. installing into Vita3K; can take minutes (null: done). */
  | { stage: 'preparing'; rom_id: number; message: string | null }
  /** The emulator closed; the save is syncing before `ended`. */
  | { stage: 'exited'; rom_id: number }
  | { stage: 'ended'; rom_id: number; duration_ms: number; save: string | null; states?: number }
  | { stage: 'failed'; rom_id: number; message: string; reasons?: TroubleReason[] }
  /** It ran and quit normally, but so soon that `reasons` probably stopped it. */
  | { stage: 'trouble'; rom_id: number; reasons: TroubleReason[] }
  /** A Windows game's installer finished; Play starts the game now. */
  | { stage: 'installed'; rom_id: number }
  /** RecompLauncher, opened to install a recomp, was closed. */
  | { stage: 'closed'; rom_id: number }
  /** The recomp just played no longer needs the game file. */
  | { stage: 'spare'; rom_id: number; name: string; bytes: number }

export type TroubleFix = 'bios' | 'folders' | 'storage' | 'redownload' | 'proton'

/** Why a game probably didn't start, and what Romulus can do about it. */
export interface TroubleReason {
  text: string
  fix: TroubleFix | null
}

export interface DownloadItem {
  rom_id: number
  title: string
  platform: string
  state: 'active' | 'queued'
  done: number
  total: number
}

export type SaveChoice = 'keep_local' | 'use_server'

export interface SaveSyncStatus {
  syncs: boolean
  emulator: string | null
  note: string | null
  synced_at: string | null
  pending: boolean
  /** The device has a save for this game. */
  has_save: boolean
  /** How save states sync (a sentence); null when state sync is off. */
  states?: string | null
  /** Its save states can be listed and picked. */
  has_states?: boolean
  /** PCSX2 keeps every game on one memory card file; `rommSaves.splitCard` fixes that. */
  shared_card?: boolean
}

/** A game's save compared with RomM's; nothing is transferred. */
export interface CloudSave {
  state: 'none' | 'synced' | 'upload' | 'download' | 'conflict'
  server_updated: string | null
  /** Usable saves on RomM in slots Romulus doesn't sync. */
  elsewhere?: number
}

/** One of RomM's saves for a game. */
export interface RommSave {
  id: number
  file_name: string
  slot: string | null
  emulator: string | null
  /** Unix seconds. */
  at: number | null
  size_bytes: number
  /** The same as the save on the device. */
  current: boolean
  /** Why it can't be used here. */
  problem: string | null
}

export const rommSaves = {
  list: (romId: number) => invoke<RommSave[]>('romm_saves', { romId }),
  use: (romId: number, saveId: number) => invoke<void>('use_romm_save', { romId, saveId }),
  splitCard: (romId: number) => invoke<{ saves: number; skipped: string[] }>('split_ps2_card', { romId }),
}

/** The save state Continue starts from. */
export interface ResumePoint {
  slot: string
  /** Unix seconds. */
  at: number
  /** The save on the device is newer than the state. */
  behind_save: boolean
}

/** Where a version of a save state is. */
export type StateSource = { kind: 'device' } | { kind: 'romm'; id: number } | { kind: 'backup'; label: string }

export interface StateVersion {
  source: StateSource
  file_name: string
  slot: string
  /** Unix seconds. */
  at: number | null
  size_bytes: number
  synced: boolean
  screenshot: string | null
}

/** Upload saves that changed while an emulator had the screen (Android). */
export const syncSaves = () => invoke<void>('sync_saves')

export const saveStates = {
  list: (romId: number) => invoke<{ versions: StateVersion[]; offline: boolean }>('save_states', { romId }),
  use: (romId: number, v: StateVersion) => invoke<void>('use_state', { romId, fileName: v.file_name, source: v.source }),
}

export interface SaveConflict {
  local_modified: string | null
  server_updated: string
  server_device: string | null
}

export type PlayStart =
  | { state: 'started'; save: string | null; warning: string | null; states?: number }
  | { state: 'conflict'; info: SaveConflict }

/** A RomM collection (`smart`: rule-based). Favourites is the one with `is_favorite`. */
export interface RommCollection {
  id: number
  smart: boolean
  name: string
  is_favorite: boolean
  rom_ids: number[]
}

export const collections = {
  list: () => invoke<RommCollection[]>('romm_collections'),
  games: (smart: boolean, id: number) => invoke<Rom[]>('collection_games', { smart, id }),
  isFavourite: (romId: number) => invoke<boolean>('is_favourite', { romId }),
  setFavourite: (romId: number, on: boolean) => invoke<boolean>('set_favourite', { romId, on }),
}

export interface Achievement {
  title: string
  description: string
  points: number
  badge: string | null
  earned: boolean
  earned_at: string | null
}

export interface Achievements {
  total: number
  earned: number
  earned_hardcore: number
  points_total: number
  points_earned: number
  list: Achievement[]
}

export interface SoundPacks {
  folder: string
  packs: { name: string; sounds: number; music: boolean }[]
  /** Files of the pack in use that can't be played. */
  broken: string[]
}

/** Folders with sounds and music for the menus. */
export const soundPacks = {
  /** Also reads the pack in use again. */
  list: () => invoke<SoundPacks>('sound_packs'),
  openFolder: () => invoke<void>('open_sound_packs'),
}

/** Music for the focused game (debounce calls; the backend keeps a playing track). */
export const music = {
  preview: (romId: number) => invoke<boolean>('preview_music', { romId }),
  stop: () => invoke<void>('stop_music'),
}

/** What the console's own menu shows for a game (lib/banner.ts); empty when unknown. */
export const banner = {
  scene: (romId: number) => invoke<ArrayBuffer>('game_banner', { romId }),
  /** Play its tune once, or end it. */
  tune: (romId: number | null) => invoke<void>('banner_tune', { romId }),
}

export interface GameBackups {
  rom_id: number
  title: string
  /** Its saves sync with RomM (Windows games' don't). */
  syncs: boolean
  versions: { label: string }[]
}

export const backups = {
  list: () => invoke<GameBackups[]>('save_backups'),
  restore: (romId: number, label: string) => invoke<void>('restore_backup', { romId, label }),
}

/** Are RetroDECK's emulators signed in to RetroAchievements (as RomM's account)? */
export interface AchievementsSetup {
  romm_user: string | null
  emulators: { emulator: string; found: boolean; enabled: boolean; username: string | null; hardcore: boolean }[]
  advice: string | null
}
export const achievementsSetup = () => invoke<AchievementsSetup>('achievements_setup')
export const achievements = (romId: number) => invoke<Achievements | null>('achievements', { romId })

export type BiosState = 'present' | 'missing' | 'different' | 'unsupported'

export interface BiosSystem {
  platform_id: number
  name: string
  slug: string
  supported: boolean
  files: { id: number; name: string; size_bytes: number; verified: boolean; state: BiosState }[]
}

export const bios = {
  status: () => invoke<BiosSystem[]>('bios_status'),
  download: (platformId: number) =>
    invoke<{ installed: number; failed: string[] }>('download_bios', { platformId }),
}

export const romUser = {
  /** Change this user's RomM data for a game; returns RomM's new `rom_user`. */
  set: (romId: number, patch: Record<string, unknown>) => invoke<unknown>('set_rom_user', { romId, patch }),
}

export interface DownloadAllPlan {
  rom_ids: number[]
  bytes: number
  free_bytes: number
  fits: boolean
}

export interface InstalledGame extends Rom {
  platform: string
  disk_bytes: number
  installed_at: number
  last_played: number | null
  /** Marked finished, completed or given up in RomM. */
  finished: boolean
}

export interface Storage {
  free_bytes: number
  total_bytes: number
  games: InstalledGame[]
}

/** The screen size an installed Windows game gets, enlarged to the display by gamescope. */
export interface WindowsScreen {
  /** `640x480`, ...; null for the display's own. */
  size: string | null
  sizes: string[]
  /** gamescope is installed. */
  available: boolean
}

export interface Recomp {
  id: string
  name: string
  /** Players ran it on a Steam Deck. */
  on_deck: boolean
}

/** Native PC versions of a game, from RecompLauncher (see lib/recomp.ts). */
export interface RecompStatus {
  installed: Recomp | null
  available: Recomp | null
  /** Null until the player has chosen. */
  play_with: 'recomp' | 'emulator' | null
  /** Whether the installed recomp still needs the downloaded game file; null: it doesn't use it. */
  rom: 'needed' | 'spare' | null
  rom_bytes: number
}

export const recomps = {
  /** Null when there are none, or RecompLauncher isn't here. */
  status: (romId: number) => invoke<RecompStatus | null>('recomp_status', { romId }),
  setPlayWith: (romId: number, playWith: 'recomp' | 'emulator') => invoke<void>('set_play_with', { romId, playWith }),
  /** Opens RecompLauncher, which asks whether to install it. */
  get: (romId: number) => invoke<void>('get_recomp', { romId }),
  play: (romId: number) => invoke<void>('play_recomp', { romId }),
  /** Refused when the recomp needs the file after all. */
  removeSpare: (romId: number) => invoke<void>('remove_spare_rom', { romId }),
  /** Don't offer it again after playing. */
  keepRom: (romId: number) => invoke<void>('keep_rom', { romId }),
}

export const games = {
  /** Null for anything but an installed Windows game. */
  windowsScreen: (romId: number) => invoke<WindowsScreen | null>('windows_screen', { romId }),
  setWindowsScreen: (romId: number, size: string | null) => invoke<void>('set_windows_screen', { romId, size }),
  planDownloadAll: (romIds: number[]) => invoke<DownloadAllPlan>('plan_download_all', { romIds }),
  downloadAll: (romIds: number[]) => invoke<number>('download_all', { romIds }),
  storage: () => invoke<Storage>('storage'),
  status: (romId: number) => invoke<InstallStatus>('install_status', { romId }),
  installedIds: () => invoke<number[]>('installed_ids'),
  download: (romId: number) => invoke<void>('download_rom', { romId }),
  cancel: (romId: number) => invoke<void>('cancel_download', { romId }),
  downloads: () => invoke<DownloadItem[]>('downloads'),
  remove: (romId: number) => invoke<void>('remove_rom', { romId }),
  /** `resume`: from its newest save state. */
  play: (romId: number, choice?: SaveChoice, resume = false) =>
    invoke<PlayStart>('play_rom', { romId, choice: choice ?? null, resume }),
  /** Null when the game can't be continued from a save state. */
  resumePoint: (romId: number) => invoke<ResumePoint | null>('resume_point', { romId }),
  /** Rejects when RomM can't be reached; null when this game's saves don't sync. */
  saveCloudCheck: (romId: number) => invoke<CloudSave | null>('save_cloud_check', { romId }),
  saveSyncStatus: (romId: number) => invoke<SaveSyncStatus | null>('save_sync_status', { romId }),
}

export function onDownload(f: (e: DownloadEvent) => void): Promise<UnlistenFn> {
  return listen<DownloadEvent>('download', (e) => f(e.payload))
}

export function onGame(f: (e: GameEvent) => void): Promise<UnlistenFn> {
  return listen<GameEvent>('game', (e) => f(e.payload))
}
