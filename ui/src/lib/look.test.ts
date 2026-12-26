import { describe, expect, it } from 'vitest'
import { ACCENTS, UI_MODES, clockText, cycle, isShell } from './look.svelte'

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

describe('interface', () => {
  it('cycles through all of them', () => {
    expect(cycle(UI_MODES, 'library', 1)).toBe('classic')
    expect(cycle(UI_MODES, 'classic', 1)).toBe('shelves')
    expect(cycle(UI_MODES, 'showcase', 1)).toBe('library')
  })
  it('knows which are shells', () => {
    expect(isShell('library')).toBe(false)
    expect(isShell('classic')).toBe(false)
    expect(isShell('shelves')).toBe(true)
    expect(isShell('showcase')).toBe(true)
  })
})
