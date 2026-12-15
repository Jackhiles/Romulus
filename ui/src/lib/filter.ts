// Sort and filter for game lists. The filter runs in Rust against the cached metadata
// (see library-cache's filter.rs); this builds the menu that changes it.
import type { MenuRow } from '../components/Menu.svelte'
import { DEVICE } from './app'
import type { Sort } from './api'

export type Show = 'all' | 'installed' | 'unplayed'

export interface RomFilter {
  genre?: string | null
  region?: string | null
  multiplayer?: boolean
  min_stars?: number | null
  show?: Show
}

export interface FilterOptions {
  genres: string[]
  regions: string[]
  multiplayer: boolean
  rated: boolean
}

export const NO_OPTIONS: FilterOptions = { genres: [], regions: [], multiplayer: false, rated: false }

export function isFiltered(f: RomFilter | undefined): boolean {
  return !!f && (!!f.genre || !!f.region || !!f.multiplayer || !!f.min_stars || (f.show ?? 'all') !== 'all')
}

/** Short description for the header ("RPG · 2+ players"). */
export function filterLabel(f: RomFilter | undefined): string {
  if (!f) return ''
  const parts: string[] = []
  if (f.show === 'installed') parts.push(`on this ${DEVICE}`)
  if (f.show === 'unplayed') parts.push('not played')
  if (f.genre) parts.push(f.genre)
  if (f.region) parts.push(f.region)
  if (f.multiplayer) parts.push('2+ players')
  if (f.min_stars) parts.push(`${f.min_stars}★+`)
  return parts.join(' · ')
}

/** The next item in `list` (null = "Any" comes first), wrapping. */
export function step<T>(list: T[], current: T | null | undefined, dir: 1 | -1): T | null {
  const all: (T | null)[] = [null, ...list]
  const i = Math.max(all.indexOf(current ?? null), 0)
  return all[(i + dir + all.length) % all.length]
}

const SHOW: Show[] = ['all', 'installed', 'unplayed']
const STARS = [3, 4, 4.5]

/** The menu rows. `set` gets a whole new filter or sort; the caller reloads the list. */
export function filterRows(
  sort: Sort,
  f: RomFilter,
  o: FilterOptions,
  set: (sort: Sort, f: RomFilter) => void,
): MenuRow[] {
  const showLabel = { all: 'All games', installed: `On this ${DEVICE}`, unplayed: 'Not played yet' }
  const rows: MenuRow[] = [
    {
      label: 'Sort',
      value: sort === 'title' ? 'A–Z' : 'Newest first',
      cycle: () => set(sort === 'title' ? 'newest' : 'title', f),
    },
    {
      label: 'Show',
      value: showLabel[f.show ?? 'all'],
      cycle: (d) => set(sort, { ...f, show: step(SHOW.slice(1), f.show === 'all' ? null : f.show, d) ?? 'all' }),
    },
  ]
  if (o.genres.length || f.genre)
    rows.push({
      label: 'Genre',
      value: f.genre ?? 'Any',
      cycle: (d) => set(sort, { ...f, genre: step(o.genres, f.genre, d) }),
    })
  if (o.multiplayer || f.multiplayer)
    rows.push({
      label: 'Players',
      value: f.multiplayer ? '2 or more' : 'Any',
      cycle: () => set(sort, { ...f, multiplayer: !f.multiplayer }),
    })
  if (o.rated || f.min_stars)
    rows.push({
      label: 'Rating',
      value: f.min_stars ? `${f.min_stars}★ or more` : 'Any',
      cycle: (d) => set(sort, { ...f, min_stars: step(STARS, f.min_stars, d) }),
    })
  if (o.regions.length > 1 || f.region)
    rows.push({
      label: 'Region',
      value: f.region ?? 'Any',
      cycle: (d) => set(sort, { ...f, region: step(o.regions, f.region, d) }),
    })
  if (isFiltered(f)) rows.push({ label: 'Clear filters', run: () => set(sort, {}), stay: true })
  return rows
}
