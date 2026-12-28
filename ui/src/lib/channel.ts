// Draws a flat menu picture (crates/banner's Layout): the channel of a Wii game with its
// moving layers, or a Wii U game's starting picture. Like in lib/banner.ts, the picture says
// what the Wii's graphics chip does with it, and that is turned into WebGL here.
import { bannerCanvas, curveAt, multiply, place, type Curve } from './banner'

export interface Paint {
  maps: { texture: number; wrap: [number, number] }[]
  srts: number[][]
  coords: [number, number][]
  from: [number, number]
  color: number[]
  swap: number[]
  /** The chip's instructions, one after the other. */
  stages: number[][]
  alpha_test: [number, number, number]
  blend: [number, number, number]
  registers: number[]
  constants: number[]
}

export interface Pane {
  parent: number | null
  visible: boolean
  spread: boolean
  alpha: number
  origin: number
  place: number[]
  picture: { material: number; uvs: number[][]; colors: number[] } | null
}

export interface Track {
  of: number
  what: 'place' | 'visible' | 'colors' | 'paint' | 'slide' | 'swap'
  index: number
  curve: Curve
}

export interface Movement {
  frames: number
  tracks: Track[]
}

export interface Layout {
  size: [number, number]
  panes: Pane[]
  materials: Paint[]
  textures: { name: string; width: number; height: number; at: number }[]
  start: Movement | null
  run: Movement | null
}

/** The movement after that many seconds, and the time in it: the start once, then the other
 * over and over. */
export function moment(l: Pick<Layout, 'start' | 'run'>, seconds: number): [Movement, number] | null {
  let t = seconds * 60
  if (l.start) {
    if (t < l.start.frames || !l.run) return [l.start, Math.min(t, l.start.frames)]
    t -= l.start.frames
  }
  return l.run && [l.run, t % l.run.frames]
}

/** The layout as a movement has it at a time; the rest stays as it was. */
export function moved(l: Layout, now: [Movement, number] | null): { panes: Pane[]; materials: Paint[] } {
  const panes = l.panes.map((p) => ({ ...p, place: [...p.place], picture: p.picture && { ...p.picture, colors: [...p.picture.colors] } }))
  const materials = l.materials.map((m) => ({
    ...m,
    maps: m.maps.map((x) => ({ ...x })),
    srts: m.srts.map((x) => [...x]),
    color: [...m.color],
    registers: [...m.registers],
    constants: [...m.constants],
  }))
  for (const t of now?.[0].tracks ?? []) {
    const v = curveAt(t.curve, now![1])
    const m = materials[t.of]
    const i = t.index
    if (t.what === 'place') panes[t.of].place[i] = v
    else if (t.what === 'visible') panes[t.of].visible = v > 0.5
    else if (t.what === 'colors') {
      if (i === 16) panes[t.of].alpha = v
      else if (panes[t.of].picture) panes[t.of].picture!.colors[i] = v
    } else if (t.what === 'paint') {
      if (i < 4) m.color[i] = v
      else if (i < 16) m.registers[i - 4] = v
      else m.constants[i - 16] = v
    } else if (t.what === 'slide') {
      const s = m.srts[Math.floor(i / 5)]
      if (s) s[i % 5] = v
    } else if (m.maps[i]) m.maps[i].texture = Math.round(v)
  }
  return { panes, materials }
}

/** Where a picture's coordinates go on its texture: two rows of three. */
export function slide([x, y, turn, sx, sy]: number[]): number[] {
  const c = Math.cos((turn * Math.PI) / 180)
  const s = Math.sin((turn * Math.PI) / 180)
  const a = [c * sx, -s * sy, s * sx, c * sy]
  return [a[0], a[1], x + 0.5 - (a[0] + a[1]) / 2, a[2], a[3], y + 0.5 - (a[2] + a[3]) / 2]
}

