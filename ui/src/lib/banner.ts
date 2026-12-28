// Draws a banner (crates/banner): the 3D model a 3DS shows for a game on its menu. The
// model says what the 3DS' graphics chip does with it, in the chip's own numbers; this turns
// that into WebGL. The chip has six "combiners" that mix textures and colours one after the
// other: each material gets a shader written from its six.

import type { Layout } from './channel'

/** Numbers per corner, as crates/banner/src/scene.rs packs them. */
const STRIDE = 22
/** Bones one draw can have: the chip's limit. */
const MAX_BONES = 20

type V3 = [number, number, number]
type V4 = [number, number, number, number]

export interface Curve {
  /** 0 jumps, 1 straight, 2 smooth. */
  kind: number
  /** Time, value, slope before, slope after. */
  keys: V4[]
}

export interface Stage {
  source: number
  operand: number
  combine: number
  scale: number
  constant: V4
}

export interface Material {
  name: string
  layer: number
  maps: ({ texture: number; wrap: [number, number] } | null)[]
  coords: { source: number; kind: number; matrix: number[]; translate: [number, number] }[]
  stages: Stage[]
  keep: number
  kept: V4
  blend: number
  depth_test: boolean
  depth_write: boolean
  sides: number
  alpha_test: number
  emission: V4
  ambient: V4
  diffuse: V4
}

export interface Bone {
  name: string
  parent: number | null
  scale: V3
  rotate: V3
  translate: V3
}

export interface Scene {
  draws: { material: number; vertices: number; count: number; indices: number; index_count: number; bones: number[]; smooth: boolean }[]
  materials: Material[]
  textures: { name: string; width: number; height: number; at: number }[]
  bones: Bone[]
  /** `frames`: length in 60ths of a second. */
  motion: { bone: number; frames: number; curves: (Curve | null)[] }[]
  changes: ({ material: number; frames: number } & (
    | { what: 'slide'; coord: number; curves: (Curve | null)[] }
    | { what: 'swap'; map: number; textures: number[]; curve: Curve }
    | { what: 'diffuse'; curves: (Curve | null)[] }
  ))[]
}

/** What was read of a game, a model or a flat picture, and its large parts. */
export interface Unpacked {
  scene: Scene | Layout
  blob: ArrayBuffer
}

/** Null for an empty answer. */
export function unpack(data: ArrayBuffer): Unpacked | null {
  if (data.byteLength < 8) return null
  const n = new DataView(data).getUint32(0, true)
  const scene = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 4, n))) as Scene | Layout
  return { scene, blob: data.slice(4 + n) }
}

/** A curve's value at time `t`. */
export function curveAt(c: Curve, t: number): number {
  const k = c.keys
  if (t <= k[0][0]) return k[0][1]
  const last = k[k.length - 1]
  if (t >= last[0]) return last[1]
  let lo = 0
  let hi = k.length - 1
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1
    if (k[mid][0] <= t) lo = mid
    else hi = mid
  }
  const [t0, v0, , out] = k[lo]
  const [t1, v1, into] = k[hi]
  const len = t1 - t0
  if (c.kind === 0 || len <= 0) return v0
  const s = (t - t0) / len
  if (c.kind === 1) return v0 + (v1 - v0) * s
  const u = s - 1
  return v0 + (v0 - v1) * (2 * s - 3) * s * s + (t - t0) * u * (u * out + s * into)
}

/** Matrices are 12 numbers: three rows of four, the last of each the movement. */
type M = number[]

export function multiply(a: M, b: M): M {
  const o: M = new Array(12)
  for (let r = 0; r < 12; r += 4)
    for (let c = 0; c < 4; c++) o[r + c] = a[r] * b[c] + a[r + 1] * b[c + 4] + a[r + 2] * b[c + 8] + (c === 3 ? a[r + 3] : 0)
  return o
}

