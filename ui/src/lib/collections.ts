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
  const list = await unfiltered(id, order)
  if (!isFiltered(filter)) return list
  const keep = new Set(await api.filterRoms(list.map((r) => r.id), filter!))
  return list.filter((r) => keep.has(r.id))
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
}

/** Collections (when not empty) followed by the platforms. */
export async function systemsWithCollections(perCover = 6): Promise<Systems> {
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
  return { list: [...virtual, ...platforms], covers }
}