/** The shader for a material's instructions. */
export function fragmentShader(m: Pick<Paint, 'stages' | 'swap' | 'alpha_test'>): string {
  const lines: string[] = []
  const swizzle = (table: number) => [0, 2, 4, 6].map((s) => 'rgba'[((m.swap[table] ?? 0xe4) >> s) & 3]).join('')
  const half = (v: number, second: boolean) => (second ? v >> 4 : v & 15)
  // Where results go: the last one first, then three registers.
  const REG = ['r[0]', 'r[1]', 'r[2]', 'r[3]']
  const scales = ['1.', '2.', '4.', '.5']
  for (const s of m.stages) {
    const tex = s[2] < 8 && s[0] < 8 ? `texture2D(map${s[2]},uv${s[0]}).${swizzle((s[3] >> 3) & 3)}` : 'vec4(1.)'
    lines.push(`t=${tex};c=${s[1] === 255 ? 'vec4(0.)' : `corner.${swizzle((s[3] >> 1) & 3)}`};`)
    const konst = (sel: number, alpha: boolean) => {
      if (sel < 8) return `${alpha ? 'float' : 'vec3'}(${((8 - sel) / 8).toFixed(3)})`
      if (sel < 16) return `k[${sel & 3}].${alpha ? 'a' : 'rgb'}`
      const one = `k[${sel & 3}].${'rgba'[(sel >> 2) & 3]}`
      return alpha ? one : `vec3(${one})`
    }
    const color = (v: number) =>
      v < 8
        ? `r[${v >> 1}].${v & 1 ? 'aaa' : 'rgb'}`
        : (['t.rgb', 't.aaa', 'c.rgb', 'c.aaa', 'vec3(1.)', 'vec3(.5)', konst(s[7] >> 3, false)][v - 8] ?? 'vec3(0.)')
    const alpha = (v: number) => (v < 4 ? `r[${v}].a` : (['t.a', 'c.a', konst(s[11] >> 3, true)][v - 4] ?? '0.'))
    const mix = ([a, b, c, d]: string[], op: number, end: number, one: string) => {
      const bias = (op >> 4) & 3
      // Comparing is only told apart by the red parts.
      if (bias === 3) {
        const test = (op & 1 ? 'abs' : '') + (one === 'vec3' ? `((${a}).r-(${b}).r)` : `(${a}-${b})`)
        return `${d}+(${op & 1 ? `${test}<.002` : `${test}>.002`}?${c}:${one}(0.))`
      }
      const sum = `(${d}${op & 1 ? '-' : '+'}mix(${a},${b},${c})${['', '+.5', '-.5'][bias]})*${scales[op >> 6]}`
      return end & 1 ? `clamp(${sum},0.,1.)` : sum
    }
    const parts = (at: number, of: (v: number) => string) => [half(s[at], false), half(s[at], true), half(s[at + 1], false), half(s[at + 1], true)].map(of)
    lines.push(`vec3 rgb${lines.length}=${mix(parts(4, color), s[6], s[7], 'vec3')};`)
    lines.push(`${REG[(s[11] >> 1) & 3]}.a=${mix(parts(8, alpha), s[10], s[11], 'float')};`)
    lines.push(`${REG[(s[7] >> 1) & 3]}.rgb=rgb${lines.length - 2};`)
  }
  const [how, low, high] = m.alpha_test
  const test = (kind: number, ref: number) => {
    const v = (ref / 255).toFixed(4)
    return ['false', `r[0].a<${v}`, `abs(r[0].a-${v})<.002`, `r[0].a<=${v}`, `r[0].a>${v}`, `abs(r[0].a-${v})>=.002`, `r[0].a>=${v}`, 'true'][kind]
  }
  const both = `(${test(how & 7, low)})${how & 128 ? '||' : '&&'}(${test((how >> 4) & 7, high)})`
  return `precision highp float;
uniform sampler2D ${[0, 1, 2, 3, 4, 5, 6, 7].map((i) => `map${i}`).join(',')};
uniform vec4 registers[3],k[4];
varying vec2 ${[0, 1, 2, 3, 4, 5].map((i) => `uv${i}`).join(',')};varying vec4 corner;
void main(){
vec4 r[4];r[0]=vec4(0.);r[1]=registers[0];r[2]=registers[1];r[3]=registers[2];vec4 t,c;
${lines.join('\n')}
if(!(${both}))discard;
gl_FragColor=clamp(r[0],0.,1.);
}`.replace(/uv[67]/g, 'uv5')
}

