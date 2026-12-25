import { invoke } from '@tauri-apps/api/core'
import { describe, expect, it, vi } from 'vitest'
import { INSTALLED, RECENT, collectionId, forgetLists, gamesOf, isCollection, lastGamesOf, rommCollection } from './collections'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), convertFileSrc: (f: string) => f }))

describe('collection ids', () => {
  it('maps RomM collections to negative ids and back', () => {
    for (const c of [
      { id: 1, smart: false },
      { id: 987654, smart: false },
      { id: 1, smart: true },
      { id: 42, smart: true },
    ]) {
      const id = collectionId(c)
      expect(isCollection(id)).toBe(true)
      expect(rommCollection(id)).toEqual(c)
    }
  })

  it('keeps the automatic collections and platforms apart', () => {
    expect(rommCollection(RECENT)).toBeNull()
    expect(rommCollection(INSTALLED)).toBeNull()
    expect(isCollection(5)).toBe(false)
    expect(collectionId({ id: 0, smart: false })).toBeLessThan(INSTALLED)
  })
})

describe('remembered lists', () => {
  it('gives the last games of a list back until they are forgotten', async () => {
    const roms = [{ id: 7, title: 'Seven' }]
    vi.mocked(invoke).mockResolvedValue(roms)
    expect(lastGamesOf(3, 'title')).toBeUndefined()
    await gamesOf(3, 'title')
    expect(lastGamesOf(3, 'title')).toEqual(roms)
    expect(lastGamesOf(3, 'newest')).toBeUndefined()
    forgetLists()
    expect(lastGamesOf(3, 'title')).toBeUndefined()
  })

  it('drops a list that arrives after signing out', async () => {
    vi.mocked(invoke).mockResolvedValue([{ id: 7 }])
    const late = gamesOf(3, 'title')
    forgetLists()
    await late
    expect(lastGamesOf(3, 'title')).toBeUndefined()
  })
})
