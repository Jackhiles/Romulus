// Screen stack: push to go deeper, B pops. Only the top screen is mounted; each entry
// keeps the screen's position (focused index, sort, query) so going back restores it.
import type { DiscoverPool, Sort } from './api'
import type { RomFilter } from './filter'

interface Saved {
  index?: number
  /** Console shell home: the focused shelf. */
  row?: number
  sort?: Sort
  filter?: RomFilter
  query?: string
}

/** One system's (or collection's) games. */
export type GamesScreen = Saved & {
  name: 'games'
  platformId: number
  platformName: string
  platformSlug: string
  /** Library interface: the cursor is in the systems rail. */
  rail?: boolean
}

export type Screen = Saved &
  (
    | { name: 'setup' }
    /** `open`: the system shown in the Library interface, whose home has the games too. */
    | { name: 'platforms'; open?: GamesScreen }
    | GamesScreen
    /** `start`: start the game at once (the two-screen home). */
    | { name: 'detail'; romId: number; siblings?: number[]; surprise?: boolean; start?: boolean }
    | { name: 'search' }
    | { name: 'discover'; pool?: DiscoverPool; ids?: number[] }
    | { name: 'manual'; title: string; path: string }
    | { name: 'storage' }
    | { name: 'settings'; page?: SettingsPage }
    | { name: 'bios' }
    | { name: 'downloads' }
    | { name: 'backups' }
    | { name: 'states'; romId: number; title: string }
    | { name: 'saves'; romId: number; title: string }
    | { name: 'achievements'; romId: number; title: string }
    | { name: 'activity'; tab?: ActivityTab }
  )

/** Activity screen tabs. */
export type ActivityTab = 'play' | 'now' | 'news'

/** Settings sub-pages; none is the main menu. */
export type SettingsPage = 'library' | 'ready' | 'appearance' | 'sound' | 'saves' | 'switch' | 'switch2' | 'system'

export const nav = $state({ stack: [] as Screen[] })

export function current(): Screen | undefined {
  return nav.stack[nav.stack.length - 1]
}

export function push(s: Screen) {
  nav.stack.push(s)
}

export function back(): boolean {
  if (nav.stack.length <= 1) return false
  nav.stack.pop()
  return true
}

export function reset(s: Screen) {
  nav.stack.length = 0
  nav.stack.push(s)
}