const VERTEX = `precision highp float;
attribute vec2 position;attribute vec4 colors;attribute vec2 st0,st1,st2,st3,st4,st5;
uniform vec3 x,y;uniform vec2 size;
varying vec2 uv0,uv1,uv2,uv3,uv4,uv5;varying vec4 corner;
void main(){vec3 p=vec3(position,1.);corner=colors;uv0=st0;uv1=st1;uv2=st2;uv3=st3;uv4=st4;uv5=st5;
gl_Position=vec4(dot(x,p)*2./size.x,dot(y,p)*2./size.y,0.,1.);}`

const COORDS = 6

/** A layout on the shared canvas. Throws when it can't be drawn here. */
export class ChannelView {
  #gl: WebGLRenderingContext
  #layout: Layout
  #textures: WebGLTexture[]
  #blank: WebGLTexture
  #buffer: WebGLBuffer
  #programs: { program: WebGLProgram; at: (name: string) => WebGLUniformLocation | null }[]

  constructor(data: { scene: Layout; blob: ArrayBuffer }) {
    const gl = bannerCanvas().getContext('webgl')
    if (!gl) throw new Error('no WebGL')
    this.#gl = gl
    this.#layout = data.scene
    const texture = (w: number, h: number, pixels: Uint8Array<ArrayBuffer>) => {
      const t = gl.createTexture()
      gl.bindTexture(gl.TEXTURE_2D, t)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
      return t
    }
    this.#textures = data.scene.textures.map((t) => texture(t.width, t.height, new Uint8Array(data.blob, t.at, t.width * t.height * 4)))
    this.#blank = texture(1, 1, new Uint8Array(4))
    this.#buffer = gl.createBuffer()
    this.#programs = data.scene.materials.map((m) => this.#program(m))
  }

