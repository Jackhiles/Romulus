// Desktop mode's geometry and sidebar (pure, unit tested).
import type { Platform, Rom } from './api'

/** One line of the sidebar: a system or collection, or a game in an open one. */
export type SideRow =
  | { kind: 'group'; key: string; group: Platform; open: boolean }
  | { kind: 'game'; key: string; rom: Rom; siblings: Rom[] }
  | { kind: 'note'; key: string; text: string }

/** The sidebar's lines: every group, with its games below it when open. */
export function sideRows(groups: Platform[], open: ReadonlySet<number>, games: Record<number, Rom[]>): SideRow[] {
  const out: SideRow[] = []
  for (const group of groups) {
    const isOpen = open.has(group.id)
    out.push({ kind: 'group', key: `g${group.id}`, group, open: isOpen })
    if (!isOpen) continue
    const list = games[group.id]
    if (!list) out.push({ kind: 'note', key: `n${group.id}`, text: 'Loading…' })
    else for (const rom of list) out.push({ kind: 'game', key: `r${group.id}/${rom.id}`, rom, siblings: list })
  }
  return out
}

/** The sidebar's lines while searching. */
export function searchRows(results: Rom[]): SideRow[] {
  if (!results.length) return [{ kind: 'note', key: 'none', text: 'No games found' }]
  return results.map((rom) => ({ kind: 'game', key: `s${rom.id}`, rom, siblings: results }))
}

/** First and one-past-last row to mount in a scrolling list of equal rows. */
export function rowsInView(scroll: number, height: number, rowHeight: number, count: number, extra = 3): [number, number] {
  const first = Math.max(0, Math.floor(scroll / rowHeight) - extra)
  const last = Math.min(count, Math.ceil((scroll + height) / rowHeight) + extra)
  return [Math.min(first, count), Math.max(last, 0)]
}

/** Columns of a grid of `tile`-wide tiles. */
export function columns(width: number, tile: number, gap: number): number {
  return Math.max(1, Math.floor((width + gap) / (tile + gap)))
}

/** The scroll position that shows the row at `top`, moving as little as possible. */
export function scrollToShow(scroll: number, height: number, top: number, rowHeight: number): number {
  if (top < scroll) return top
  if (top + rowHeight > scroll + height) return top + rowHeight - height
  return scroll
}
