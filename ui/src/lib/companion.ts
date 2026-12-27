// What the companion screen shows (components/Companion.svelte).
import type { Achievement } from './api'

/** The ones still to earn first, then the ones earned, newest first. */
export function forCompanion(list: Achievement[]): Achievement[] {
  const earned = list.filter((a) => a.earned).sort((a, b) => (b.earned_at ?? '').localeCompare(a.earned_at ?? ''))
  return [...list.filter((a) => !a.earned), ...earned]
}

/** How long this session is, e.g. "Just started", "12 min", "1 h 5 min". */
export function sessionTime(ms: number): string {
  const min = Math.floor(ms / 60_000)
  if (min < 1) return 'Just started'
  if (min < 60) return `${min} min`
  return min % 60 ? `${Math.floor(min / 60)} h ${min % 60} min` : `${min / 60} h`
}
