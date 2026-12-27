import { describe, expect, it } from 'vitest'
import type { Activity, FriendGame } from './api'
import { byFriend, friendTimes, gameLine, playedBefore, whoPlays } from './friendList'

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

  const played = (user_id: number, username: string, rom_id: number, started: number, last_seen: number) =>
    ({ user_id, username, rom_id, started, last_seen }) as FriendGame
  const history = [played(2, 'Alex', 1, 900, 1000), played(3, 'Sam', 1, 700, 1000), played(2, 'Alex', 1, 0, 500), played(2, 'Alex', 5, 0, 60)]

  it('lists each earlier game once, without the ones being played', () => {
    const list = playedBefore(history, [plays(3, 'Sam', 1)])
    expect(list.map((g) => [g.username, g.rom_id, g.last_seen])).toEqual([
      ['Alex', 1, 1000],
      ['Alex', 5, 60],
    ])
  })

  it('adds up play time', () => {
    expect(friendTimes(history)).toEqual([
      { username: 'Alex', ms: 660_000 },
      { username: 'Sam', ms: 300_000 },
    ])
  })

  it('says who plays a game', () => {
    const ago = (t: number) => `at ${t}`
    expect(gameLine(1, [plays(2, 'Alex')], history, ago)).toBe('Alex is playing this now')
    expect(gameLine(1, [plays(2, 'Alex'), plays(3, 'Sam')], [], ago)).toBe('Alex and Sam are playing this now')
    expect(gameLine(5, [plays(2, 'Alex')], history, ago)).toBe('Alex played this at 60')
    expect(gameLine(9, [], history, ago)).toBe('')
  })

  it('sums up who is playing', () => {
    expect(whoPlays([])).toBe('')
    expect(whoPlays([plays(1, 'Alex'), plays(1, 'Alex', 2)])).toBe('Alex')
    expect(whoPlays([plays(1, 'Alex'), plays(2, 'Sam')])).toBe('Alex and Sam')
    expect(whoPlays([plays(1, 'Alex'), plays(2, 'Sam'), plays(3, 'Kim')])).toBe('Alex and 2 others')
  })
})
