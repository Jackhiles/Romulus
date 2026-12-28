import { describe, expect, it } from 'vitest'
import type { SoundPacks } from './api'
import { nextPack, packNote } from './soundPacks'

const packs: SoundPacks = {
  folder: '/x',
  packs: [
    { name: 'Arcade', sounds: 6, music: false },
    { name: 'Wii', sounds: 4, music: true },
  ],
  broken: [],
}

describe('packNote', () => {
  it('says what a pack has', () => {
    expect(packNote(packs, 'Arcade')).toBe('Has all menu sounds')
    expect(packNote(packs, 'Wii')).toBe('Has 4 of 6 menu sounds and menu music')
    expect(packNote(packs, '')).toBe('2 packs to choose from')
  })
  it('says what is wrong', () => {
    expect(packNote({ ...packs, packs: [] }, '')).toContain('sound packs folder')
    expect(packNote(packs, 'Old')).toContain('gone')
    expect(packNote({ ...packs, packs: [] }, 'Old')).toContain('gone')
    expect(packNote({ ...packs, broken: ['back.ogg'] }, 'Wii')).toBe("Can't play back.ogg")
  })
})

describe('nextPack', () => {
  it('goes round, with the built-in sounds first', () => {
    expect(nextPack(packs, '', 1)).toBe('Arcade')
    expect(nextPack(packs, 'Wii', 1)).toBe('')
    expect(nextPack(packs, '', -1)).toBe('Wii')
    expect(nextPack(packs, 'Old', 1)).toBe('Arcade')
  })
})
