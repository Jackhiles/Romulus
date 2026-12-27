import { describe, expect, it } from 'vitest'
import type { Activity } from './api'
import { byFriend, whoPlays } from './friendList'

const plays = (user_id: number, username: string, rom_id = 1) => ({ user_id, username, rom_id }) as Activity

describe('friends', () => {
  it('shows a person once per game, by name', () => {
    const list = byFriend([plays(3, 'Sam'), plays(2, 'alex'), plays(3, 'Sam'), plays(3, 'Sam', 2)])
    expect(list.map((a) => [a.username, a.rom_id])).toEqual([
      ['alex', 1],
      ['Sam', 1],
      ['Sam', 2],
    ])
  })

  it('sums up who is playing', () => {
    expect(whoPlays([])).toBe('')
    expect(whoPlays([plays(1, 'Alex'), plays(1, 'Alex', 2)])).toBe('Alex')
    expect(whoPlays([plays(1, 'Alex'), plays(2, 'Sam')])).toBe('Alex and Sam')
    expect(whoPlays([plays(1, 'Alex'), plays(2, 'Sam'), plays(3, 'Kim')])).toBe('Alex and 2 others')
  })
})
