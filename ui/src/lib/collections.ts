// Collections shown before the real systems, like ES-DE's: the automatic "Continue
// playing" and "On this Deck", the user's RomM play status lists ("Now playing",
// "Backlog"), RomM's recommendations ("Picked for you"), then RomM's Favourites and the user's RomM collections.
// They use negative ids so they can't clash with RomM platforms.
import { DEVICE } from './app'
import { api, collections, type Platform, type Rom, type RommCollection, type Sort } from './api'
import { isFiltered, type FilterOptions, type RomFilter } from './filter'

export const RECENT = -1
export const INSTALLED = -2
export const PLAYING = -3
export const BACKLOG = -4
/** RomM's recommendations (RomM 5.4+), best first. */
export const RECOMMENDED = -5

type Kind = 'recent' | 'installed' | 'playing' | 'backlog' | 'recommended'
const KIND: Record<number, Kind> = {
  [RECENT]: 'recent',
  [INSTALLED]: 'installed',
  [PLAYING]: 'playing',
  [BACKLOG]: 'backlog',
  [RECOMMENDED]: 'recommended',
}

/** RomM collection ids map below these, so regular and smart ones can't clash. */
const REGULAR_BASE = -1000
const SMART_BASE = -1_000_000_000

/** The negative id a RomM collection gets in the systems list. */
export function collectionId(c: Pick<RommCollection, 'id' | 'smart'>): number {
  return (c.smart ? SMART_BASE : REGULAR_BASE) - c.id
}

/** The RomM collection behind a negative id, if it is one. */
export function rommCollection(id: number): { smart: boolean; id: number } | null {
  if (id <= SMART_BASE) return { smart: true, id: SMART_BASE - id }
  if (id <= REGULAR_BASE) return { smart: false, id: REGULAR_BASE - id }
  return null
}

export function isCollection(id: number): boolean {
  return id < 0
}

/** Games of a system or collection. Collections keep their own order unless sorting
 *  "On this Deck" by newest. */
export async function gamesOf(id: number, order: Sort, filter?: RomFilter): Promise<Rom[]> {
  const from = session
  let list = await unfiltered(id, order)
  if (isFiltered(filter)) {
    const keep = new Set(await api.filterRoms(list.map((r) => r.id), filter!))
    list = list.filter((r) => keep.has(r.id))
  }
  if (from === session) {
    const key = gamesKey(id, order, filter)
    lists.delete(key)
    lists.set(key, list)
    if (lists.size > MAX_LISTS) lists.delete(lists.keys().next().value!)
  }
  return list
}

// What was last shown, so that going back (or into the same system again) draws at once.
// Only a first picture: screens always load again and replace it.
const MAX_LISTS = 12
const lists = new Map<string, Rom[]>()
const systems = new Map<number, Systems>()
let session = 0

const gamesKey = (id: number, order: Sort, filter?: RomFilter) =>
  `${id}/${order}/${isFiltered(filter) ? JSON.stringify(filter) : ''}`

/** The games [`gamesOf`] last gave for the same arguments, if it was asked lately. */
export function lastGamesOf(id: number, order: Sort, filter?: RomFilter): Rom[] | undefined {
  return lists.get(gamesKey(id, order, filter))
}

/** What [`systemsWithCollections`] last gave. */
export function lastSystems(perCover = 6): Systems | undefined {
  return systems.get(perCover)
}

/** Forget remembered lists (another server or user signs in). */
export function forgetLists() {
  session++
  lists.clear()
  systems.clear()
}

async function unfiltered(id: number, order: Sort): Promise<Rom[]> {
  if (!isCollection(id)) return api.roms(id, order)
  const romm = rommCollection(id)
  const list = romm ? await collections.games(romm.smart, romm.id) : await api.collection(KIND[id])
  return order === 'newest' && (id === INSTALLED || romm) ? [...list].sort((a, b) => b.id - a.id) : list
}

/** The genres, regions and so on of a system's or collection's games (unfiltered). */
export async function filterOptionsOf(id: number): Promise<FilterOptions> {
  const list = await unfiltered(id, 'title')
  return api.filterOptions(list.map((r) => r.id))
}

export interface Systems {
  list: Platform[]
  /** A few cover paths per system or collection. */
  covers: Record<string, string[]>
  /** The games of "Continue playing" and "On this Deck". */
  recent: Rom[]
  installed: Rom[]
}

/** Collections (when not empty) followed by the platforms. */
export async function systemsWithCollections(perCover = 6): Promise<Systems> {
  const from = session
  const [platforms, covers, recent, installed, playing, backlog, recommended, romm] = await Promise.all([
    api.platforms(),
    api.platformCovers(perCover),
    api.collection('recent').catch(() => [] as Rom[]),
    api.collection('installed').catch(() => [] as Rom[]),
    api.collection('playing').catch(() => [] as Rom[]),
    api.collection('backlog').catch(() => [] as Rom[]),
    api.collection('recommended').catch(() => [] as Rom[]),
    collections.list().catch(() => [] as RommCollection[]),
  ])
  const rommGames = await Promise.all(
    romm.map((c) => collections.games(c.smart, c.id).catch(() => [] as Rom[])),
  )
  const virtual: Platform[] = []
  const add = (id: number, slug: string, name: string, roms: Rom[]) => {
    if (!roms.length) return
    virtual.push({ id, slug, fs_slug: slug, name, rom_count: roms.length, logo: null })
    covers[id] = roms.map((r) => r.cover_small).filter((c): c is string => !!c).slice(0, perCover)
  }
  add(RECENT, 'recent', 'Continue playing', recent)
  add(INSTALLED, 'installed', `On this ${DEVICE}`, installed)
  add(PLAYING, 'playing', 'Now playing', playing)
  add(BACKLOG, 'backlog', 'Backlog', backlog)
  add(RECOMMENDED, 'recommended', 'Picked for you', recommended)
  romm.forEach((c, i) => {
    const name = c.is_favorite ? 'Favourites' : c.name
    add(collectionId(c), c.is_favorite ? 'favourites' : name.toLowerCase().slice(0, 12), name, rommGames[i])
  })
  const out = { list: [...virtual, ...platforms], covers, recent, installed }
  if (from === session) systems.set(perCover, out)
  return out
}
