// The games of one system or collection for the console shells' game screens: loaded
// from the cache, sorted, kept on the stack entry, with the focused game's details, music
// and a jump to the previous or next system. Create it while a component initialises (it
// sets up effects).
import { onDestroy, untrack } from 'svelte'
import { api, music, type Platform, type Rom, type Sort } from './api'
import { gamesOf, lastGamesOf, lastSystems, systemsWithCollections } from './collections'
import { filterLabel, type RomFilter } from './filter'
import { carryOver, FilterMenu } from './filterMenu.svelte'
import { FocusedDetail } from './details.svelte'
import { jumpLetter, letterOf } from './grid'
import { library } from './library.svelte'
import type { Screen } from './nav.svelte'
import { device } from './play.svelte'

type GamesEntry = Extract<Screen, { name: 'games' }>

export class GameList {
  // Raw: thousands of rows that are only ever replaced as a whole.
  roms = $state.raw<Rom[]>([])
  index = $state(0)
  sort = $state<Sort>('title')
  filter = $state<RomFilter>({})
  /** Shown briefly after a letter jump. */
  letter = $state<string | null>(null)
  /** System abbreviations, for collections that mix systems. */
  slugOf = $state<Record<number, string>>({})
  readonly focus = new FocusedDetail()
  readonly filterMenu = new FilterMenu(
    () => ({ platformId: this.#entry().platformId, sort: this.sort, filter: this.filter }),
    (sort, filter) => {
      this.sort = sort
      this.filter = filter
      this.index = 0
    },
  )
  #entry: () => GamesEntry
  #systems: Platform[] = lastSystems(0)?.list ?? []
  #letterTimer: ReturnType<typeof setTimeout> | undefined
  #musicTimer: ReturnType<typeof setTimeout> | undefined

  constructor(entry: () => GamesEntry, { music: withMusic = true } = {}) {
    this.#entry = entry
    const g = entry()
    this.index = g.index ?? 0
    this.sort = g.sort ?? 'title'
    this.filter = g.filter ?? {}
    this.roms = lastGamesOf(g.platformId, this.sort, this.filter) ?? []
    api.platforms().then((ps) => (this.slugOf = Object.fromEntries(ps.map((p) => [p.id, p.slug.toUpperCase()]))))

    $effect(() => {
      const e = this.#entry()
      e.index = this.index
      e.sort = this.sort
      e.filter = this.filter
    })

    $effect(() => {
      void library.revision
      void device.revision
      const pid = this.#entry().platformId
      const order = this.sort
      const filter = this.filter
      // Keep focus on the same game across reloads (untracked: this effect writes both).
      const keep = untrack(() => this.roms[this.index]?.id)
      // Only the newest load counts: an older one finishing later (a quick sort change,
      // a reload during sync) must not replace it.
      let stale = false
      gamesOf(pid, order, filter).then((r) => {
        if (stale) return
        this.roms = r
        const i = keep ? r.findIndex((x) => x.id === keep) : -1
        this.index = i >= 0 ? i : Math.min(untrack(() => this.index), Math.max(r.length - 1, 0))
      })
      return () => {
        stale = true
      }
    })

    $effect(() => {
      const id = this.roms[this.index]?.id
      // set() reads and writes the focus id: untracked, or this would loop.
      untrack(() => this.focus.set(id))
      clearTimeout(this.#musicTimer)
      if (id !== undefined && withMusic) this.#musicTimer = setTimeout(() => music.preview(id).catch(() => {}), 1200)
    })

    // In an effect, so that it is asked for after the games: they matter more.
    $effect(() => {
      systemsWithCollections(0).then((s) => (this.#systems = s.list))
    })

    onDestroy(() => {
      this.focus.destroy()
      clearTimeout(this.#letterTimer)
      clearTimeout(this.#musicTimer)
    })
  }

  get rom(): Rom | undefined {
    return this.roms[this.index]
  }

  move(delta: number) {
    this.index = Math.min(Math.max(this.index + delta, 0), Math.max(this.roms.length - 1, 0))
  }

  /** Next letter (A–Z order only; otherwise a long step). */
  jumpLetter(d: 1 | -1, longStep: number) {
    if (this.sort !== 'title') return this.move(d * longStep)
    this.index = jumpLetter(this.roms.map((r) => r.title), this.index, d)
    this.letter = letterOf(this.roms[this.index]?.title ?? '')
    clearTimeout(this.#letterTimer)
    this.#letterTimer = setTimeout(() => (this.letter = null), 650)
  }

  /** "120 games · newest first · RPG" */
  get subtitle(): string {
    return [`${this.roms.length} games`, this.sort === 'newest' ? 'newest first' : '', filterLabel(this.filter)]
      .filter(Boolean)
      .join(' · ')
  }

  /** The previous or next system (or collection), wrapping. */
  switchSystem(delta: 1 | -1) {
    const list = this.#systems
    if (list.length < 2) return
    const g = this.#entry()
    const i = list.findIndex((p) => p.id === g.platformId)
    const p = list[(i + delta + list.length) % list.length]
    this.index = 0
    this.filter = carryOver(this.filter)
    this.roms = lastGamesOf(p.id, this.sort, this.filter) ?? []
    g.platformId = p.id
    g.platformName = p.name
    g.platformSlug = p.slug
  }
}
