//! A banner's model, ready to draw (ui/src/lib/banner.ts does).

use serde::Serialize;

/// Numbers per corner: position 3, normal 3, two texture positions 2 + 2, colour 4, and
/// four bones (places in [`Draw::bones`]) with their weights.
pub const STRIDE: usize = 22;

#[derive(Debug, Default, Serialize)]
pub struct Scene {
    pub draws: Vec<Draw>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    pub bones: Vec<Bone>,
    /// Bones that move.
    pub motion: Vec<Motion>,
    /// Materials that change.
    pub changes: Vec<Change>,
    /// Everything large; the others say where theirs is.
    #[serde(skip)]
    pub blob: Vec<u8>,
}

/// Triangles of one material.
#[derive(Debug, Serialize)]
pub struct Draw {
    pub material: usize,
    /// Bytes into the blob: 32-bit floats, [`STRIDE`] per corner.
    pub vertices: usize,
    pub count: usize,
    /// 16-bit numbers of corners.
    pub indices: usize,
    pub index_count: usize,
    pub bones: Vec<usize>,
    /// Corners hang on several bones and are where they belong as the model was built;
    /// otherwise they are given as seen from their bone.
    pub smooth: bool,
}

#[derive(Debug, Serialize)]
pub struct Texture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// RGBA.
    pub at: usize,
}

#[derive(Debug, Serialize)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub scale: [f32; 3],
    /// Radians, about X, then Y, then Z.
    pub rotate: [f32; 3],
    pub translate: [f32; 3],
}

/// What the graphics chip is told, mostly in its own numbers.
#[derive(Debug, Serialize)]
pub struct Material {
    pub name: String,
    /// One of its textures isn't there.
    #[serde(skip)]
    pub incomplete: bool,
    /// 0 solid, 1 see-through, 2 and 3 darkening and brightening; drawn in this order.
    pub layer: u32,
    pub maps: Vec<Option<Map>>,
    pub coords: Vec<Coord>,
    /// The texture combiners.
    pub stages: Vec<Stage>,
    /// Which stages keep their result for later ones (register 0xe0).
    pub keep: u32,
    pub kept: [f32; 4],
    pub blend: u32,
    pub depth_test: bool,
    pub depth_write: bool,
    /// 0 both sides are seen, 1 the back, 2 the front.
    pub sides: u32,
    pub alpha_test: u32,
    pub emission: [f32; 4],
    pub ambient: [f32; 4],
    pub diffuse: [f32; 4],
}

#[derive(Debug, Serialize)]
pub struct Map {
    pub texture: usize,
    /// Repeats across and down: 0, 1 not, 2 yes, 3 mirrored.
    pub wrap: [u32; 2],
}

/// Where on a texture a corner is.
#[derive(Debug, Serialize)]
pub struct Coord {
    pub source: u32,
    /// 0 as the model says, 2 a reflection.
    pub kind: u32,
    pub matrix: [f32; 6],
    pub translate: [f32; 2],
}

#[derive(Debug, Serialize)]
pub struct Stage {
    pub source: u32,
    pub operand: u32,
    pub combine: u32,
    pub scale: u32,
    pub constant: [f32; 4],
}

/// A value over time. Keys: time, value, slope before, slope after.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Curve {
    /// 0 jumps, 1 straight, 2 smooth.
    pub kind: u32,
    pub keys: Vec<[f32; 4]>,
}

#[derive(Debug, Serialize)]
pub struct Motion {
    pub bone: usize,
    /// Its length in 60ths of a second; it starts over then.
    pub frames: f32,
    /// Scale, rotation and place, X Y Z each.
    pub curves: [Option<Curve>; 9],
}

#[derive(Debug, Serialize)]
pub struct Change {
    pub material: usize,
    pub frames: f32,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Debug, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum What {
    /// The texture moves.
    Slide {
        coord: usize,
        curves: [Option<Curve>; 2],
    },
    /// Another texture.
    Swap {
        map: usize,
        textures: Vec<usize>,
        curve: Curve,
    },
    Diffuse {
        curves: [Option<Curve>; 4],
    },
}

impl Scene {
    /// One message: the length of the JSON, the JSON, and from the next multiple of 4 the
    /// blob.
    pub fn encode(&self) -> Vec<u8> {
        pack(self, &self.blob)
    }

    /// Add to the blob; where it is.
    pub(crate) fn put(&mut self, d: impl IntoIterator<Item = u8>) -> usize {
        put(&mut self.blob, d)
    }
}

pub(crate) fn put(blob: &mut Vec<u8>, d: impl IntoIterator<Item = u8>) -> usize {
    while !blob.len().is_multiple_of(4) {
        blob.push(0);
    }
    let at = blob.len();
    blob.extend(d);
    at
}

pub(crate) fn pack(head: &impl Serialize, blob: &[u8]) -> Vec<u8> {
    // Plain numbers and text: can't fail.
    let mut json = serde_json::to_vec(head).unwrap_or_default();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut out = Vec::with_capacity(4 + json.len() + blob.len());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(json);
    out.extend(blob);
    out
}