  #program(m: Paint) {
    const gl = this.#gl
    const program = gl.createProgram()
    for (const [kind, text] of [
      [gl.VERTEX_SHADER, VERTEX],
      [gl.FRAGMENT_SHADER, fragmentShader(m)],
    ] as const) {
      const s = gl.createShader(kind)
      if (!s) throw new Error('no shader')
      gl.shaderSource(s, text)
      gl.compileShader(s)
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`shader: ${gl.getShaderInfoLog(s)}`)
      gl.attachShader(program, s)
      gl.deleteShader(s)
    }
    ;['position', 'colors', 'st0', 'st1', 'st2', 'st3', 'st4', 'st5'].forEach((a, i) => gl.bindAttribLocation(program, i, a))
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(`program: ${gl.getProgramInfoLog(program)}`)
    const found = new Map<string, WebGLUniformLocation | null>()
    const at = (name: string) => {
      if (!found.has(name)) found.set(name, gl.getUniformLocation(program, name))
      return found.get(name) ?? null
    }
    return { program, at }
  }

  draw(seconds: number) {
    const gl = this.#gl
    const l = this.#layout
    gl.viewport(0, 0, gl.canvas.width, gl.canvas.height)
    // It covers its whole place: the page never shows through.
    gl.colorMask(true, true, true, true)
    gl.clearColor(0, 0, 0, 1)
    gl.clear(gl.COLOR_BUFFER_BIT)
    gl.colorMask(true, true, true, false)
    gl.disable(gl.DEPTH_TEST)
    gl.disable(gl.CULL_FACE)
    const { panes, materials } = moved(l, moment(l, seconds))
    const at: { m: number[]; alpha: number; seen: boolean }[] = []
    for (const p of panes) {
      const [x, y, z, rx, ry, rz, sx, sy, w, h] = p.place
      const turn = Math.PI / 180
      const own = place([sx, sy, 1], [rx * turn, ry * turn, rz * turn], [x, y, z])
      const parent = p.parent === null ? null : at[p.parent]
      const here = {
        m: parent ? multiply(parent.m, own) : own,
        // For what is in it, below.
        alpha: p.spread ? p.alpha * (parent?.alpha ?? 1) : (parent?.alpha ?? 1),
        seen: p.visible && (parent?.seen ?? true),
      }
      at.push(here)
      if (!p.picture || !here.seen) continue
      this.#picture(p, p.picture, here.m, p.alpha * (parent?.alpha ?? 1), materials[p.picture.material], w, h)
    }
    gl.colorMask(true, true, true, true)
  }

  #picture(p: Pane, pic: NonNullable<Pane['picture']>, m: number[], alpha: number, paint: Paint, w: number, h: number) {
    if (alpha <= 0) return
    const gl = this.#gl
    const { program, at } = this.#programs[pic.material]
    gl.useProgram(program)
    const left = (-w * (p.origin % 3)) / 2
    const top = (h * Math.floor(p.origin / 3)) / 2
    const spots = paint.coords.slice(0, COORDS).map(([from, by]) => {
      const uv = pic.uvs[from - 4] ?? pic.uvs[0] ?? [0, 0, 1, 0, 0, 1, 1, 1]
      const srt = paint.srts[(by - 30) / 3]
      return { uv, map: by < 60 && srt ? slide(srt) : [1, 0, 0, 0, 1, 0] }
    })
    const size = 6 + COORDS * 2
    const d = new Float32Array(4 * size)
    for (let i = 0; i < 4; i++) {
      const o = i * size
      d[o] = left + (i % 2) * w
      d[o + 1] = top - (i >> 1) * h
      for (let k = 0; k < 4; k++) d[o + 2 + k] = paint.from[k === 3 ? 1 : 0] ? pic.colors[i * 4 + k] : paint.color[k]
      d[o + 5] *= alpha
      spots.forEach(({ uv, map }, k) => {
        const [u, v] = [uv[i * 2], uv[i * 2 + 1]]
        d[o + 6 + k * 2] = map[0] * u + map[1] * v + map[2]
        d[o + 7 + k * 2] = map[3] * u + map[4] * v + map[5]
      })
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, this.#buffer)
    gl.bufferData(gl.ARRAY_BUFFER, d, gl.DYNAMIC_DRAW)
    let offset = 0
    ;[2, 4, 2, 2, 2, 2, 2, 2].forEach((n, i) => {
      gl.enableVertexAttribArray(i)
      gl.vertexAttribPointer(i, n, gl.FLOAT, false, size * 4, offset)
      offset += n * 4
    })
    gl.uniform3f(at('x'), m[0], m[1], m[3])
    gl.uniform3f(at('y'), m[4], m[5], m[7])
    gl.uniform2fv(at('size'), this.#layout.size)
    gl.uniform4fv(at('registers[0]'), paint.registers)
    gl.uniform4fv(at('k[0]'), paint.constants)
    for (let i = 0; i < 8; i++) {
      gl.activeTexture(gl.TEXTURE0 + i)
      const map = paint.maps[i]
      const t = map && this.#layout.textures[map.texture]
      gl.bindTexture(gl.TEXTURE_2D, (t && this.#textures[map.texture]) || this.#blank)
      const whole = (n: number) => (n & (n - 1)) === 0
      // Only sizes that are powers of two can be repeated, here as on the Wii.
      const wrap = (k: number) => (t && whole(t.width) && whole(t.height) ? [gl.CLAMP_TO_EDGE, gl.REPEAT, gl.MIRRORED_REPEAT][map.wrap[k]] : gl.CLAMP_TO_EDGE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap(0) ?? gl.CLAMP_TO_EDGE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap(1) ?? gl.CLAMP_TO_EDGE)
      gl.uniform1i(at(`map${i}`), i)
    }
    const [kind, src, dst] = paint.blend
    if (kind === 1 || kind === 3) {
      const factors = (other: number) => [gl.ZERO, gl.ONE, other, other + 1, gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.DST_ALPHA, gl.ONE_MINUS_DST_ALPHA]
      gl.enable(gl.BLEND)
      gl.blendEquation(kind === 3 ? gl.FUNC_REVERSE_SUBTRACT : gl.FUNC_ADD)
      if (kind === 3) gl.blendFunc(gl.ONE, gl.ONE)
      else gl.blendFunc(factors(gl.DST_COLOR)[src] ?? gl.ONE, factors(gl.SRC_COLOR)[dst] ?? gl.ZERO)
    } else gl.disable(gl.BLEND)
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    // The other banners on this canvas count on it.
    gl.blendEquation(gl.FUNC_ADD)
  }

  end() {
    const gl = this.#gl
    for (const t of [...this.#textures, this.#blank]) gl.deleteTexture(t)
    gl.deleteBuffer(this.#buffer)
    for (const p of this.#programs) gl.deleteProgram(p.program)
  }
}

