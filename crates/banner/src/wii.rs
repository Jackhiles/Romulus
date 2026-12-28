//! A Wii game's channel, from its `opening.bnr`: a U8 archive with `banner.bin` (another one,
//! compressed: a BRLYT layout, BRLAN movements and TPL pictures) and `sound.bin`.

use crate::bytes::{Big, field};
use crate::layout::*;
use crate::lz;
use crate::scene::{Curve, Texture, put};
use crate::tpl;
use std::collections::HashMap;

/// No channel comes near this.
const MAX_LIST: usize = 1024;

const U8_MAGIC: &[u8] = &[0x55, 0xaa, 0x38, 0x2d];

/// The files of a U8 archive by their names in small letters (as on the Wii, capitals make no
/// difference: some games have `banner_Loop.brlan`), without folders.
fn files(d: &[u8]) -> Option<HashMap<String, &[u8]>> {
    let b = Big(d);
    if !d.starts_with(U8_MAGIC) {
        return None;
    }
    let root = b.u32(4)? as usize;
    let n = b.u32(root + 8)? as usize;
    if n > MAX_LIST * 4 {
        return None;
    }
    let names = root + n * 12;
    let mut out = HashMap::new();
    for i in 1..n {
        let e = root + i * 12;
        let head = b.u32(e)?;
        if head >> 24 != 0 {
            continue;
        }
        let name = b.text(names + (head & 0xff_ffff) as usize)?;
        // A broken one is left out.
        if let Some(d) = b.get(b.u32(e + 4)? as usize, b.u32(e + 8)? as usize) {
            out.insert(name.to_ascii_lowercase(), d);
        }
    }
    Some(out)
}

/// The two parts of `opening.bnr`: the channel's archive and its sound.
pub fn open(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    // After a header whose length differs.
    let start = d
        .get(..0x1000.min(d.len()))?
        .windows(4)
        .position(|w| w == U8_MAGIC)?;
    let all = files(d.get(start..)?)?;
    let part = |name: &str| {
        let d: &[u8] = all.get(name)?;
        // A checksum first, and it may be compressed.
        let d = if d.starts_with(b"IMD5") {
            d.get(32..)?
        } else {
            d
        };
        match d.strip_prefix(b"LZ77") {
            Some(d) => lz::unpack(d),
            None => Some(d.to_vec()),
        }
    };
    Some((part("banner.bin")?, part("sound.bin").unwrap_or_default()))
}

pub fn layout(archive: &[u8]) -> Option<Layout> {
    let files = files(archive)?;
    let mut s = Layout::default();
    // In a fixed order, for the same result every time.
    let mut pictures: Vec<_> = files.iter().filter(|f| f.0.ends_with(".tpl")).collect();
    pictures.sort_by_key(|f| f.0);
    for (name, d) in pictures {
        if let Some((width, height, rgba)) = tpl::read(d) {
            let at = put(&mut s.blob, rgba);
            s.textures.push(Texture {
                name: name.clone(),
                width,
                height,
                at,
            });
        }
    }
    let find = |s: &str| files.get(s).copied();
    read_layout(find("banner.brlyt")?, &mut s)?;
    s.start = find("banner_start.brlan").and_then(|d| movement(d, &s));
    s.run = find("banner_loop.brlan")
        .or_else(|| find("banner.brlan"))
        .and_then(|d| movement(d, &s));
    // The menu's buttons cover the lowest quarter, which channels leave unfinished.
    let hidden = s.size[1] / 4.0;
    s.size[1] -= hidden;
    for p in s.panes.iter_mut().filter(|p| p.parent.is_none()) {
        p.place[1] -= hidden / 2.0;
    }
    s.panes.iter().any(|p| p.picture.is_some()).then_some(s)
}

/// The parts of a BRLYT or BRLAN: a name and its bytes with the header, from which offsets
/// are counted.
fn sections<'a>(d: &'a [u8], magic: &[u8]) -> Option<Vec<(&'a [u8], Big<'a>)>> {
    let b = Big(d);
    if !d.starts_with(magic) {
        return None;
    }
    let mut at = usize::from(b.u16(12)?);
    let mut out = Vec::new();
    for _ in 0..b.u16(14)? {
        let size = b.u32(at + 4)? as usize;
        if size < 8 {
            return None;
        }
        out.push((b.get(at, 4)?, Big(b.get(at, size)?)));
        at += size;
    }
    Some(out)
}

