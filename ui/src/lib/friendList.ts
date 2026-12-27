// The list of friends who are playing (pure, unit tested).
import type { Activity, FriendGame } from './api'

/** One entry per person and game (someone can have it open on two devices), by name. */
export function byFriend(list: Activity[]): Activity[] {
  const seen = new Set<string>()
  return list
    .filter((a) => {
      const key = `${a.user_id}:${a.rom_id}`
      return !seen.has(key) && !!seen.add(key)
    })
    .sort((a, b) => a.username.localeCompare(b.username))
}

/** "Alex", "Alex and Sam", "Alex and 2 others". */
export function whoPlays(list: Activity[]): string {
  const names = [...new Set(list.map((a) => a.username))]
  if (names.length < 3) return names.join(' and ')
  return `${names[0]} and ${names.length - 1} others`
}

/** What friends played before, without what they are playing right now; one entry per
 *  person and game, the latest first. */
export function playedBefore(history: FriendGame[], now: Activity[]): FriendGame[] {
  const seen = new Set(now.map((a) => `${a.user_id}:${a.rom_id}`))
  return history.filter((g) => {
    const key = `${g.user_id}:${g.rom_id}`
    return !seen.has(key) && !!seen.add(key)
  })
}

/** Play time per friend, the longest first. */
export function friendTimes(history: FriendGame[]): { username: string; ms: number }[] {
  const per = new Map<number, { username: string; ms: number }>()
  for (const g of history) {
    const t = per.get(g.user_id) ?? { username: g.username, ms: 0 }
    t.ms += Math.max(0, g.last_seen - g.started) * 1000
    per.set(g.user_id, t)
  }
  return [...per.values()].sort((a, b) => b.ms - a.ms)
}

/** A game page's line about friends: who plays it now, else who played it last. */
export function gameLine(romId: number, now: Activity[], history: FriendGame[], ago: (t: number) => string): string {
  const here = now.filter((a) => a.rom_id === romId)
  if (here.length) return `${whoPlays(here)} ${new Set(here.map((a) => a.username)).size === 1 ? 'is' : 'are'} playing this now`
  const last = history.find((g) => g.rom_id === romId)
  return last ? `${last.username} played this ${ago(last.last_seen)}` : ''
}
