// The two-screen interface's tile size, kept on this device.
import { ROWS } from './dual'

const KEY = 'dual-rows'
function saved(): number {
  try {
    const n = Number(localStorage.getItem(KEY))
    return ROWS.includes(n) ? n : 3
  } catch {
    return 3
  }
}

export const dualRows = $state({ n: saved() })

/** The next size, around. */
export function moreRows() {
  dualRows.n = ROWS[(ROWS.indexOf(dualRows.n) + 1) % ROWS.length]
  try {
    localStorage.setItem(KEY, String(dualRows.n))
  } catch {
    // Only for this run then.
  }
}