/** Scaled, turned about X, then Y, then Z, and moved. */
export function place(s: V3, r: V3, t: V3): M {
  const [cx, cy, cz] = r.map(Math.cos)
  const [sx, sy, sz] = r.map(Math.sin)
  return [
    cz * cy * s[0], (cz * sy * sx - sz * cx) * s[1], (cz * sy * cx + sz * sx) * s[2], t[0],
    sz * cy * s[0], (sz * sy * sx + cz * cx) * s[1], (sz * sy * cx - cz * sx) * s[2], t[1],
    -sy * s[0], cy * sx * s[1], cy * cx * s[2], t[2],
  ]
}

export function invert(m: M): M {
  const [a, b, c, x, d, e, f, y, g, h, i, z] = m
  const A = e * i - f * h
  const B = f * g - d * i
  const C = d * h - e * g
  const det = a * A + b * B + c * C
  // A bone scaled to nothing: leave it be.
  if (!det) return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]
  const n = [A, c * h - b * i, b * f - c * e, B, a * i - c * g, c * d - a * f, C, b * g - a * h, a * e - b * d].map((v) => v / det)
  const back = (r: number) => -(n[r] * x + n[r + 1] * y + n[r + 2] * z)
  return [n[0], n[1], n[2], back(0), n[3], n[4], n[5], back(3), n[6], n[7], n[8], back(6)]
}

/** The place in a movement of that many frames; it starts over at the end. */
const frame = (seconds: number, frames: number) => (frames > 0 ? (seconds * 60) % frames : 0)

/** Where every bone is after that many seconds, null for how the model was built. */
export function pose(scene: Scene, seconds: number | null): M[] {
  const own = scene.bones.map((b) => ({ s: [...b.scale] as V3, r: [...b.rotate] as V3, t: [...b.translate] as V3 }))
  if (seconds !== null)
    for (const m of scene.motion) {
      const t = frame(seconds, m.frames)
      const o = own[m.bone]
      m.curves.forEach((c, i) => {
        if (c) (i < 3 ? o.s : i < 6 ? o.r : o.t)[i % 3] = curveAt(c, t)
      })
    }
  const out: M[] = []
  scene.bones.forEach((b, i) => {
    const m = place(own[i].s, own[i].r, own[i].t)
    out.push(b.parent === null ? m : multiply(out[b.parent], m))
  })
  return out
}

const SOURCES: Record<number, string> = { 0: 'corner', 1: 'lit', 2: 'shine', 3: 'tex0', 4: 'tex1', 5: 'tex2', 13: 'kept', 15: 'last' }

