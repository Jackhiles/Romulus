// The tile wall of the two-screen interface: tiles fill columns from top to bottom and the
// wall scrolls sideways, like a handheld console's home menu. Pure, so it can be tested.
import type { Dir } from './grid'

/** How many rows of tiles can be chosen; more rows, smaller tiles. */
export const ROWS = [2, 3, 4]

/** Index after a step. Up and down stay in their column; left and right change column,
 *  and a short last column takes its last tile. */
export function moveOnWall(index: number, dir: Dir, rows: number, count: number): number {
  if (count <= 0) return 0
  const i = Math.min(Math.max(index, 0), count - 1)
  switch (dir) {
    case 'up':
      return i % rows ? i - 1 : i
    case 'down':
      return i % rows < rows - 1 && i + 1 < count ? i + 1 : i
    case 'left':
      return i >= rows ? i - rows : i
    case 'right': {
      if (i + rows < count) return i + rows
      const lastCol = Math.floor((count - 1) / rows)
      return Math.floor(i / rows) < lastCol ? count - 1 : i
    }
  }
}

/** The tile size with which `rows` rows fill `height`. */
export function tileSize(height: number, rows: number, gap: number): number {
  return Math.max(40, Math.floor((height - gap * (rows + 1)) / rows))
}

/** Empty places to draw after the tiles, so that the wall always fills the screen. */
export function emptySlots(count: number, rows: number, colsInView: number): number {
  const cols = Math.max(Math.ceil(count / rows), colsInView)
  return cols * rows - count
}

/** Where a flick with `speed` (px/ms) comes to rest, on a whole column. */
export function restAfterFlick(offset: number, speed: number, pitch: number, max: number): number {
  const at = Math.round((offset + speed * 260) / pitch) * pitch
  return Math.min(Math.max(at, 0), Math.max(max, 0))
}
