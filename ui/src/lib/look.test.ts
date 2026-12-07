import { describe, expect, it } from 'vitest'
import { ACCENTS, clockText, cycle } from './look.svelte'

describe('cycle', () => {
  it('wraps both ways', () => {
    expect(cycle(ACCENTS, 'auto', -1)).toBe('pink')
    expect(cycle(ACCENTS, 'pink', 1)).toBe('auto')
    expect(cycle(ACCENTS, 'orange', 1)).toBe('blue')
  })
})

describe('clockText', () => {
  const t = new Date(2026, 0, 1, 15, 7).getTime()
  it('formats 24-hour and hides', () => {
    expect(clockText(t, '24h')).toMatch(/15.07/)
    expect(clockText(t, 'off')).toBe('')
  })
  it('formats 12-hour', () => {
    expect(clockText(t, '12h')).toMatch(/3.07/)
  })
})
