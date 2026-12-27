import { describe, expect, it } from 'vitest'
import { firstFix } from './trouble'

describe('firstFix', () => {
  it('skips reasons without a fix', () => {
    const r = [
      { text: 'a', fix: null },
      { text: 'b', fix: 'storage' as const },
      { text: 'c', fix: 'bios' as const },
    ]
    expect(firstFix(r)?.text).toBe('b')
    expect(firstFix([r[0]])).toBeUndefined()
  })
})
