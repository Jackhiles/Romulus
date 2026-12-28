import { describe, expect, it } from 'vitest'
import { curveAt, distance, fragmentShader, invert, middle, multiply, place, pose, unpack, type Material, type Scene } from './banner'

const stage = { source: 0x0fff0fff, operand: 0, combine: 0, scale: 0, constant: [0, 0, 0, 1] as [number, number, number, number] }
const material: Material = {
  name: 'm', layer: 0, maps: [null, null, null], coords: [], stages: [stage], keep: 0, kept: [0, 0, 0, 0], blend: 0x01010000,
  depth_test: true, depth_write: true, sides: 0, alpha_test: 0, emission: [0, 0, 0, 0], ambient: [0, 0, 0, 0], diffuse: [1, 1, 1, 1],
}
const scene = (more: Partial<Scene> = {}): Scene => ({ draws: [], materials: [], textures: [], bones: [], motion: [], changes: [], ...more })

describe('unpack', () => {
  it('splits what Rust packs', () => {
    const json = new TextEncoder().encode(JSON.stringify(scene()).padEnd(100))
    const d = new Uint8Array(4 + 100 + 3)
    new DataView(d.buffer).setUint32(0, 100, true)
    d.set(json, 4)
    d.set([7, 8, 9], 104)
    const u = unpack(d.buffer)!
    expect((u.scene as Scene).draws).toEqual([])
    expect([...new Uint8Array(u.blob)]).toEqual([7, 8, 9])
  })
  it('knows a game without one', () => expect(unpack(new ArrayBuffer(0))).toBeNull())
})

describe('curveAt', () => {
  const keys: [number, number, number, number][] = [[0, 1, 0, 0], [10, 3, 0, 0], [20, 3, 0, 0]]
  it('jumps, goes straight and eases', () => {
    expect(curveAt({ kind: 0, keys }, 9)).toBe(1)
    expect(curveAt({ kind: 1, keys }, 5)).toBe(2)
    expect(curveAt({ kind: 2, keys }, 5)).toBeCloseTo(2)
    expect(curveAt({ kind: 2, keys }, 1)).toBeLessThan(1.1)
  })
  it('follows the slopes', () => {
    expect(curveAt({ kind: 2, keys: [[0, 0, 1, 1], [10, 10, 1, 1]] }, 3)).toBeCloseTo(3)
  })
  it('stays at its ends', () => {
    expect([curveAt({ kind: 1, keys }, -5), curveAt({ kind: 1, keys }, 99)]).toEqual([1, 3])
  })
})

describe('bones', () => {
  it('undoes a placement', () => {
    const m = place([2, 3, 4], [0.3, -0.5, 1], [5, 6, 7])
    const id = multiply(m, invert(m))
    ;[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0].forEach((v, i) => expect(id[i]).toBeCloseTo(v))
  })
  it('moves with its parent, over and over', () => {
    const bone = { name: '', scale: [1, 1, 1] as [number, number, number], rotate: [0, 0, 0] as [number, number, number] }
    const s = scene({
      bones: [{ ...bone, parent: null, translate: [1, 0, 0] }, { ...bone, parent: 0, translate: [0, 2, 0] }],
      motion: [{ bone: 0, frames: 60, curves: [null, null, null, null, null, null, { kind: 1, keys: [[0, 0, 0, 0], [60, 6, 0, 0]] }, null, null] }],
    })
    expect(pose(s, null)[1][3]).toBe(1)
    expect(pose(s, 0.5)[1][3]).toBeCloseTo(3)
    expect(pose(s, 1.5)[1][3]).toBeCloseTo(3)
    expect(pose(s, 0.5)[1][7]).toBe(2)
  })
})

describe('distance', () => {
  const points: [number, number, number][] = [[0, 0, 0], [10, 2, 0]]
  it('goes further back for a narrower picture and a wider turn', () => {
    expect(middle(points)).toEqual([5, 1, 0])
    const m = 1
    expect(distance(points, m, 0, 1)).toBeGreaterThan(distance(points, m, 0, 2))
    expect(distance(points, m, 0.4, 1)).toBeGreaterThan(distance(points, m, 0, 1))
  })
})

describe('fragmentShader', () => {
  it('writes out a combiner', () => {
    // Texture 0 times the corner's colour; the alpha is one minus the texture's red.
    const s = fragmentShader({ ...material, stages: [{ ...stage, source: 0x0ff30f03, operand: 0x3000, combine: 1, scale: 1 }] })
    expect(s).toContain('c=clamp(tex0.rgb*corner.rgb*2.00000,0.,1.);')
    expect(s).toContain('a=clamp(((1.-tex0.r))*1.00000,0.,1.);')
    expect(s).not.toContain('discard')
  })
  it('leaves out what is too see-through', () => {
    expect(fragmentShader({ ...material, alpha_test: 0x8061 })).toContain('if(!(last.a>0.50196))discard;')
  })
})
