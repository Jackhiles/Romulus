import { describe, expect, it } from 'vitest'
import type { InstallStatus, RecompStatus } from './api'
import { playTarget, recompLine } from './recomp'

const one = { id: 'mm', name: 'Zelda 64: Recompiled', on_deck: true }
const here: RecompStatus = { installed: one, available: null, play_with: null }
const rom: InstallStatus = { state: 'installed', size_bytes: 1, path: '/x', setup: false }

describe('playTarget', () => {
  it('uses the emulator without an installed recomp', () => {
    expect(playTarget(rom, null)).toBe('emulator')
    expect(playTarget(rom, undefined)).toBe('emulator')
    expect(playTarget(rom, { installed: null, available: one, play_with: 'recomp' })).toBe('emulator')
  })
  it('asks once when both are here', () => {
    expect(playTarget(rom, here)).toBe('ask')
    expect(playTarget(rom, { ...here, play_with: 'emulator' })).toBe('emulator')
    expect(playTarget(rom, { ...here, play_with: 'recomp' })).toBe('recomp')
  })
  it('starts the recomp of a game that is not downloaded or has no emulator', () => {
    expect(playTarget({ state: 'not_installed' }, here)).toBe('recomp')
    expect(playTarget({ state: 'unavailable', reason: '' }, here)).toBe('recomp')
    expect(playTarget({ state: 'not_installed' }, { ...here, play_with: 'emulator' })).toBe('emulator')
  })
})

describe('recompLine', () => {
  it('says what there is', () => {
    expect(recompLine(null, 'emulator')).toBe('')
    expect(recompLine(here, 'recomp')).toContain('saves stay in RecompLauncher')
    expect(recompLine(here, 'ask')).toContain('Also here')
    expect(recompLine({ installed: null, available: one, play_with: null }, 'emulator')).toContain('Steam Deck')
  })
})