/** The shader for a material's combiners. */
export function fragmentShader(m: Material): string {
  const f = (v: number) => v.toFixed(5)
  const vec = (v: number[]) => `vec4(${v.map(f).join(',')})`
  const lines: string[] = []
  m.stages.forEach((s, i) => {
    const source = (at: number) => {
      const n = (s.source >> at) & 15
      return n === 14 ? vec(s.constant) : (SOURCES[n] ?? 'vec4(0.)')
    }
    const color = (k: number) => {
      const src = source(k * 4)
      const how = (s.operand >> (k * 4)) & 15
      const part = ['rgb', 'aaa', 'rrr', '', 'ggg', '', 'bbb'][how >> 1] || 'rgb'
      return how & 1 ? `(1.-${src}.${part})` : `${src}.${part}`
    }
    const alpha = (k: number) => {
      const src = source(16 + k * 4)
      const how = (s.operand >> (12 + k * 4)) & 7
      const part = 'argb'[how >> 1]
      return how & 1 ? `(1.-${src}.${part})` : `${src}.${part}`
    }
    const mix = (kind: number, a: string, b: string, c: string, one: string) =>
      [
        a,
        `${a}*${b}`,
        `${a}+${b}`,
        `${a}+${b}-${one}(.5)`,
        `mix(${b},${a},${c})`,
        `${a}-${b}`,
        `${one}(4.*dot(${a}-.5,${b}-.5))`,
        `${one}(4.*dot(${a}-.5,${b}-.5))`,
        `${a}*${b}+${c}`,
        `min(${a}+${b},1.)*${c}`,
      ][kind] ?? a
    const rgb = s.combine & 15
    const dot = rgb === 6 || rgb === 7
    lines.push(`c=clamp(${mix(rgb, color(0), color(1), color(2), 'vec3')}*${f(1 << (s.scale & 3))},0.,1.);`)
    // The second kind of dot product is also the alpha.
    lines.push(
      dot && rgb === 7
        ? 'a=c.r;'
        : `a=clamp((${mix((s.combine >> 16) & 15, alpha(0), alpha(1), alpha(2), 'float')})*${f(1 << ((s.scale >> 16) & 3))},0.,1.);`,
    )
    lines.push('last=vec4(c,a);kept=next;')
    if (i < 4) {
      if ((m.keep >> (8 + i)) & 1) lines.push('next.rgb=c;')
      if ((m.keep >> (12 + i)) & 1) lines.push('next.a=a;')
    }
  })
  let test = ''
  if (m.alpha_test & 1) {
    const ref = f(((m.alpha_test >> 8) & 255) / 255)
    const pass = ['false', 'true', `last.a==${ref}`, `last.a!=${ref}`, `last.a<${ref}`, `last.a<=${ref}`, `last.a>${ref}`, `last.a>=${ref}`]
    test = `if(!(${pass[(m.alpha_test >> 4) & 7]}))discard;`
  }
  return `precision highp float;
uniform sampler2D map0,map1,map2;uniform vec4 emission,ambient,diffuse;uniform float solid;
varying vec2 uv0,uv1,uv2;varying vec4 color;varying vec3 normal;
void main(){
vec4 corner=vec4(color.rgb,color.a*diffuse.a);
vec3 n=normalize(normal);
float light=max(dot(n,normalize(vec3(.25,.55,.8))),0.);
vec4 lit=vec4(clamp(emission.rgb+ambient.rgb*.4+diffuse.rgb*light*.75,0.,1.),diffuse.a);
// Its alpha is light around the edges.
vec4 shine=vec4(vec3(pow(light,24.)*.35),pow(1.-abs(n.z),3.)*.6);
vec4 tex0=texture2D(map0,uv0),tex1=texture2D(map1,uv1),tex2=texture2D(map2,uv2);
vec4 kept=${vec(m.kept)},next=kept,last=corner;vec3 c;float a;
${lines.join('\n')}
${test}
gl_FragColor=vec4(last.rgb,max(last.a,solid));
}`
}

const VERTEX = `precision highp float;
attribute vec3 position,normals;attribute vec4 uvs,colors,bone,weight;
uniform vec4 bones[${MAX_BONES * 3}];uniform vec3 middle;uniform vec2 turn,lens;uniform float away;
uniform vec4 row[6];uniform vec3 kind;uniform vec3 from;
varying vec2 uv0,uv1,uv2;varying vec4 color;varying vec3 normal;
vec3 move(vec4 p,float b){int i=int(b+.5)*3;return vec3(dot(bones[i],p),dot(bones[i+1],p),dot(bones[i+2],p));}
vec3 all(vec4 p){vec3 o=move(p,bone.x)*weight.x;
if(weight.y>0.)o+=move(p,bone.y)*weight.y;if(weight.z>0.)o+=move(p,bone.z)*weight.z;if(weight.w>0.)o+=move(p,bone.w)*weight.w;return o;}
vec3 spin(vec3 p){return vec3(p.x*turn.x+p.z*turn.y,p.y,p.z*turn.x-p.x*turn.y);}
vec2 map(vec4 u,vec4 v,float k,float f){vec4 t=vec4(k>1.5?normalize(normal).xy*.5+.5:f>.5?uvs.zw:uvs.xy,0.,1.);
return vec2(dot(u,t),1.-dot(v,t));}
void main(){
vec3 p=spin(all(vec4(position,1.))-middle);normal=spin(all(vec4(normals,0.)));color=colors;
uv0=map(row[0],row[1],kind.x,from.x);uv1=map(row[2],row[3],kind.y,from.y);uv2=map(row[4],row[5],kind.z,from.z);
float w=away-p.z;gl_Position=vec4(p.xy*lens,(w-away)*.9,w);
}`

