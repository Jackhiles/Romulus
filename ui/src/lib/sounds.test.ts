import { describe, expect, it } from 'vitest'
import { CUES, Gate, REPEAT_GAP, REPEAT_LEVEL, cueFor, volumeGain } from './sounds'

describe('cueFor', () => {
  it('gives every controller action its sound', () => {
    expect(cueFor('up')).toBe('move')
    expect(cueFor('right')).toBe('move')
    expect(cueFor('a')).toBe('select')
    expect(cueFor('b')).toBe('back')
    expect(cueFor('lb')).toBe('tab')
    expect(cueFor('rt')).toBe('tab')
    expect(cueFor('select')).toBe(null)
  })
})

describe('Gate', () => {
  it('plays presses at full level and thins out held repeats', () => {
    const g = new Gate()
    expect(g.level('move', false, 0)).toBe(1)
    // A repeat right after: too soon.
    expect(g.level('move', true, REPEAT_GAP - 1)).toBe(0)
    expect(g.level('move', true, REPEAT_GAP + 1)).toBe(REPEAT_LEVEL)
    // A new press always sounds, and cues don't hold each other back.
    expect(g.level('move', false, REPEAT_GAP + 2)).toBe(1)
    expect(g.level('select', true, REPEAT_GAP + 3)).toBe(REPEAT_LEVEL)
  })
})

describe('volumeGain', () => {
  it('is silent at 0, full at 100 and clamps', () => {
    expect(volumeGain(0)).toBe(0)
    expect(volumeGain(100)).toBe(1)
    expect(volumeGain(50)).toBeCloseTo(0.25)
    expect(volumeGain(150)).toBe(1)
    expect(volumeGain(-5)).toBe(0)
  })
})

describe('CUES', () => {
  it('are short, quiet and audible', () => {
    for (const [cue, notes] of Object.entries(CUES)) {
      expect(notes.length, cue).toBeGreaterThan(0)
      for (const n of notes) {
        expect(n.at + n.len, cue).toBeLessThan(0.6)
        expect(n.peak, cue).toBeLessThanOrEqual(0.4)
        expect(n.freq, cue).toBeGreaterThan(100)
        expect(n.freq, cue).toBeLessThan(5000)
      }
    }
  })
})
