// What is on the device, what is downloading, and what is running. Shared by the lists,
// the detail page and the "playing" overlay; fed by `download` and `game` events.
import { listen } from '@tauri-apps/api/event'
import { api, bios, games, onDownload, onGame, recomps, type PanelOffer, type TroubleReason } from './api'
import { size } from './format'
import { here, look } from './look.svelte'
import { push } from './nav.svelte'
import { toast } from './toast.svelte'
import { play as playSound } from './sounds'

export const device = $state({
  installed: new Set<number>(),
  /** Running and waiting downloads; `queued` is the place in line while waiting. */
  downloads: {} as Record<number, { done: number; total: number; queued?: number }>,
  playing: null as number | null,
  playingTitle: '',
  /** Romulus is on a second display while the game runs. */
  companion: false,
  /** View + Menu closes the game. */
  canQuit: false,
  /** What the panel on the other display can do with the game. */
  panel: { controls: [], pause: false, volume: false } as PanelOffer,
  /** The game has closed and its save is syncing with RomM. */
  syncing: false,
  /** What is being set up before the game starts (e.g. a Vita3K install). */
  preparing: null as string | null,
  /** A game that closed right after it was started, and what probably went wrong. */
  trouble: null as { romId: number; title: string; reasons: TroubleReason[]; message: string } | null,
  /** A game file its recomp no longer needs: the question whether to remove it. */
  spare: null as { romId: number; title: string; name: string; bytes: number } | null,
  /** Bumped when an install changes, so screens can re-check a game. */
  revision: 0,
})

let started = false
/** Games that didn't fit when Keep ready last said so; it only says it again when that changes. */
let noSpace = 0

/** Read which games are on the device (after signing in). */
export function loadInstalled() {
  games
    .installedIds()
    .then((ids) => (device.installed = new Set(ids)))
    .catch(() => {})
}

/** Listen for download and game events (once). */
export function initDevice() {
  if (started) return
  started = true
  onDownload((e) => {
    switch (e.stage) {
      case 'queued':
        // Position 1 starts right away; others wait.
        device.downloads[e.rom_id] = { done: 0, total: 0, queued: e.position > 1 ? e.position : undefined }
        break
      case 'progress':
        device.downloads[e.rom_id] = { done: e.done, total: e.total }
        break
      case 'done':
        delete device.downloads[e.rom_id]
        device.installed = new Set([...device.installed, e.rom_id])
        device.revision++
        toast(look.desktop ? 'Download finished.' : 'Download finished. Press A to play.')
        break
      case 'cancelled':
        delete device.downloads[e.rom_id]
        device.revision++
        toast('Download stopped. Downloading again continues where it left off.')
        break
      case 'failed':
        delete device.downloads[e.rom_id]
        device.revision++
        toast(`Download failed: ${e.message}`, 'error', 7000)
        break
    }
  }).catch(() => {})
  // A game sent to this device from RomM's web interface (RomM 5.5+).
  listen<{ rom_id: number; title: string }>('remote-install', (e) => {
    toast(`Sent from RomM: ${e.payload.title}. Downloading…`, 'info', 5000)
  }).catch(() => {})
  listen<{ queued: number; no_space: number }>('keep-ready', (e) => {
    const { queued, no_space } = e.payload
    const full = no_space && no_space !== noSpace
    noSpace = no_space
    if (queued) toast(`Keep ready: downloading ${queued} game${queued === 1 ? '' : 's'}.`, 'info', 5000)
    if (full)
      toast(
        `Keep ready: ${no_space} game${no_space === 1 ? " doesn't" : "s don't"} fit on this ${here()}. Storage can remove the ones you've finished.`,
        'error',
        8000,
      )
  }).catch(() => {})
  // New RomM notifications (RomM 5.4+); all of them are under Activity.
  listen<{ title: string; body: string | null; level: string }>('romm-notification', (e) => {
    const { title, body, level } = e.payload
    toast(body ? `${title}: ${body}` : title, level === 'error' || level === 'warning' ? 'error' : 'info', 6000)
  }).catch(() => {})
  listen<{ uploaded: number; conflicts: number }>('save-sync', (e) => {
    const { uploaded, conflicts } = e.payload
    if (uploaded) toast(`${uploaded} save${uploaded === 1 ? '' : 's'} uploaded to RomM.`)
    if (conflicts)
      toast(
        `${conflicts} game${conflicts === 1 ? ' has' : 's have'} newer saves on both this ${here()} and RomM; you'll be asked when you play.`,
        'error',
        7000,
      )
    device.revision++
  }).catch(() => {})
  onGame((e) => {
    switch (e.stage) {
      case 'started':
        device.playing = e.rom_id
        device.companion = e.companion ?? false
        device.canQuit = e.can_quit ?? false
        device.panel = e.panel ?? { controls: [], pause: false, volume: false }
        device.syncing = false
        device.preparing = null
        playSound('launch')
        break
      case 'preparing':
        if (device.playing === e.rom_id) device.preparing = e.message
        break
      case 'exited':
        if (device.playing === e.rom_id) device.syncing = true
        break
      case 'ended': {
        device.playing = null
        device.syncing = false
        device.preparing = null
        // Its save has changed: the open page checks it again.
        device.revision++
        const min = Math.round(e.duration_ms / 60000)
        const played = e.duration_ms >= 30000 ? `Played for ${min < 1 ? 'under a minute' : `${min} min`}. ` : ''
        const save = saveMessage(e.save, 'after')
        const states = e.states ? ` ${e.states === 1 ? 'A save state' : `${e.states} save states`} uploaded.` : ''
        if (played || save || states)
          toast(`${played}${save}${states}`.trim(), e.save?.startsWith('failed') || e.save === 'conflict' ? 'error' : 'info', 6000)
        break
      }
      case 'failed':
        device.playing = null
        device.syncing = false
        device.preparing = null
        if (e.reasons?.length) showTrouble(e.rom_id, e.reasons, e.message)
        else toast(`Could not start the game: ${e.message}`, 'error', 7000)
        device.revision++
        break
      case 'closed':
        device.playing = null
        device.preparing = null
        device.revision++
        break
      case 'spare':
        device.spare = { romId: e.rom_id, title: device.playingTitle || 'The game', name: e.name, bytes: e.bytes }
        break
      case 'trouble':
        showTrouble(e.rom_id, e.reasons, '')
        break
      case 'installed':
        device.playing = null
        device.syncing = false
        device.preparing = null
        toast('The game is installed. Press Play to start it.', 'info', 6000)
        device.revision++
        break
    }
  }).catch(() => {})
}

