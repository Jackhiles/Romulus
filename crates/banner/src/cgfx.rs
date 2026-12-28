//! The 3DS model format CGFX. Offsets are counted from where they stand. Only what banners
//! use is read: one model, its textures, skeleton and movement.

use crate::bytes::Bytes;
use crate::scene::*;
use crate::texture::to_rgba;

/// No banner comes near these; they keep a damaged file from taking forever.
const MAX_LIST: usize = 512;
const MAX_CORNERS: usize = 1 << 16;

type V3 = [f32; 3];

/// The model of the first file with those of the others added. A texture is taken from the
/// last file that has it: languages replace the common ones so.
pub fn scene(files: &[Vec<u8>]) -> Option<Scene> {
    let mut s = Scene::default();
    for d in files.iter().rev() {
        for (name, at) in things(Bytes(d), TEXTURES) {
            // One that can't be read is left out: the rest is worth showing.
            if let Some((width, height, rgba)) = texture(Bytes(d), at) {
                let at = s.put(rgba);
                s.textures.push(Texture {
                    name,
                    width,
                    height,
                    at,
                });
            }
        }
    }
    for d in files {
        add_model(Bytes(d), &mut s);
    }
    (!s.draws.is_empty()).then_some(s)
}

/// Kinds of things in a file.
const MODELS: usize = 0;
const TEXTURES: usize = 1;
const BONE_MOVEMENT: usize = 9;
const MATERIAL_MOVEMENT: usize = 10;

fn things(b: Bytes, kind: usize) -> Vec<(String, usize)> {
    if !b.0.starts_with(b"CGFX") {
        return Vec::new();
    }
    dict(b, 0x1c + kind * 8)
}

fn add_model(b: Bytes, s: &mut Scene) -> Option<()> {
    let (_, model) = things(b, MODELS).into_iter().next()?;
    let (bones, materials) = (s.bones.len(), s.materials.len());
    read_model(b, model, s)?;
    if let Some((_, at)) = things(b, BONE_MOVEMENT).into_iter().next() {
        let frames = frames(b, at);
        for (name, e) in dict(b, at + 0x18) {
            let bone = s.bones[bones..].iter().position(|x| x.name == name);
            s.motion
                .extend(bone.and_then(|i| motion(b, e, bones + i, frames)));
        }
    }
    if let Some((_, at)) = things(b, MATERIAL_MOVEMENT).into_iter().next() {
        let frames = frames(b, at);
        for (name, e) in dict(b, at + 0x18) {
            let change = change(b, e, &name, s, materials, frames);
            s.changes.extend(change);
        }
    }
    Some(())
}

/// A count and the offset of that many offsets.
fn list(b: Bytes, at: usize) -> Vec<usize> {
    let n = b.u32(at).unwrap_or(0) as usize;
    let Some(p) = b.ptr(at + 4).filter(|_| n <= MAX_LIST) else {
        return Vec::new();
    };
    (0..n).filter_map(|i| b.ptr(p + i * 4)).collect()
}

/// A count and the offset of a dictionary: names and where their things are.
fn dict(b: Bytes, at: usize) -> Vec<(String, usize)> {
    let n = b.u32(at).unwrap_or(0) as usize;
    let Some(p) = b.ptr(at + 4).filter(|_| n <= MAX_LIST) else {
        return Vec::new();
    };
    (0..n)
        .filter_map(|i| {
            let e = p + 0x1c + i * 16;
            Some((b.text(b.ptr(e + 8)?)?, b.ptr(e + 12)?))
        })
        .collect()
}

fn texture(b: Bytes, at: usize) -> Option<(usize, usize, Vec<u8>)> {
    let (h, w) = (b.u32(at + 0x18)? as usize, b.u32(at + 0x1c)? as usize);
    let image = b.ptr(at + 0x38)?;
    let data = b.get(b.ptr(image + 12)?, b.u32(image + 8)? as usize)?;
    Some((w, h, to_rgba(data, w, h, b.u32(at + 0x34)?)?))
}

