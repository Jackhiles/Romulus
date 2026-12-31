import { afterEach, expect, it, vi } from 'vitest'

vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
vi.mock('./sounds', () => ({ cueFor: () => null, play: () => {} }))
vi.mock('./perf', () => ({ noteInput: () => {} }))

import { onAction, setWebGamepad } from './input'
import { look } from './look.svelte'

let frame: (now: number) => void = () => {}
let focus = true
const buttons = Array.from({ length: 16 }, () => ({ pressed: false }))
vi.stubGlobal('requestAnimationFrame', (f: typeof frame) => (frame = f))
vi.stubGlobal('document', { hasFocus: () => focus })
vi.stubGlobal('navigator', { getGamepads: () => [{ connected: true, buttons, axes: [0, 0] }] })

afterEach(() => setWebGamepad(false))

it('leaves the controller alone while another window is used', () => {
  const got: string[] = []
  const stop = onAction((e) => void got.push(e.action))
  look.can_desktop = true
  setWebGamepad(true)

  focus = false
  buttons[12].pressed = true
  frame(0)
  frame(5000)
  expect(got).toEqual([])
  // Back with the button still down: nothing until it is pressed again.
  focus = true
  frame(6000)
  frame(9000)
  expect(got).toEqual([])
  buttons[12].pressed = false
  frame(9100)
  buttons[12].pressed = true
  frame(9200)
  expect(got).toEqual(['up'])

  // In Gaming Mode the focus says nothing.
  buttons[12].pressed = false
  frame(9300)
  look.can_desktop = false
  focus = false
  buttons[0].pressed = true
  frame(9400)
  expect(got).toEqual(['up', 'a'])
  stop()
})
