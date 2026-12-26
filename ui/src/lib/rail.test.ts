import { describe, expect, it } from 'vitest'
import type { Platform } from './api'
import { railIndex, railRows, railStep } from './rail'

const p = (id: number): Platform => ({ id, slug: `s${id}`, fs_slug: `s${id}`, name: `S${id}`, rom_count: 1, logo: null })
const rows = railRows([p(-1), p(-2), p(4), p(7)])

describe('railRows', () => {
  it('puts a heading between collections and systems', () => {
    expect(rows.map((r) => ('platform' in r ? r.platform.id : r.heading))).toEqual([-1, -2, 'Systems', 4, 7])
  })
  it('needs no heading for one kind only', () => {
    expect(railRows([p(4)])).toHaveLength(1)
    expect(railRows([])).toEqual([])
  })
})

describe('railStep', () => {
  it('skips the heading both ways', () => {
    expect(railStep(rows, -2, 1)?.id).toBe(4)
    expect(railStep(rows, 4, -1)?.id).toBe(-2)
  })
  it('stops at the ends', () => {
    expect(railStep(rows, -1, -1)?.id).toBe(-1)
    expect(railStep(rows, 7, 5)?.id).toBe(7)
  })
  it('starts at the top when the system is gone', () => {
    expect(railStep(rows, 99, 1)?.id).toBe(-1)
    expect(railStep([], 1, 1)).toBeUndefined()
  })
})

describe('railIndex', () => {
  it('counts the heading', () => {
    expect(railIndex(rows, 4)).toBe(3)
    expect(railIndex(rows, 99)).toBe(-1)
  })
})
