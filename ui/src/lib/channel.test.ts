import { describe, expect, it } from 'vitest'
import { fragmentShader, moment, moved, slide, type Layout, type Pane, type Paint } from './channel'

const pane: Pane = { parent: null, visible: true, spread: false, alpha: 1, origin: 4, place: [0, 0, 0, 0, 0, 0, 1, 1, 10, 10], picture: null }
const paint: Paint = {
  maps: [{ texture: 0, wrap: [0, 0] }], srts: [[0, 0, 0, 1, 1]], coords: [[4, 30]], from: [1, 1], color: [1, 1, 1, 1], swap: [0xe4, 0, 0, 0],
  stages: [[0, 4, 0, 0, 0x42, 0xf8, 0, 1, 0x21, 0x74, 0, 1]], alpha_test: [0x77, 0, 0], blend: [1, 4, 5], registers: new Array(12).fill(0), constants: new Array(16).fill(0),
}
const at = (v: number) => ({ kind: 0, keys: [[0, v, 0, 0]] as [number, number, number, number][] })
const layout = (tracks: NonNullable<Layout['run']>['tracks']): Layout => ({ size: [608, 456], panes: [pane], materials: [paint], textures: [], start: null, run: { frames: 60, tracks } })

describe('moment', () => {
  const start = { frames: 60, tracks: [] }
  const run = { frames: 120, tracks: [] }
  it('starts once, then goes round', () => {
    expect(moment({ start, run }, 0.5)).toEqual([start, 30])
    expect(moment({ start, run }, 1.5)).toEqual([run, 30])
    expect(moment({ start, run }, 3.5)).toEqual([run, 30])
  })
  it('stays at the end without the second, and may have none', () => {
    expect(moment({ start, run: null }, 9)).toEqual([start, 60])
    expect(moment({ start: null, run: null }, 9)).toBeNull()
  })
})

describe('moved', () => {
  it('changes what is asked and leaves the original', () => {
    const l = layout([
      { of: 0, what: 'place', index: 1, curve: at(7) },
      { of: 0, what: 'visible', index: 0, curve: at(0) },
      { of: 0, what: 'colors', index: 16, curve: at(0.5) },
      { of: 0, what: 'paint', index: 5, curve: at(0.25) },
      { of: 0, what: 'slide', index: 3, curve: at(2) },
      { of: 0, what: 'swap', index: 0, curve: at(4) },
    ])
    const { panes, materials } = moved(l, moment(l, 0))
    expect([panes[0].place[1], panes[0].visible, panes[0].alpha]).toEqual([7, false, 0.5])
    expect([materials[0].registers[1], materials[0].srts[0][3], materials[0].maps[0].texture]).toEqual([0.25, 2, 4])
    expect([l.panes[0].place[1], l.materials[0].maps[0].texture]).toEqual([0, 0])
  })
})

describe('slide', () => {
  it('turns about the middle', () => {
    const m = slide([0, 0, 90, 1, 1])
    const go = (u: number, v: number) => [m[0] * u + m[1] * v + m[2], m[3] * u + m[4] * v + m[5]].map((x) => Math.round(x * 1000) / 1000 + 0)
    expect(go(0.5, 0.5)).toEqual([0.5, 0.5])
    expect(go(1, 0.5)).toEqual([0.5, 1])
  })
})

describe('fragmentShader', () => {
  it('writes out an instruction', () => {
    const s = fragmentShader(paint)
    expect(s).toContain('t=texture2D(map0,uv0).rgba;c=corner.rgba;')
    expect(s).toContain('=clamp((vec3(0.)+mix(r[1].rgb,r[2].rgb,t.rgb))*1.,0.,1.);')
    expect(s).toContain('r[0].a=clamp((0.+mix(r[1].a,r[2].a,t.a))*1.,0.,1.);')
  })
})
