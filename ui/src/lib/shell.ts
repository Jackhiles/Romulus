// Console shell geometry (pure, unit tested): shelves of tiles that slide sideways so the
// focused tile stays near the left, and a column of shelves that slides up so the focused
// shelf sits at the top.

/** Horizontal scroll (px, >= 0) of a shelf: the focused tile sits `lead` tiles from the
 *  left edge, but the shelf never scrolls past its last tile. */
export function shelfScroll(index: number, count: number, pitch: number, viewport: number, lead = 1): number {
  if (count <= 0 || viewport <= 0) return 0
  const want = (index - lead) * pitch
  const max = Math.max(0, count * pitch - viewport)
  return Math.min(Math.max(want, 0), max)
}

/** Top (px) of each shelf, stacked from the given heights. */
export function shelfTops(heights: number[]): number[] {
  const out: number[] = []
  let y = 0
  for (const h of heights) {
    out.push(y)
    y += h
  }
  return out
}

/** `index + delta`, kept inside a list of `count`. */
export function clampIndex(index: number, delta: number, count: number): number {
  return Math.min(Math.max(index + delta, 0), Math.max(count - 1, 0))
}

/** Tiles worth mounting: the ones on screen plus a few either side. */
export function visibleRange(scroll: number, pitch: number, viewport: number, count: number, extra = 2): [number, number] {
  if (count <= 0 || pitch <= 0) return [0, -1]
  const first = Math.max(0, Math.floor(scroll / pitch) - extra)
  const last = Math.min(count - 1, Math.ceil((scroll + Math.max(viewport, pitch)) / pitch) + extra)
  return [first, last]
}

/** A greeting for the home screen's top bar. */
export function greeting(hour: number): string {
  if (hour < 5) return 'Up late'
  if (hour < 12) return 'Good morning'
  if (hour < 18) return 'Good afternoon'
  return 'Good evening'
}
