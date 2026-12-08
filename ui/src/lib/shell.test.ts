import { describe, expect, it } from 'vitest'
import { clampIndex, greeting, shelfScroll, shelfTops, visibleRange } from './shell'

describe('shelfScroll', () => {
  it('keeps the first tiles in place', () => {
    expect(shelfScroll(0, 20, 200, 1000)).toBe(0)
    expect(shelfScroll(1, 20, 200, 1000)).toBe(0)
  })
  it('keeps the focused tile one place from the left', () => {
    expect(shelfScroll(5, 20, 200, 1000)).toBe(800)
  })
  it('stops at the end of the shelf', () => {
    expect(shelfScroll(19, 20, 200, 1000)).toBe(3000)
  })
  it('does not scroll a shelf that fits', () => {
    expect(shelfScroll(3, 4, 200, 1000)).toBe(0)
    expect(shelfScroll(0, 0, 200, 1000)).toBe(0)
  })
})

describe('shelfTops', () => {
  it('stacks heights', () => {
    expect(shelfTops([300, 270, 190])).toEqual([0, 300, 570])
    expect(shelfTops([])).toEqual([])
  })
})

describe('clampIndex', () => {
  it('stays inside the list', () => {
    expect(clampIndex(0, -1, 5)).toBe(0)
    expect(clampIndex(3, 5, 5)).toBe(4)
    expect(clampIndex(2, 1, 5)).toBe(3)
    expect(clampIndex(0, 1, 0)).toBe(0)
  })
})

describe('visibleRange', () => {
  it('covers the viewport plus extra tiles', () => {
    expect(visibleRange(0, 200, 1000, 50)).toEqual([0, 7])
    expect(visibleRange(1000, 200, 1000, 50)).toEqual([3, 12])
    expect(visibleRange(1000, 200, 1000, 8)).toEqual([3, 7])
  })
  it('is empty for no tiles', () => {
    expect(visibleRange(0, 200, 1000, 0)).toEqual([0, -1])
  })
})

describe('greeting', () => {
  it('follows the time of day', () => {
    expect(greeting(3)).toBe('Up late')
    expect(greeting(9)).toBe('Good morning')
    expect(greeting(14)).toBe('Good afternoon')
    expect(greeting(21)).toBe('Good evening')
  })
})
