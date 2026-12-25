import { beforeEach, describe, expect, it } from 'vitest'
import { picker } from './picker.svelte'

describe('picker', () => {
  beforeEach(() => picker.start())

  it('toggles games and starts empty each time', () => {
    picker.toggle(1)
    picker.toggle(2)
    picker.toggle(1)
    expect([...picker.ids]).toEqual([2])
    picker.stop()
    expect(picker.on).toBe(false)
    picker.start()
    expect(picker.ids.size).toBe(0)
  })

  it('selects a whole list, then none of it, and keeps picks from other systems', () => {
    picker.toggle(9)
    picker.toggle(1)
    picker.all([1, 2])
    expect([...picker.ids].sort()).toEqual([1, 2, 9])
    picker.all([1, 2])
    expect([...picker.ids]).toEqual([9])
  })

  it('offers the download only with something picked', () => {
    expect(picker.hints.map((h) => h[0])).toEqual(['a', 'select', 'b'])
    picker.toggle(3)
    expect(picker.hints).toContainEqual(['x', 'Download 1'])
  })
})
