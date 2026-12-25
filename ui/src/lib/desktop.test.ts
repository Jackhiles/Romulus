import { describe, expect, it } from 'vitest'
import type { Platform, Rom } from './api'
import { columns, rowsInView, scrollToShow, searchRows, sideRows } from './desktop'

const group = (id: number) => ({ id, name: `P${id}` }) as Platform
const rom = (id: number) => ({ id, title: `R${id}` }) as Rom

describe('sidebar', () => {
  it('lists the games of open groups below them', () => {
    const games = { 1: [rom(10), rom(11)] }
    const rows = sideRows([group(1), group(2), group(3)], new Set([1, 3]), games)
    expect(rows.map((r) => r.key)).toEqual(['g1', 'r1/10', 'r1/11', 'g2', 'g3', 'n3'])
    expect(rows[1]).toMatchObject({ kind: 'game', siblings: games[1] })
  })
  it('keeps keys apart for a game in two groups', () => {
    const rows = sideRows([group(1), group(-1)], new Set([1, -1]), { 1: [rom(5)], [-1]: [rom(5)] })
    expect(new Set(rows.map((r) => r.key)).size).toBe(rows.length)
  })
  it('says when a search finds nothing', () => {
    expect(searchRows([])).toEqual([{ kind: 'note', key: 'none', text: 'No games found' }])
    expect(searchRows([rom(1)])).toHaveLength(1)
  })
})

describe('scrolling lists', () => {
  it('mounts the rows in view and a few around them', () => {
    expect(rowsInView(0, 100, 10, 1000)).toEqual([0, 13])
    expect(rowsInView(500, 100, 10, 1000)).toEqual([47, 63])
    expect(rowsInView(500, 100, 10, 55)).toEqual([47, 55])
    // Scrolled past a list that just became shorter.
    expect(rowsInView(500, 100, 10, 4)).toEqual([4, 4])
    expect(rowsInView(0, 0, 10, 0)).toEqual([0, 0])
  })
  it('fits columns', () => {
    expect(columns(1000, 150, 20)).toBe(6)
    expect(columns(10, 150, 20)).toBe(1)
  })
  it('scrolls only as far as needed', () => {
    expect(scrollToShow(100, 200, 150, 50)).toBe(100)
    expect(scrollToShow(100, 200, 40, 50)).toBe(40)
    expect(scrollToShow(100, 200, 300, 50)).toBe(150)
  })
})
