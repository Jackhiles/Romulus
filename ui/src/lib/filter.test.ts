import { describe, expect, it } from 'vitest'
import { filterLabel, filterRows, isFiltered, NO_OPTIONS, step, type RomFilter } from './filter'

describe('step', () => {
  it('cycles through Any and the values, both ways', () => {
    expect(step(['a', 'b'], null, 1)).toBe('a')
    expect(step(['a', 'b'], 'b', 1)).toBe(null)
    expect(step(['a', 'b'], null, -1)).toBe('b')
    // A value no longer in the list starts again from Any.
    expect(step(['a', 'b'], 'gone', 1)).toBe('a')
  })
})

describe('filter', () => {
  it('knows when nothing is filtered', () => {
    expect(isFiltered(undefined)).toBe(false)
    expect(isFiltered({ show: 'all', genre: null })).toBe(false)
    expect(isFiltered({ multiplayer: true })).toBe(true)
  })

  it('describes the filter', () => {
    expect(filterLabel({ genre: 'RPG', multiplayer: true, min_stars: 4 })).toBe('RPG · 2+ players · 4★+')
  })

  it('offers only rows the list can use, and changes the filter', () => {
    let got: [string, RomFilter] | null = null
    const set = (s: string, f: RomFilter) => (got = [s, f])
    expect(filterRows('title', {}, NO_OPTIONS, set).map((r) => r.label)).toEqual(['Sort', 'Show'])
    const opts = { genres: ['RPG', 'Action'], regions: ['USA'], multiplayer: true, rated: true }
    const rows = filterRows('title', {}, opts, set)
    expect(rows.map((r) => r.label)).toEqual(['Sort', 'Show', 'Genre', 'Players', 'Rating'])
    rows[2].cycle?.(1)
    expect(got).toEqual(['title', { genre: 'RPG' }])
    rows[0].cycle?.(1)
    expect(got![0]).toBe('newest')
    const filtered = filterRows('title', { genre: 'RPG' }, opts, set)
    expect(filtered.at(-1)?.label).toBe('Clear filters')
  })
})