fn read_layout(d: &[u8], s: &mut Layout) -> Option<()> {
    let mut names = Vec::new();
    let mut parents = Vec::new();
    let mut last = None;
    for (kind, b) in sections(d, b"RLYT")? {
        match kind {
            b"lyt1" => s.size = b.floats(12)?,
            b"txl1" => {
                for i in 0..usize::from(b.u16(8)?) {
                    names.push(b.text(12 + b.u32(12 + i * 8)? as usize)?);
                }
            }
            b"mat1" => {
                for i in 0..usize::from(b.u16(8)?) {
                    let m = paint(b, b.u32(12 + i * 4)? as usize, &names, &s.textures)?;
                    s.materials.push(m);
                }
            }
            b"pas1" => parents.push(last),
            b"pae1" => {
                parents.pop();
            }
            b"pan1" | b"pic1" | b"wnd1" | b"txt1" | b"bnd1" => {
                let mut p = pane(b)?;
                p.parent = parents.last().copied().flatten();
                p.picture = match kind {
                    b"pic1" => picture(b, 0x4c),
                    // Only what is in the window, not its frame.
                    b"wnd1" => picture(b, b.u32(0x60)? as usize),
                    // Text needs the console's own fonts: left out.
                    _ => None,
                }
                .filter(|p| p.material < s.materials.len());
                last = Some(s.panes.len());
                s.panes.push(p);
            }
            _ => {}
        }
    }
    let [w, h] = s.size;
    (w >= 1.0 && h >= 1.0).then_some(())
}

fn pane(b: Big) -> Option<Pane> {
    let flags = b.u8(8)?;
    Some(Pane {
        name: field(b.get(12, 16)?),
        parent: None,
        visible: flags & 1 != 0,
        spread: flags & 2 != 0,
        alpha: f32::from(b.u8(10)?) / 255.0,
        origin: b.u8(9)?.min(8),
        place: b.floats(0x24)?,
        picture: None,
    })
}

fn colors<const N: usize>(b: Big, at: usize) -> Option<[f32; N]> {
    let d = b.get(at, N)?;
    Some(std::array::from_fn(|i| f32::from(d[i]) / 255.0))
}

fn picture(b: Big, at: usize) -> Option<Picture> {
    Some(Picture {
        colors: colors(b, at)?,
        material: b.u16(at + 16)?.into(),
        uvs: (0..usize::from(b.u8(at + 18)?.min(8)))
            .map(|i| b.floats(at + 20 + i * 32))
            .collect::<Option<_>>()?,
    })
}

fn paint(b: Big, at: usize, names: &[String], textures: &[Texture]) -> Option<Paint> {
    let mut registers = [0.0; 12];
    for (i, r) in registers.iter_mut().enumerate() {
        *r = f32::from(b.u16(at + 0x14 + i * 2)? as i16) / 255.0;
    }
    let flags = b.u32(at + 0x3c)?;
    let count = |shift: u32, bits: u32| (flags >> shift & ((1 << bits) - 1)) as usize;
    let mut p = at + 0x40;
    // The next `n` things of `size` bytes.
    let mut next = |n: usize, size: usize| {
        let from = p;
        p += n * size;
        (0..n).map(move |i| from + i * size)
    };
    let mut maps = Vec::new();
    for m in next(count(0, 4), 4) {
        let name = names.get(usize::from(b.u16(m)?))?;
        maps.push(Image {
            // Stands for one that can't be read, so the others keep their numbers.
            texture: textures
                .iter()
                .position(|t| t.name.eq_ignore_ascii_case(name))
                .unwrap_or(usize::from(u16::MAX)),
            wrap: [b.u8(m + 2)?, b.u8(m + 3)?],
        });
    }
    let srts = next(count(4, 4), 20)
        .map(|a| b.floats(a))
        .collect::<Option<_>>()?;
    let coords = next(count(8, 4), 4)
        .map(|a| Some([b.u8(a + 1)?, b.u8(a + 2)?]))
        .collect::<Option<_>>()?;
    let mut from = [1, 1];
    for a in next(count(25, 1), 4) {
        from = [b.u8(a)?, b.u8(a + 1)?];
    }
    let mut color = [1.0; 4];
    for a in next(count(27, 1), 4) {
        color = colors(b, a)?;
    }
    let mut swap = [0xe4; 4];
    for a in next(count(12, 1), 4) {
        swap = b.get(a, 4)?.try_into().ok()?;
    }
    // Distortions aren't drawn.
    let _ = next(count(13, 2), 20);
    let _ = next(count(15, 3), 4);
    let mut stages: Vec<[u8; 12]> = next(count(18, 5), 16)
        .map(|a| b.get(a, 12)?.try_into().ok())
        .collect::<Option<_>>()?;
    if stages.is_empty() {
        stages = Paint::standard(!maps.is_empty());
    }
    let mut alpha_test = [0x77, 0, 0];
    for a in next(count(23, 1), 4) {
        // Two tests, how they go together, and what they compare with.
        alpha_test = [b.u8(a)?, b.u8(a + 2)?, b.u8(a + 3)?];
        alpha_test[0] |= (b.u8(a + 1)? & 1) << 7;
    }
    let mut blend = [1, 4, 5];
    for a in next(count(24, 1), 4) {
        blend = b.get(a, 3)?.try_into().ok()?;
    }
    Some(Paint {
        name: field(b.get(at, 20)?),
        maps,
        srts,
        coords,
        from,
        color,
        swap,
        stages,
        alpha_test,
        blend,
        registers,
        constants: colors(b, at + 0x2c)?,
    })
}

