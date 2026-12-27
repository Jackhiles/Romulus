import { expect, test } from 'vitest'
import { forCompanion, sessionTime } from './companion'

test('session time', () => {
  expect([0, 59_999, 60_000, 3_600_000, 3_900_000].map(sessionTime)).toEqual(['Just started', 'Just started', '1 min', '1 h', '1 h 5 min'])
})

test('achievements still to earn come first', () => {
  const a = (title: string, earned_at: string | null) => ({ title, description: '', points: 5, badge: null, earned: !!earned_at, earned_at })
  const list = [a('old', '2026-01-01'), a('todo', null), a('new', '2026-02-01'), a('todo 2', null)]
  expect(forCompanion(list).map((x) => x.title)).toEqual(['todo', 'todo 2', 'new', 'old'])
})
