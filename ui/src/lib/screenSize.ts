// The "Screen size" row of a Windows game's menu.
import type { WindowsScreen } from './api'

export function screenLabel(s: WindowsScreen): string {
  if (!s.available) return 'Needs gamescope'
  return s.size ? `${s.size.replace('x', ' × ')}, enlarged` : 'Normal'
}

/** The size after (or before) the current one; null is the display's own. */
export function nextScreen(s: WindowsScreen, d: 1 | -1): string | null {
  const all = [null, ...s.sizes]
  return all[(all.indexOf(s.size) + d + all.length) % all.length]
}