/** Blend factors in the chip's order. */
const factors = (gl: WebGLRenderingContext) => [
  gl.ZERO, gl.ONE, gl.SRC_COLOR, gl.ONE_MINUS_SRC_COLOR, gl.DST_COLOR, gl.ONE_MINUS_DST_COLOR,
  gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.DST_ALPHA, gl.ONE_MINUS_DST_ALPHA,
]

/** Half the angle the model is seen under. */
const LENS = Math.tan((15 * Math.PI) / 180)

/** Every corner a draw uses, as the file has them. */
function corners(scene: Scene, blob: ArrayBuffer): V3[][] {
  return scene.draws.map((d) => {
    const v = new Float32Array(blob, d.vertices, d.count * STRIDE)
    const used = new Set(new Uint16Array(blob, d.indices, d.index_count))
    return [...used].map((i) => [...v.subarray(i * STRIDE, i * STRIDE + 3)] as V3)
  })
}

const NOWHERE: M = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]

const moved = (m: M, p: V3) => [0, 4, 8].map((r) => m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2] + m[r + 3]) as V3

/** The middle of the box around them. */
export function middle(points: V3[]): V3 {
  return [0, 1, 2].map((k) => {
    let lo = Infinity
    let hi = -Infinity
    for (const p of points) {
      lo = Math.min(lo, p[k])
      hi = Math.max(hi, p[k])
    }
    return (lo + hi) / 2
  }) as V3
}

/** How far away, looking at `height`, all of it is in the picture, `aspect` times as wide as high, for every
 * angle up to `turn`. */
export function distance(points: V3[], height: number, turn: number, aspect: number): number {
  let away = 0
  for (const angle of [-turn, 0, turn]) {
    const c = Math.cos(angle)
    const s = Math.sin(angle)
    for (const p of points) {
      const [x, y, z] = p
      const wide = Math.abs(x * c + z * s) / aspect
      away = Math.max(away, (1.03 * Math.max(wide, Math.abs(y - height))) / LENS + z * c - x * s)
    }
  }
  return away
}

interface Part {
  draw: Scene['draws'][number]
  layer: number
  center: V3
  vertices: WebGLBuffer
  indices: WebGLBuffer
}

let shared: WebGLRenderingContext | null = null

/** The one canvas all banners are drawn on, one at a time: browsers allow few of these and
 * are slow to give their memory back. Throws when there is no WebGL. */
export function bannerCanvas(): HTMLCanvasElement {
  if (!shared || shared.isContextLost()) shared = document.createElement('canvas').getContext('webgl', { alpha: true, antialias: true })
  if (!shared) throw new Error('no WebGL')
  return shared.canvas as HTMLCanvasElement
}

/** A banner on that canvas. Throws when it can't be drawn here. */
export class BannerView {
  #gl: WebGLRenderingContext
  #scene: Scene
  #rest: M[]
  #textures: WebGLTexture[]
  #blank: WebGLTexture
  #buffers: WebGLBuffer[] = []
  #materials: { program: WebGLProgram; at: (name: string) => WebGLUniformLocation | null }[]
  #draws: Part[]
  #points: V3[]
  /** It turns about its own upright axis; this is how high the middle is. */
  #height: number
  #turn: number
  /** For the canvas' size as it was then. */
  #away = { aspect: 0, distance: 0 }

