// What the console shells' home screens show, all read from the cache: recently played
// games, games on this device, systems, collections and the tools.
import { picker } from './picker.svelte'
import type { IconName } from '../components/shell/Icon.svelte'
import { api, type Platform, type Rom } from './api'
import { INSTALLED, RECENT, lastSystems, systemsWithCollections, type Systems } from './collections'
import { showFriends } from './friends.svelte'
import { refresh } from './library.svelte'
import { push } from './nav.svelte'

export interface HomeData {
  recent: Rom[]
  installed: Rom[]
  /** RomM platforms. */
  systems: Platform[]
  /** Play lists, Favourites and RomM collections (negative ids; see collections.ts). */
  collections: Platform[]
  /** A few cover paths per system or collection id. */
  covers: Record<string, string[]>
}

export async function loadHome(perCover = 4): Promise<HomeData> {
  return homeOf(await systemsWithCollections(perCover))
}

/** The home screen as last loaded, to draw at once while [`loadHome`] runs. */
export function lastHome(perCover = 4): HomeData | null {
  const s = lastSystems(perCover)
  return s ? homeOf(s) : null
}

function homeOf({ list, covers, recent, installed }: Systems): HomeData {
  return {
    recent,
    installed,
    systems: list.filter((p) => p.id > 0),
    collections: list.filter((p) => p.id < 0 && p.id !== RECENT && p.id !== INSTALLED),
    covers,
  }
}

export type ToolId = 'search' | 'discover' | 'surprise' | 'friends' | 'activity' | 'downloads' | 'sync' | 'settings'

export interface Tool {
  id: ToolId
  label: string
  note: string
  icon: IconName
  hue: number
}

export const TOOLS: Tool[] = [
  { id: 'search', label: 'Search', note: 'Find a game by name', icon: 'search', hue: 205 },
  { id: 'discover', label: 'Discover', note: 'Browse games you might like', icon: 'discover', hue: 265 },
  { id: 'surprise', label: 'Surprise me', note: 'Open a random game', icon: 'surprise', hue: 330 },
  { id: 'friends', label: 'Friends', note: 'Who is playing right now', icon: 'friends', hue: 15 },
  { id: 'activity', label: 'Activity', note: 'Play stats, playing now, notifications', icon: 'activity', hue: 100 },
  { id: 'downloads', label: 'Downloads', note: 'What is downloading', icon: 'downloads', hue: 160 },
  { id: 'sync', label: 'Sync', note: 'Check RomM for new games', icon: 'sync', hue: 40 },
  { id: 'settings', label: 'Settings', note: 'Look, sound, saves and more', icon: 'settings', hue: 220 },
]

export function runTool(id: ToolId) {
  switch (id) {
    case 'search':
      return push({ name: 'search' })
    case 'discover':
      return push({ name: 'discover' })
    case 'surprise':
      return surprise()
    case 'friends':
      return showFriends()
    case 'activity':
      return push({ name: 'activity' })
    case 'downloads':
      return push({ name: 'downloads' })
    case 'sync':
      return refresh()
    case 'settings':
      return push({ name: 'settings' })
  }
}

/** Open a random game. */
export function surprise() {
  api.randomRom().then((r) => r && push({ name: 'detail', romId: r.id, surprise: true }))
}

/** Open a system or collection's games. */
export function openSystem(p: Platform) {
  push({ name: 'games', platformId: p.id, platformName: p.name, platformSlug: p.slug })
}

/** Open a game's page; `siblings` are the games LB/RB step through there. */
export function openGame(r: Rom, siblings: Rom[]) {
  // A click on a game while several are being picked.
  if (picker.on) return picker.toggle(r.id)
  push({ name: 'detail', romId: r.id, siblings: siblings.map((x) => x.id) })
}
