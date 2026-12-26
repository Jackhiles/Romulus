// The systems rail of the "Library" interface (pure, unit tested): collections, then the
// systems under a heading the cursor skips.
import type { Platform } from './api'

export type RailRow = { heading: string } | { platform: Platform }

export function railRows(list: Platform[]): RailRow[] {
  const row = (platform: Platform): RailRow => ({ platform })
  const collections = list.filter((p) => p.id < 0).map(row)
  const systems = list.filter((p) => p.id >= 0).map(row)
  return collections.length && systems.length ? [...collections, { heading: 'Systems' }, ...systems] : [...collections, ...systems]
}

export function railIndex(rows: RailRow[], id: number): number {
  return rows.findIndex((r) => 'platform' in r && r.platform.id === id)
}

/** The system `delta` places from `id`, stopping at both ends. An unknown `id` (its last
 *  game is gone) counts as the top. */
export function railStep(rows: RailRow[], id: number, delta: number): Platform | undefined {
  const all = rows.flatMap((r) => ('platform' in r ? [r.platform] : []))
  const from = all.findIndex((p) => p.id === id)
  if (from < 0) return all[0]
  return all[Math.min(Math.max(from + delta, 0), all.length - 1)]
}
