// The "Sort & filter" menu of a game list (X on the games screens).
import type { MenuRow } from '../components/Menu.svelte'
import type { Sort } from './api'
import { filterOptionsOf } from './collections'
import { picker } from './picker.svelte'
import { filterRows, NO_OPTIONS, type FilterOptions, type RomFilter } from './filter'

export interface Listing {
  platformId: number
  sort: Sort
  filter: RomFilter
}

export class FilterMenu {
  open = $state(false)
  options = $state<FilterOptions>(NO_OPTIONS)
  #get: () => Listing
  #set: (sort: Sort, filter: RomFilter) => void

  constructor(get: () => Listing, set: (sort: Sort, filter: RomFilter) => void) {
    this.#get = get
    this.#set = set
  }

  async show() {
    const pid = this.#get().platformId
    this.options = await filterOptionsOf(pid).catch(() => NO_OPTIONS)
    this.open = true
  }

  get rows(): MenuRow[] {
    const l = this.#get()
    return [
      ...filterRows(l.sort, l.filter, this.options, this.#set),
      { label: 'Select several games', value: 'Download', run: () => picker.start() },
    ]
  }
}

/** What carries over to another system: genre and region lists differ per system. */
export function carryOver(f: RomFilter): RomFilter {
  return { ...f, genre: null, region: null }
}
