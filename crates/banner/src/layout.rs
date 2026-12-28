//! A flat menu picture with layers that move, ready to draw (ui/src/lib/channel.ts does): the
//! channel of a Wii game, or a Wii U game's one still picture.

use crate::scene::{Curve, Texture, pack, put};
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Layout {
    /// What is seen, around the middle.
    pub size: [f32; 2],
    pub panes: Vec<Pane>,
    pub materials: Vec<Paint>,
    pub textures: Vec<Texture>,
    /// Plays once, then `run` over and over.
    pub start: Option<Movement>,
    pub run: Option<Movement>,
    #[serde(skip)]
    pub blob: Vec<u8>,
}

/// A place on the picture; later ones are drawn over earlier ones.
#[derive(Debug, Default, Serialize)]
pub struct Pane {
    #[serde(skip)]
    pub name: String,
    /// An earlier one.
    pub parent: Option<usize>,
    pub visible: bool,
    /// What is in it is as see-through as it is.
    pub spread: bool,
    pub alpha: f32,
    /// Which of its nine points is at its place: 0 top left, 4 middle, 8 bottom right.
    pub origin: u8,
    /// Place 3 (Y is up), rotation 3 (degrees), scale 2, size 2.
    pub place: [f32; 10],
    pub picture: Option<Picture>,
}

/// Corners are top left, top right, bottom left, bottom right.
#[derive(Debug, Default, Serialize)]
pub struct Picture {
    pub material: usize,
    pub uvs: Vec<[f32; 8]>,
    pub colors: [f32; 16],
}

/// What the Wii's graphics chip is told, mostly in its own numbers.
#[derive(Debug, Default, Serialize)]
pub struct Paint {
    #[serde(skip)]
    pub name: String,
    pub maps: Vec<Image>,
    /// Place 2, rotation (degrees), scale 2.
    pub srts: Vec<[f32; 5]>,
    /// Which picture coordinates (4 is the first) and which of `srts` (30, 33, ...; 60 none).
    pub coords: Vec<[u8; 2]>,
    /// Colour and alpha come from the corners (1) or from `color` (0).
    pub from: [u8; 2],
    pub color: [f32; 4],
    pub swap: [u8; 4],
    pub stages: Vec<[u8; 12]>,
    pub alpha_test: [u8; 3],
    pub blend: [u8; 3],
    pub registers: [f32; 12],
    pub constants: [f32; 16],
}

#[derive(Debug, Serialize)]
pub struct Image {
    pub texture: usize,
    /// 0 not repeated, 1 repeated, 2 mirrored.
    pub wrap: [u8; 2],
}

#[derive(Debug, Serialize)]
pub struct Movement {
    /// In 60ths of a second.
    pub frames: f32,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Serialize)]
pub struct Track {
    /// A pane, or a material.
    pub of: usize,
    pub what: What,
    /// Which value of `what`.
    pub index: usize,
    pub curve: Curve,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Place,
    Visible,
    /// The corners' 16 numbers, then the alpha.
    Colors,
    /// Material colour 4, registers 12, constants 16.
    Paint,
    /// Five for each of `srts`.
    Slide,
    /// The picture of each of `maps`.
    Swap,
}

/// Without instructions a picture goes from the first colour to the second, times the
/// corners' colour; without a picture there is only that.
const TINTED: [[u8; 12]; 2] = [
    [0, 4, 0, 0, 0x42, 0xf8, 0, 1, 0x21, 0x74, 0, 1],
    [0xff, 4, 0xff, 0, 0x0f, 0xfa, 0, 1, 0x07, 0x75, 0, 1],
];
const PLAIN: [[u8; 12]; 1] = [[0xff, 4, 0xff, 0, 0xfa, 0xff, 0, 1, 0x75, 0x77, 0, 1]];

impl Paint {
    pub fn standard(textured: bool) -> Vec<[u8; 12]> {
        if textured {
            TINTED.to_vec()
        } else {
            PLAIN.to_vec()
        }
    }
}

impl Layout {
    /// One still picture that fills it.
    pub fn still(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        let mut s = Self {
            size: [width as f32, height as f32],
            ..Default::default()
        };
        let at = put(&mut s.blob, rgba);
        s.textures.push(Texture {
            name: String::new(),
            width,
            height,
            at,
        });
        let mut registers = [1.0; 12];
        registers[..4].fill(0.0);
        s.materials.push(Paint {
            maps: vec![Image {
                texture: 0,
                wrap: [0, 0],
            }],
            coords: vec![[4, 60]],
            from: [1, 1],
            swap: [0xe4; 4],
            stages: Paint::standard(true),
            alpha_test: [0x77, 0, 0],
            blend: [1, 4, 5],
            registers,
            ..Default::default()
        });
        let (w, h) = (width as f32, height as f32);
        s.panes.push(Pane {
            visible: true,
            alpha: 1.0,
            origin: 4,
            place: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, w, h],
            picture: Some(Picture {
                material: 0,
                uvs: vec![[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
                colors: [1.0; 16],
            }),
            ..Default::default()
        });
        s
    }

    /// Packed like [`crate::Scene::encode`].
    pub fn encode(&self) -> Vec<u8> {
        pack(self, &self.blob)
    }
}