fn movement(d: &[u8], s: &Layout) -> Option<Movement> {
    let b = sections(d, b"RLAN")?
        .into_iter()
        .find(|(k, _)| *k == b"pai1")?
        .1;
    let mut names = Vec::new();
    for i in 0..usize::from(b.u16(12)?) {
        names.push(b.text(20 + b.u32(20 + i * 4)? as usize)?);
    }
    let mut m = Movement {
        frames: f32::from(b.u16(8)?),
        tracks: Vec::new(),
    };
    let list = b.u32(16)? as usize;
    for i in 0..usize::from(b.u16(14)?) {
        let a = b.u32(list + i * 4)? as usize;
        let name = field(b.get(a, 20)?);
        let of = if b.u8(a + 21)? == 0 {
            s.panes.iter().position(|p| p.name == name)
        } else {
            s.materials.iter().position(|m| m.name == name)
        };
        // For something that isn't there.
        let Some(of) = of else { continue };
        for g in 0..usize::from(b.u8(a + 20)?) {
            let g = a + b.u32(a + 24 + g * 4)? as usize;
            let kind = b.get(g, 4)?;
            for e in 0..usize::from(b.u8(g + 4)?) {
                let e = g + b.u32(g + 8 + e * 4)? as usize;
                if let Some(t) = track(b, e, kind, of, &names, &s.textures) {
                    m.tracks.push(t);
                }
            }
        }
    }
    (m.frames >= 1.0).then_some(m)
}