/** Answer the question about a game file its recomp no longer needs. */
export async function answerSpare(remove: boolean) {
  const s = device.spare
  device.spare = null
  if (!s) return
  try {
    if (!remove) return await recomps.keepRom(s.romId)
    await recomps.removeSpare(s.romId)
    removed(s.romId)
    toast(`${size(s.bytes)} freed. ${s.name} is still here to play.`, 'info', 6000)
  } catch (e) {
    toast(String(e), 'error', 7000)
  }
}

function showTrouble(romId: number, reasons: TroubleReason[], message: string) {
  device.trouble = { romId, title: device.playingTitle || 'The game', reasons, message }
}

/** Do what a reason in the trouble dialog offers. */
export async function fixTrouble(r: TroubleReason) {
  const t = device.trouble
  device.trouble = null
  if (!t) return
  switch (r.fix) {
    case 'folders':
      push({ name: 'settings', page: 'library' })
      break
    case 'storage':
      push({ name: 'storage' })
      break
    case 'proton':
      push({ name: 'settings', page: 'saves' })
      break
    case 'redownload':
      try {
        await games.remove(t.romId)
        removed(t.romId)
        startDownload(t.romId)
      } catch (e) {
        toast(String(e), 'error', 6000)
      }
      break
    case 'bios':
      try {
        const rom = await api.rom(t.romId)
        if (!rom) return
        toast('Getting the BIOS files from RomM…')
        const got = await bios.download(rom.platform_id)
        if (got.failed.length) toast(`Could not get ${got.failed[0]}`, 'error', 8000)
        else if (got.installed) toast('The BIOS is here. Try the game again.', 'info', 6000)
        else toast('RomM has no other BIOS files for this system.', 'error', 6000)
      } catch (e) {
        toast(String(e), 'error', 8000)
      }
      break
  }
}

export function startDownload(romId: number) {
  device.downloads[romId] = { done: 0, total: 0 }
  games.download(romId).catch((e) => {
    delete device.downloads[romId]
    toast(String(e), 'error', 6000)
  })
}

export function removed(romId: number) {
  const s = new Set(device.installed)
  s.delete(romId)
  device.installed = s
  device.revision++
}

/** Text for a save sync result from the backend (null: nothing to say). */
export function saveMessage(note: string | null, when: 'before' | 'after'): string {
  if (!note) return ''
  if (note === 'downloaded') return 'Your latest save was restored from RomM.'
  if (note === 'uploaded') return when === 'after' ? 'Save uploaded to RomM.' : 'Your save was uploaded to RomM.'
  if (note === 'backed-up') return 'Save backed up.'
  if (note === 'offline') return "RomM couldn't be reached; your save will sync next time."
  if (note === 'conflict')
    return 'Another device saved this game while you played. Your save is kept; you choose which to use next time.'
  return `Save sync problem: ${note.replace(/^failed: /, '')}`
}

/** Downloads running or waiting. */
export function downloadCount(): number {
  return Object.keys(device.downloads).length
}

export function progressText(p: { done: number; total: number; queued?: number }): string {
  if (p.queued) return 'Waiting in the download queue'
  if (!p.total) return 'Starting…'
  return `${size(p.done)} of ${size(p.total)} · ${Math.floor((p.done / p.total) * 100)}%`
}
