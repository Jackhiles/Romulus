import { describe, expect, it } from 'vitest'
import { nextScreen, screenLabel } from './screenSize'

const at = (size: string | null, available = true) => ({ size, sizes: ['640x480', '800x600'], available })

describe('screen size of Windows games', () => {
  it('goes round the sizes both ways', () => {
    expect(nextScreen(at(null), 1)).toBe('640x480')
    expect(nextScreen(at('800x600'), 1)).toBe(null)
    expect(nextScreen(at(null), -1)).toBe('800x600')
  })
  it('names the size, or what is missing', () => {
    expect(screenLabel(at(null))).toBe('Normal')
    expect(screenLabel(at('640x480'))).toBe('640 × 480, enlarged')
    expect(screenLabel(at('640x480', false))).toBe('Needs gamescope')
  })
})