fn read_model(b: Bytes, at: usize, s: &mut Scene) -> Option<()> {
    let (first_bone, first_material) = (s.bones.len(), s.materials.len());
    if b.u32(at)? & 0x80 != 0
        && let Some(skeleton) = b.ptr(at + 0xe0)
    {
        let found = dict(b, skeleton + 0x18);
        for (i, (name, o)) in found.iter().enumerate() {
            let parent = b.u32(o + 12)? as usize;
            s.bones.push(Bone {
                name: name.clone(),
                // Always an earlier one, so nothing can go round in circles.
                parent: (parent < i).then_some(first_bone + parent),
                scale: b.floats(o + 0x20)?,
                rotate: b.floats(o + 0x2c)?,
                translate: b.floats(o + 0x38)?,
            });
        }
    }
    for (name, o) in dict(b, at + 0xbc) {
        let m = material(b, o, name, &s.textures)?;
        s.materials.push(m);
    }
    let shapes = list(b, at + 0xc4);
    for mesh in list(b, at + 0xb4) {
        let shape = *shapes.get(b.u32(mesh + 0x18)? as usize)?;
        let material = first_material + b.u32(mesh + 0x1c)? as usize;
        // Hidden, or with a texture that only another language has.
        if s.materials.get(material).is_none_or(|m| m.incomplete) || b.u8(mesh + 0x24)? & 1 == 0 {
            continue;
        }
        read_shape(b, shape, material, first_bone, s);
    }
    Some(())
}

/// What a corner has, by the format's numbers.
const POSITION: u32 = 0;
const NORMAL: u32 = 1;
const COLOR: u32 = 3;
const UV0: u32 = 4;
const UV1: u32 = 5;
const BONES: u32 = 7;
const WEIGHTS: u32 = 8;

struct Attribute {
    name: u32,
    /// In the file; the step to the next corner's is 0 when all have the same.
    at: usize,
    step: usize,
    kind: u32,
    size: usize,
    scale: f32,
}

impl Attribute {
    fn get(&self, b: Bytes, i: usize) -> Option<[f32; 4]> {
        let at = self.at + i * self.step;
        // Three numbers are a solid colour.
        let mut out = [0.0, 0.0, 0.0, 1.0];
        for (k, v) in out.iter_mut().enumerate().take(self.size) {
            *v = self.scale
                * match self.kind {
                    0x1400 => f32::from(b.u8(at + k)? as i8),
                    0x1401 => f32::from(b.u8(at + k)?),
                    0x1402 => f32::from(b.u16(at + k * 2)? as i16),
                    0x1403 => f32::from(b.u16(at + k * 2)?),
                    _ => b.f32(at + k * 4)?,
                };
        }
        Some(out)
    }
}

fn attributes(b: Bytes, shape: usize) -> Option<(Vec<Attribute>, usize)> {
    let mut found = Vec::new();
    let mut corners = 0;
    for v in list(b, shape + 0x38) {
        match b.u32(v)? {
            0x4000_0002 => {
                let step = b.u32(v + 0x24)? as usize;
                let raw = b.ptr(v + 0x18)?;
                corners = (b.u32(v + 0x14)? as usize).checked_div(step)?;
                for a in list(b, v + 0x28) {
                    found.push(Attribute {
                        name: b.u32(a + 4)?,
                        at: raw + b.u32(a + 0x30)? as usize,
                        step,
                        kind: b.u32(a + 0x24)?,
                        size: b.u32(a + 0x28)?.min(4) as usize,
                        scale: b.f32(a + 0x2c)?,
                    });
                }
            }
            0x8000_0000 => found.push(Attribute {
                name: b.u32(v + 4)?,
                at: b.ptr(v + 0x1c)?,
                step: 0,
                kind: 0x1406,
                size: b.u32(v + 0x10)?.min(4) as usize,
                scale: 1.0,
            }),
            _ => {}
        }
    }
    (corners > 0 && corners <= MAX_CORNERS).then_some((found, corners))
}