  /** It will be turned by `turn` at most. */
  constructor(data: { scene: Scene; blob: ArrayBuffer }, turn: number) {
    const gl = bannerCanvas().getContext('webgl')
    if (!gl) throw new Error('no WebGL')
    this.#gl = gl
    const { scene, blob } = data
    this.#scene = scene
    this.#rest = pose(scene, null).map(invert)
    const built = pose(scene, null)
    const parts = corners(scene, blob)
    this.#points = scene.draws.flatMap((d, i) => {
      const m = d.smooth ? NOWHERE : (built[d.bones[0]] ?? NOWHERE)
      return parts[i].map((p) => moved(m, p))
    })
    this.#height = middle(this.#points)[1]
    this.#turn = turn
    this.#textures = scene.textures.map((t) => this.#texture(t.width, t.height, new Uint8Array(blob, t.at, t.width * t.height * 4)))
    // What the chip sees where there is no texture.
    this.#blank = this.#texture(1, 1, new Uint8Array([0, 0, 0, 255]))
    this.#materials = scene.materials.map((m) => this.#program(m))
    const buffer = (kind: number, what: ArrayBufferView<ArrayBuffer>) => {
      const b = gl.createBuffer()
      this.#buffers.push(b)
      gl.bindBuffer(kind, b)
      gl.bufferData(kind, what, gl.STATIC_DRAW)
      return b
    }
    this.#draws = scene.draws.map((draw, i) => ({
      draw,
      layer: scene.materials[draw.material].layer,
      center: middle(parts[i]),
      vertices: buffer(gl.ARRAY_BUFFER, new Float32Array(blob, draw.vertices, draw.count * STRIDE)),
      indices: buffer(gl.ELEMENT_ARRAY_BUFFER, new Uint16Array(blob, draw.indices, draw.index_count)),
    }))
  }

  #texture(w: number, h: number, pixels: Uint8Array<ArrayBuffer>): WebGLTexture {
    const gl = this.#gl
    const t = gl.createTexture()
    gl.bindTexture(gl.TEXTURE_2D, t)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels)
    gl.generateMipmap(gl.TEXTURE_2D)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    return t
  }

  #program(m: Material) {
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
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(`shader of ${m.name}: ${gl.getShaderInfoLog(s)}`)
      gl.attachShader(program, s)
      // Goes with the program.
      gl.deleteShader(s)
    }
    ;['position', 'normals', 'uvs', 'colors', 'bone', 'weight'].forEach((a, i) => gl.bindAttribLocation(program, i, a))
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(`program of ${m.name}: ${gl.getProgramInfoLog(program)}`)
    const found = new Map<string, WebGLUniformLocation | null>()
    const at = (name: string) => {
      if (!found.has(name)) found.set(name, gl.getUniformLocation(program, name))
      return found.get(name) ?? null
    }
    return { program, at }
  }

  /** Draw it as it is `seconds` after it appeared, turned by `angle`. */
  draw(seconds: number, angle: number) {
    const gl = this.#gl
    const scene = this.#scene
    const { width, height } = gl.canvas
    gl.viewport(0, 0, width, height)
    gl.depthMask(true)
    gl.clearColor(0, 0, 0, 0)
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
    const bones = pose(scene, seconds)
    const place = (d: Scene['draws'][number], i: number) => {
      const bone = d.bones[i]
      const m = bones[bone] ?? NOWHERE
      return d.smooth && bones[bone] ? multiply(m, this.#rest[bone]) : m
    }
    const aspect = width / height
    if (this.#away.aspect !== aspect) this.#away = { aspect, distance: distance(this.#points, this.#height, this.#turn, aspect) }
    const away = this.#away.distance
    const blend = factors(gl)

    // Solid things first; the rest from back to front, or the front ones would be painted over.
    const depth = (d: Part) => {
      const [x, , z] = moved(place(d.draw, 0), d.center)
      return z * Math.cos(angle) - x * Math.sin(angle)
    }
    const order = this.#draws
      .map((d) => ({ d, z: d.layer ? depth(d) : 0 }))
      .sort((a, b) => a.d.layer - b.d.layer || a.z - b.z)

    for (const { draw, vertices, indices } of order.map((o) => o.d)) {
      const m = scene.materials[draw.material]
      const { program, at } = this.#materials[draw.material]
      gl.useProgram(program)
      const diffuse = [...m.diffuse]
      const maps = m.maps.map((x) => x?.texture ?? -1)
      const coords = m.coords.map((c) => [...c.matrix])
      for (const c of scene.changes) {
        if (c.material !== draw.material) continue
        const changed = frame(seconds, c.frames)
        if (c.what === 'swap') maps[c.map] = c.textures[Math.round(curveAt(c.curve, changed))] ?? maps[c.map]
        else if (c.what === 'diffuse') c.curves.forEach((k, i) => k && (diffuse[i] = curveAt(k, changed)))
        else if (coords[c.coord])
          c.curves.forEach((k, i) => k && (coords[c.coord][i * 3 + 2] -= curveAt(k, changed) - m.coords[c.coord].translate[i]))
      }

      const palette = new Float32Array(MAX_BONES * 12)
      for (let i = 0; i < MAX_BONES; i++) palette.set(place(draw, i), i * 12)
      gl.uniform4fv(at('bones[0]'), palette)
      const rows = [0, 1, 2].flatMap((i) => {
        const c = coords[i] ?? [1, 0, 0, 0, 1, 0]
        return [c[0], c[1], 0, c[2], c[3], c[4], 0, c[5]]
      })
      gl.uniform4fv(at('row[0]'), rows)
      gl.uniform3fv(at('kind'), [0, 1, 2].map((i) => m.coords[i]?.kind ?? 0))
      gl.uniform3fv(at('from'), [0, 1, 2].map((i) => m.coords[i]?.source ?? 0))
      gl.uniform3f(at('middle'), 0, this.#height, 0)
      gl.uniform2f(at('turn'), Math.cos(angle), Math.sin(angle))
      gl.uniform2f(at('lens'), height / width / LENS, 1 / LENS)
      gl.uniform1f(at('away'), away)
      gl.uniform4fv(at('emission'), m.emission)
      gl.uniform4fv(at('ambient'), m.ambient)
      gl.uniform4fv(at('diffuse'), diffuse)

      for (let i = 0; i < 3; i++) {
        gl.activeTexture(gl.TEXTURE0 + i)
        gl.bindTexture(gl.TEXTURE_2D, this.#textures[maps[i]] ?? this.#blank)
        const wrap = (n: number | undefined) => (n === 2 ? gl.REPEAT : n === 3 ? gl.MIRRORED_REPEAT : gl.CLAMP_TO_EDGE)
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap(m.maps[i]?.wrap[0]))
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap(m.maps[i]?.wrap[1]))
        gl.uniform1i(at(`map${i}`), i)
      }

      const [src, dst] = [(m.blend >> 16) & 15, (m.blend >> 20) & 15]
      const solid = src === 1 && dst === 0
      gl.uniform1f(at('solid'), solid ? 1 : 0)
      if (solid) gl.disable(gl.BLEND)
      else {
        gl.enable(gl.BLEND)
        // The page shows through where nothing was drawn. Light that is only added covers
        // nothing.
        gl.blendFuncSeparate(blend[src] ?? gl.ONE, blend[dst] ?? gl.ZERO, dst === 1 ? gl.ZERO : gl.ONE, dst === 1 ? gl.ONE : gl.ONE_MINUS_SRC_ALPHA)
      }
      if (m.depth_test) gl.enable(gl.DEPTH_TEST)
      else gl.disable(gl.DEPTH_TEST)
      gl.depthFunc(gl.LEQUAL)
      gl.depthMask(m.depth_write)
      if (m.sides) {
        gl.enable(gl.CULL_FACE)
        gl.cullFace(m.sides === 1 ? gl.FRONT : gl.BACK)
      } else gl.disable(gl.CULL_FACE)

      gl.bindBuffer(gl.ARRAY_BUFFER, vertices)
      let offset = 0
      ;[3, 3, 4, 4, 4, 4].forEach((size, i) => {
        gl.enableVertexAttribArray(i)
        gl.vertexAttribPointer(i, size, gl.FLOAT, false, STRIDE * 4, offset)
        offset += size * 4
      })
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indices)
      gl.drawElements(gl.TRIANGLES, draw.index_count, gl.UNSIGNED_SHORT, 0)
    }
  }

  /** Give everything back. */
  end() {
    const gl = this.#gl
    for (const t of [...this.#textures, this.#blank]) gl.deleteTexture(t)
    for (const b of this.#buffers) gl.deleteBuffer(b)
    for (const m of this.#materials) gl.deleteProgram(m.program)
  }
}