fn track(
    b: Big,
    e: usize,
    kind: &[u8],
    of: usize,
    names: &[String],
    textures: &[Texture],
) -> Option<Track> {
    let (which, target) = (usize::from(b.u8(e)?), usize::from(b.u8(e + 1)?));
    let (what, index) = match kind {
        b"RLPA" if target < 10 => (What::Place, target),
        b"RLVI" => (What::Visible, 0),
        b"RLVC" if target < 17 => (What::Colors, target),
        b"RLMC" if target < 32 => (What::Paint, target),
        b"RLTS" if target < 5 => (What::Slide, which * 5 + target),
        b"RLTP" => (What::Swap, which),
        _ => return None,
    };
    let keys = e + b.u32(e + 8)? as usize;
    let steps = b.u8(e + 2)? == 1;
    // Colours count to 255.
    let scale = match what {
        What::Colors | What::Paint => 1.0 / 255.0,
        _ => 1.0,
    };
    let keys = (0..usize::from(b.u16(e + 4)?))
        .map(|i| {
            if !steps {
                let [t, v, k] = b.floats(keys + i * 12)?;
                return Some([t, v * scale, k * scale, k * scale]);
            }
            let [t] = b.floats(keys + i * 8)?;
            let v = b.u16(keys + i * 8 + 4)?;
            let v = if what == What::Swap {
                let name = names.get(usize::from(v))?;
                textures
                    .iter()
                    .position(|t| t.name.eq_ignore_ascii_case(name))? as f32
            } else {
                f32::from(v)
            };
            Some([t, v * scale, 0.0, 0.0])
        })
        .collect::<Option<Vec<_>>>()?;
    let ordered = keys.is_sorted_by(|a, b| a[0] <= b[0]);
    (!keys.is_empty() && ordered).then_some(Track {
        of,
        what,
        index,
        curve: Curve {
            kind: if steps { 0 } else { 2 },
            keys,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(magic: &[u8], body: &[u8]) -> Vec<u8> {
        let mut d = magic.to_vec();
        d.extend((body.len() as u32 + 8).to_be_bytes());
        d.extend(body);
        d
    }

    fn whole(magic: &[u8], sections: &[Vec<u8>]) -> Vec<u8> {
        let mut d = magic.to_vec();
        d.resize(12, 0);
        d.extend([0, 16, 0, sections.len() as u8]);
        d.extend(sections.concat());
        d
    }

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut names, mut list, mut data) = (vec![0u8], Vec::<u32>::new(), Vec::<u8>::new());
        let n = files.len() + 1;
        let names_len: usize = 1 + files.iter().map(|f| f.0.len() + 1).sum::<usize>();
        let start = 0x20 + n * 12 + names_len;
        list.extend([0x0100_0000, 0, n as u32]);
        for (name, d) in files {
            list.extend([
                names.len() as u32,
                (start + data.len()) as u32,
                d.len() as u32,
            ]);
            names.extend(name.bytes());
            names.push(0);
            data.extend(*d);
        }
        let mut out = U8_MAGIC.to_vec();
        out.extend(0x20u32.to_be_bytes());
        out.resize(0x20, 0);
        out.extend(list.iter().flat_map(|w| w.to_be_bytes()));
        out.extend(names);
        out.extend(data);
        out
    }

    fn channel() -> Vec<u8> {
        let floats = |f: &[f32]| f.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>();
        let size = [&[0; 4][..], &floats(&[608.0, 456.0])].concat();
        let pane = |name: &str, more: &[u8]| {
            let mut d = vec![3, 4, 255, 0];
            d.extend(name.bytes());
            d.resize(28, 0);
            d.extend(floats(&[1.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 9.0, 9.0]));
            d.extend(more);
            d
        };
        // One material without a picture.
        let mut material = vec![0, 1, 0, 0, 0, 0, 0, 16];
        material.extend(b"red");
        material.resize(8 + 0x40, 0);
        let mut corners = vec![255; 16];
        corners.extend([0; 4]);
        let layout = whole(
            b"RLYT",
            &[
                section(b"lyt1", &size),
                section(b"mat1", &material),
                section(b"pan1", &pane("Root", &[])),
                section(b"pas1", &[]),
                section(b"pic1", &pane("P", &corners)),
                section(b"pae1", &[]),
            ],
        );
        // P moves right in 60 frames.
        let mut m = vec![0, 60, 1, 0, 0, 0, 0, 1, 0, 0, 0, 20, 0, 0, 0, 24];
        m.extend(b"P");
        m.resize(16 + 20, 0);
        m.extend([1, 0, 0, 0, 0, 0, 0, 28]);
        m.extend(b"RLPA");
        m.extend([1, 0, 0, 0, 0, 0, 0, 12, 0, 0, 2, 0, 0, 2, 0, 0, 0, 0, 0, 12]);
        m.extend(floats(&[0.0, 1.0, 0.0, 60.0, 5.0, 0.0]));
        let run = whole(b"RLAN", &[section(b"pai1", &m)]);
        archive(&[("banner.brlyt", &layout), ("banner_Loop.brlan", &run)])
    }

    #[test]
    fn reads_a_channel() {
        let l = layout(&channel()).unwrap();
        // Without what the buttons cover.
        assert_eq!(l.size, [608.0, 342.0]);
        assert_eq!(l.panes[0].place[1], 2.0 - 57.0);
        assert_eq!(l.panes[1].parent, Some(0));
        assert_eq!(l.panes[1].picture.as_ref().unwrap().colors, [1.0; 16]);
        assert_eq!(l.materials[0].stages.len(), 1);
        assert!(l.start.is_none());
        let run = l.run.unwrap();
        assert_eq!((run.frames, run.tracks.len()), (60.0, 1));
        let t = &run.tracks[0];
        assert_eq!((t.of, t.what, t.index), (1, What::Place, 0));
        assert_eq!(t.curve.keys[1], [60.0, 5.0, 0.0, 0.0]);
    }

    #[test]
    fn opens_the_parts() {
        let sound = [b"IMD5".as_slice(), &[0; 28], b"BNS "].concat();
        let d = archive(&[("banner.bin", b"x"), ("sound.bin", &sound)]);
        let d = [vec![0; 0x600], d].concat();
        assert_eq!(open(&d).unwrap(), (b"x".to_vec(), b"BNS ".to_vec()));
        assert!(open(&[0; 0x700]).is_none());
        assert!(open(b"").is_none());
    }
}