fn read_shape(
    b: Bytes,
    shape: usize,
    material: usize,
    first_bone: usize,
    s: &mut Scene,
) -> Option<()> {
    let (attributes, corners) = attributes(b, shape)?;
    let of = |name| attributes.iter().find(|a| a.name == name);
    let position = of(POSITION)?;
    let offset: V3 = b.floats(shape + 0x20)?;
    for part in list(b, shape + 0x2c) {
        let n = b.u32(part)? as usize;
        let table = b.ptr(part + 4);
        let bones: Vec<usize> = (0..n.min(MAX_LIST))
            .filter_map(|i| Some(b.u32(table? + i * 4)? as usize))
            .map(|i| first_bone + i)
            .filter(|i| *i < s.bones.len())
            .collect();
        // 0: everything hangs on the first bone, 1: each corner on one, 2: on several.
        let skin = b.u32(part + 8)?;
        let mut vertices = Vec::with_capacity(corners * STRIDE * 4);
        for i in 0..corners {
            let get = |name, none| of(name).map_or(Some(none), |a| a.get(b, i));
            let p = position.get(b, i)?;
            let p: V3 = [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
            let normal = get(NORMAL, [0.0, 0.0, 1.0, 0.0])?;
            let normal: V3 = [normal[0], normal[1], normal[2]];
            let mut on = [0.0; 4];
            let mut weights = [1.0, 0.0, 0.0, 0.0];
            if skin > 0 {
                on = get(BONES, on)?;
            }
            if skin == 2 {
                weights = get(WEIGHTS, weights)?;
                let sum: f32 = weights.iter().sum();
                if sum > 0.0 {
                    weights = weights.map(|w| w / sum);
                }
            }
            let (uv0, uv1) = (get(UV0, [0.0; 4])?, get(UV1, [0.0; 4])?);
            let all = p
                .into_iter()
                .chain(normal)
                .chain([uv0[0], uv0[1], uv1[0], uv1[1]])
                .chain(get(COLOR, [1.0; 4])?)
                .chain(on)
                .chain(weights);
            vertices.extend(all.flat_map(f32::to_le_bytes));
        }
        let triangles = triangles(b, part, corners)?;
        if triangles.is_empty() {
            continue;
        }
        let vertices = s.put(vertices);
        let index_count = triangles.len();
        let indices = s.put(triangles.into_iter().flat_map(u16::to_le_bytes));
        s.draws.push(Draw {
            material,
            vertices,
            count: corners,
            indices,
            index_count,
            bones,
            smooth: skin == 2,
        });
    }
    Some(())
}

fn triangles(b: Bytes, part: usize, corners: usize) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    for faces in list(b, part + 12) {
        for f in list(b, faces) {
            let wide = b.u32(f)? == 0x1403;
            let raw = b.get(b.ptr(f + 12)?, b.u32(f + 8)? as usize)?;
            let ix: Vec<u16> = if wide {
                raw.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect()
            } else {
                raw.iter().map(|i| u16::from(*i)).collect()
            };
            match b.u8(f + 4)? {
                0 => out.extend(ix.as_chunks::<3>().0.iter().flatten()),
                // A strip (every second one is the other way round), or a fan.
                1 => out.extend(ix.windows(3).enumerate().flat_map(|(i, w)| {
                    if i % 2 == 0 {
                        [w[0], w[1], w[2]]
                    } else {
                        [w[1], w[0], w[2]]
                    }
                })),
                _ => out.extend(ix.get(1..)?.windows(2).flat_map(|w| [ix[0], w[0], w[1]])),
            }
        }
    }
    out.iter().all(|i| usize::from(*i) < corners).then_some(out)
}

