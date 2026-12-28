//! The Wii's pictures (TPL), to RGBA. Only the first of a file.

use crate::bytes::Big;

const MAX_SIDE: usize = 1024;

pub fn read(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let b = Big(d);
    if b.u32(0)? != 0x0020_af30 {
        return None;
    }
    let list = b.u32(8)? as usize;
    let image = b.u32(list)? as usize;
    let (h, w) = (usize::from(b.u16(image)?), usize::from(b.u16(image + 2)?));
    let (format, data) = (b.u32(image + 4)?, d.get(b.u32(image + 8)? as usize..)?);
    let palette = match b.u32(list + 4)? as usize {
        0 => Vec::new(),
        p => {
            let (n, format) = (b.u16(p)?, b.u32(p + 4)?);
            let at = b.u32(p + 8)? as usize;
            (0..usize::from(n))
                .map(|i| Some(color(b.u16(at + i * 2)?, format + 3)))
                .collect::<Option<_>>()?
        }
    };
    if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
        return None;
    }
    Some((w, h, pixels(data, w, h, format, &palette)?))
}

/// 3 a grey and its alpha, 4 without alpha, 5 with.
fn color(v: u16, format: u32) -> [u8; 4] {
    let five = |s: u16| ((v >> s & 31) << 3 | (v >> s & 31) >> 2) as u8;
    let four = |s: u16| (v >> s & 15) as u8 * 17;
    match format {
        3 => [v as u8, v as u8, v as u8, (v >> 8) as u8],
        4 => [
            five(11),
            ((v >> 5 & 63) << 2 | (v >> 5 & 63) >> 4) as u8,
            five(0),
            255,
        ],
        _ if v & 0x8000 != 0 => [five(10), five(5), five(0), 255],
        _ => [four(8), four(4), four(0), ((v >> 12 & 7) * 255 / 7) as u8],
    }
}

fn pixels(d: &[u8], w: usize, h: usize, format: u32, palette: &[[u8; 4]]) -> Option<Vec<u8>> {
    // Tiles of 32 bytes (64 for the last but one), in rows.
    let (tw, th) = match format {
        0 | 8 | 14 => (8, 8),
        1 | 2 | 9 => (8, 4),
        3..=6 | 10 => (4, 4),
        _ => return None,
    };
    let mut out = vec![0; w * h * 4];
    let mut tiles = d.chunks(if format == 6 { 64 } else { 32 });
    let b = |t: &[u8], i: usize| t.get(i).copied();
    let wide = |t: &[u8], i: usize| Some(u16::from_be_bytes([b(t, i * 2)?, b(t, i * 2 + 1)?]));
    for ty in (0..h).step_by(th) {
        for tx in (0..w).step_by(tw) {
            let t = tiles.next()?;
            for i in 0..tw * th {
                let (x, y) = (i % tw, i / tw);
                let half = || Some(b(t, i / 2)? >> (4 - i % 2 * 4) & 15);
                let grey = |v: u8, a: u8| [v, v, v, a];
                let c = match format {
                    0 => grey(half()? * 17, half()? * 17),
                    1 => grey(b(t, i)?, b(t, i)?),
                    2 => grey((b(t, i)? & 15) * 17, (b(t, i)? >> 4) * 17),
                    3..=5 => color(wide(t, i)?, format),
                    6 => {
                        let ([a, r], [g, bl]) =
                            (wide(t, i)?.to_be_bytes(), wide(t, i + 16)?.to_be_bytes());
                        [r, g, bl, a]
                    }
                    8 => *palette.get(usize::from(half()?))?,
                    9 => *palette.get(usize::from(b(t, i)?))?,
                    10 => *palette.get(usize::from(wide(t, i)? & 0x3fff))?,
                    // Four small blocks of 4 by 4, with two colours and mixes of them.
                    _ => {
                        let s = (y / 4 * 2 + x / 4) * 8;
                        let two = [wide(t, s / 2)?, wide(t, s / 2 + 1)?];
                        let [p, q] = two.map(|v| color(v, 4));
                        let mix = |a: u16, b: u16, of: u16| {
                            let mut c = [255; 4];
                            for k in 0..3 {
                                c[k] = ((u16::from(p[k]) * a + u16::from(q[k]) * b) / of) as u8;
                            }
                            c
                        };
                        match (b(t, s + 4 + y % 4)? >> (6 - x % 4 * 2) & 3, two[0] > two[1]) {
                            (0, _) => p,
                            (1, _) => q,
                            (2, true) => mix(5, 3, 8),
                            (3, true) => mix(3, 5, 8),
                            (2, false) => mix(1, 1, 2),
                            _ => {
                                let mut c = mix(1, 1, 2);
                                c[3] = 0;
                                c
                            }
                        }
                    }
                };
                if tx + x < w && ty + y < h {
                    let at = ((ty + y) * w + tx + x) * 4;
                    out[at..at + 4].copy_from_slice(&c);
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_and_cut_edges() {
        // 9 by 1 grey: two tiles of 8 by 4.
        let mut d = vec![0u8; 64];
        d[0] = 10;
        d[7] = 17;
        d[32] = 99;
        let p = pixels(&d, 9, 1, 1, &[]).unwrap();
        assert_eq!([p[0], p[7 * 4], p[8 * 4]], [10, 17, 99]);
        assert!(pixels(&d[..32], 9, 1, 1, &[]).is_none());
        assert!(pixels(&d, 9, 1, 7, &[]).is_none());
    }

    #[test]
    fn colours() {
        assert_eq!(color(0xffff, 5), [255; 4]);
        assert_eq!(color(0x7f00, 5), [255, 0, 0, 255]);
        assert_eq!(color(0x0f00, 5), [255, 0, 0, 0]);
        assert_eq!(color(0xf800, 4), [255, 0, 0, 255]);
        assert_eq!(color(0x80ff, 3), [255, 255, 255, 128]);
    }
}
