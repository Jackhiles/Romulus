import { describe, expect, it } from 'vitest'
import { emptySlots, moveOnWall, restAfterFlick, tileSize } from './dual'

describe('tile wall', () => {
  // 3 rows, 8 tiles: columns 0-2, 3-5, 6-7.
  const go = (i: number, d: 'up' | 'down' | 'left' | 'right') => moveOnWall(i, d, 3, 8)

  it('stays in the column going up and down', () => {
    expect(go(0, 'up')).toBe(0)
    expect(go(3, 'up')).toBe(3)
    expect(go(4, 'up')).toBe(3)
    expect(go(2, 'down')).toBe(2)
    expect(go(1, 'down')).toBe(2)
    expect(go(7, 'down')).toBe(7)
  })

  it('changes column going left and right', () => {
    expect(go(1, 'right')).toBe(4)
    expect(go(5, 'right')).toBe(7)
    expect(go(6, 'right')).toBe(6)
    expect(go(4, 'left')).toBe(1)
    expect(go(1, 'left')).toBe(1)
  })

  it('copes with no tiles', () => {
    expect(moveOnWall(3, 'right', 3, 0)).toBe(0)
  })

  it('fills the height and the screen', () => {
    const s = tileSize(600, 3, 18)
    expect(s * 3 + 18 * 4).toBeLessThanOrEqual(600)
    expect(emptySlots(8, 3, 6)).toBe(10)
    expect(emptySlots(20, 3, 6)).toBe(1)
    expect(emptySlots(0, 3, 2)).toBe(6)
  })

  it('comes to rest on a column inside the wall', () => {
    expect(restAfterFlick(130, 0, 100, 900)).toBe(100)
    expect(restAfterFlick(100, 2, 100, 900)).toBe(600)
    expect(restAfterFlick(100, -5, 100, 900)).toBe(0)
    expect(restAfterFlick(800, 5, 100, 850)).toBe(850)
  })
})