fn material(b: Bytes, o: usize, name: String, textures: &[Texture]) -> Option<Material> {
    // Emission, ambient, diffuse, two speculars, then the six constants.
    let color = |i: usize| b.floats::<4>(o + 0x24 + i * 16);
    let mut maps = Vec::new();
    let mut incomplete = false;
    for i in 0..3 {
        maps.push(b.ptr(o + 0x274 + i * 4).and_then(|m| {
            // The texture is named, not pointed to.
            let name = b.text(b.ptr(b.ptr(m + 8)? + 0x18)?)?;
            let how = b.u32(m + 0x24)?;
            let texture = textures.iter().position(|t| t.name == name);
            incomplete |= texture.is_none();
            Some(Map {
                texture: texture?,
                wrap: [how >> 12 & 7, how >> 8 & 7],
            })
        }));
    }
    let mut coords = Vec::new();
    for i in 0..(b.u32(o + 0x168)?.min(3) as usize) {
        let c = o + 0x16c + i * 0x58;
        let m: [f32; 8] = b.floats(c + 0x28)?;
        coords.push(Coord {
            source: b.u32(c)?,
            kind: b.u32(c + 4)?,
            matrix: [m[0], m[1], m[3], m[4], m[5], m[7]],
            translate: b.floats(c + 0x1c)?,
        });
    }
    let shader = b.ptr(o + 0x288)?;
    // The chip's commands: a value, then where it goes, then the rest of a run.
    let command = |head: u32| {
        (shader..shader + 0x300)
            .step_by(4)
            .find(|p| b.u32(p + 4) == Some(head))
    };
    let mut stages = Vec::new();
    for register in [0xc0, 0xc8, 0xd0, 0xd8, 0xf0, 0xf8] {
        let p = command(0x804f_0000 | register)?;
        // Which of the material's colours is the constant.
        let constant = match b.u32(p.checked_sub(4)?)? {
            i @ 0..=5 => color(5 + i as usize)?,
            i @ 6..=10 => color(i as usize - 6)?,
            _ => [0.0; 4],
        };
        stages.push(Stage {
            source: b.u32(p)?,
            operand: b.u32(p + 8)?,
            combine: b.u32(p + 12)?,
            scale: b.u32(p + 20)?,
            constant,
        });
    }
    let find = |register: u32| {
        (shader..shader + 0x300).step_by(4).find_map(|p| {
            let head = b.u32(p + 4)?;
            (head & 0xffff == register && head & 0x7ff0_0000 == 0 && head >> 16 & 15 != 0)
                .then(|| b.u32(p))?
        })
    };
    let depth = b.u32(o + 0x118)?;
    Some(Material {
        name,
        incomplete,
        layer: b.u32(o + 0x20)?.min(3),
        maps,
        coords,
        stages,
        keep: find(0xe0).unwrap_or(0),
        kept: b.floats(shader).unwrap_or([0.0; 4]),
        blend: b.u32(o + 0x148)?,
        depth_test: depth & 1 != 0,
        depth_write: depth & 2 != 0,
        sides: b.u32(o + 0x110)?.min(2),
        alpha_test: find(0x104).unwrap_or(0),
        emission: color(0)?,
        ambient: color(1)?,
        diffuse: color(2)?,
    })
}

fn frames(b: Bytes, at: usize) -> f32 {
    b.f32(at + 0x14).unwrap_or(0.0).clamp(0.0, 100_000.0)
}

fn motion(b: Bytes, e: usize, bone: usize, frames: f32) -> Option<Motion> {
    if b.u32(e + 0x10)? != 5 {
        return None;
    }
    let flags = b.u32(e)?;
    let mut curves: [Option<Curve>; 9] = Default::default();
    for (i, c) in curves.iter_mut().enumerate() {
        // The seventh place is never used.
        let slot = if i < 6 { i } else { i + 1 };
        *c = value(
            b,
            e + 0x14 + slot * 4,
            flags >> slot & 1 != 0,
            flags >> (16 + slot) & 1 != 0,
        );
    }
    Some(Motion {
        bone,
        frames,
        curves,
    })
}

/// A value of a movement: a number for good, or a curve; None when it doesn't change.
fn value(b: Bytes, at: usize, fixed: bool, missing: bool) -> Option<Curve> {
    if missing {
        return None;
    }
    if fixed {
        let v = b.f32(at)?;
        return Some(Curve {
            kind: 0,
            keys: vec![[0.0, v, 0.0, 0.0]],
        });
    }
    curve(b, b.ptr(at)?)
}

/// `Materials["name"].TextureCoordinators[0].Translate` and the like.
fn change(b: Bytes, e: usize, path: &str, s: &Scene, first: usize, frames: f32) -> Option<Change> {
    let (name, rest) = path.strip_prefix("Materials[\"")?.split_once("\"].")?;
    let material = first + s.materials[first..].iter().position(|m| m.name == name)?;
    let flags = b.u32(e)?;
    let index = |rest: &str| {
        rest.split_once('[')?
            .1
            .split_once(']')?
            .0
            .parse::<usize>()
            .ok()
    };
    let part = |i: usize, of: usize| {
        value(
            b,
            e + 0x14 + i * 4,
            flags >> i & 1 != 0,
            flags >> (of + i) & 1 != 0,
        )
    };
    let what = if rest.starts_with("TextureCoordinators") && rest.ends_with(".Translate") {
        What::Slide {
            coord: index(rest)?,
            curves: [part(0, 2), part(1, 2)],
        }
    } else if rest.starts_with("TextureMappers") && rest.ends_with(".Texture") {
        let textures = list(b, e + 0x18)
            .into_iter()
            .map(|t| {
                let name = b.text(b.ptr(t + 0x18)?)?;
                s.textures.iter().position(|t| t.name == name)
            })
            .collect::<Option<Vec<_>>>()?;
        What::Swap {
            map: index(rest)?,
            textures,
            curve: curve(b, b.ptr(e + 0x14)?)?,
        }
    } else if rest == "MaterialColor.Diffuse" {
        What::Diffuse {
            curves: [part(0, 4), part(1, 4), part(2, 4), part(3, 4)],
        }
    } else {
        return None;
    };
    Some(Change {
        material,
        frames,
        what,
    })
}

