// The list of friends who are playing (pure, unit tested).
import type { Activity } from './api'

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