fn curve(b: Bytes, at: usize) -> Option<Curve> {
    let mut out: Option<Curve> = None;
    for s in list_at(b, at + 0x10) {
        let (how, n) = (b.u32(s + 8)?, b.u32(s + 12)? as usize);
        if n == 0 || n > 10_000 {
            return None;
        }
        let kind = how >> 2 & 7;
        let from = s + 0x14;
        let f = |at| b.f32(at);
        let keys = (0..n)
            .map(|i| match how >> 5 & 7 {
                // Time, value and both slopes; one slope; none.
                0 => b.floats(from + i * 16),
                3 => {
                    let [t, v, k]: V3 = b.floats(from + i * 12)?;
                    Some([t, v, k, k])
                }
                6 => Some([f(from + i * 8)?, f(from + i * 8 + 4)?, 0.0, 0.0]),
                // Squeezed ones aren't known well enough: that part stays still.
                _ => None,
            })
            .collect::<Option<Vec<[f32; 4]>>>()?;
        match &mut out {
            Some(c) => c.keys.extend(keys),
            None => out = Some(Curve { kind, keys }),
        }
    }
    let out = out?;
    // In order, or it was read wrong.
    let ordered = out.keys.is_sorted_by(|a, b| a[0] <= b[0]);
    (out.kind <= 2 && ordered).then_some(out)
}

/// A count, directly followed by that many offsets.
fn list_at(b: Bytes, at: usize) -> Vec<usize> {
    let n = b.u32(at).unwrap_or(0) as usize;
    if n > MAX_LIST {
        return Vec::new();
    }
    (0..n).filter_map(|i| b.ptr(at + 4 + i * 4)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn curves() {
        let f = |v: f32| v.to_bits();
        // One segment (8 bytes on), smooth with one slope, two keys.
        let mut w = vec![0, 0, 0, 4, 1, 4, 0, f(60.0), 0x68, 2, 0];
        w.extend([f(0.0), f(1.0), f(0.5), f(60.0), f(2.0), f(-0.5)]);
        let d = file(&w);
        let c = curve(Bytes(&d), 0).unwrap();
        assert_eq!(c.kind, 2);
        assert_eq!(c.keys, [[0.0, 1.0, 0.5, 0.5], [60.0, 2.0, -0.5, -0.5]]);
        // Keys out of order, an unknown packing, cut short.
        w[14] = f(-1.0);
        assert!(curve(Bytes(&file(&w)), 0).is_none());
        w[8] = 0xa8;
        assert!(curve(Bytes(&file(&w)), 0).is_none());
        assert!(curve(Bytes(&d[..60]), 0).is_none());
    }

    #[test]
    fn faces() {
        let part = |kind: u32| {
            // part, faces list -> faces, list -> face, raw indices.
            file(&[
                0,
                0,
                0,
                1,
                4,
                4, // part; its list of one at 0x14 -> 0x18
                1,
                4,
                4, // list of one at 0x20 -> 0x24
                0x1401,
                kind,
                4,
                4,
                0x0302_0100,
            ])
        };
        assert_eq!(
            triangles(Bytes(&part(1)), 0, 4).unwrap(),
            [0, 1, 2, 2, 1, 3]
        );
        assert_eq!(
            triangles(Bytes(&part(2)), 0, 4).unwrap(),
            [0, 1, 2, 0, 2, 3]
        );
        // A corner that isn't there.
        assert!(triangles(Bytes(&part(1)), 0, 3).is_none());
    }

    #[test]
    fn damaged_files_are_refused() {
        assert!(scene(&[]).is_none());
        assert!(scene(&[Vec::new()]).is_none());
        let mut d = b"CGFX".to_vec();
        d.extend([0xff; 400]);
        assert!(scene(&[d]).is_none());
        let mut d = b"CGFX".to_vec();
        d.extend([4; 400]);
        assert!(scene(&[d]).is_none());
    }
}
