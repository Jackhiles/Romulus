//! The 3DS graphics chip's texture formats, to RGBA.

/// Larger than the chip can do.
const MAX_SIDE: usize = 1024;

/// How the two bits of a pixel change its ETC1 block's colour.
const MODIFIER: [[i32; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

pub fn to_rgba(d: &[u8], width: usize, height: usize, format: u32) -> Option<Vec<u8>> {
    let ok = |n: usize| (8..=MAX_SIDE).contains(&n) && n.is_multiple_of(8);
    if !ok(width) || !ok(height) {
        return None;
    }
    let mut out = vec![0u8; width * height * 4];
    let mut put = |x: usize, y: usize, c: [u8; 4]| {
        let at = (y * width + x) * 4;
        out[at..at + 4].copy_from_slice(&c);
    };
    let tiles = (0..height)
        .step_by(8)
        .flat_map(|y| (0..width).step_by(8).map(move |x| (x, y)));
    if format == 12 || format == 13 {
        let mut blocks = d.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c));
        for (tx, ty) in tiles {
            for q in 0..4 {
                let alpha = if format == 13 {
                    blocks.next()?
                } else {
                    u64::MAX
                };
                let colors = etc1(blocks.next()?);
                for x in 0..4 {
                    for y in 0..4 {
                        let [r, g, b] = colors[y * 4 + x];
                        let a = (alpha >> ((x * 4 + y) * 4) & 15) as u8 * 17;
                        put(tx + (q & 1) * 4 + x, ty + (q >> 1) * 4 + y, [r, g, b, a]);
                    }
                }
            }
        }
        return Some(out);
    }
    let bits = match format {
        0 => 32,
        1 => 24,
        2..=6 => 16,
        7..=9 => 8,
        10 | 11 => 4,
        _ => return None,
    };
    for (n, (tx, ty)) in tiles.enumerate() {
        for m in 0..64 {
            // Pixels of a tile are in Z-order.
            let x = m & 1 | m >> 1 & 2 | m >> 2 & 4;
            let y = m >> 1 & 1 | m >> 2 & 2 | m >> 3 & 4;
            let i = n * 64 + m;
            let v = if bits == 4 {
                u32::from(*d.get(i / 2)? >> (i % 2 * 4) & 15)
            } else {
                let size = bits / 8;
                d.get(i * size..(i + 1) * size)?
                    .iter()
                    .rev()
                    .fold(0, |v, b| v << 8 | u32::from(*b))
            };
            put(tx + x, ty + y, pixel(v, format));
        }
    }
    Some(out)
}

fn pixel(v: u32, format: u32) -> [u8; 4] {
    let byte = |s: u32| (v >> s & 255) as u8;
    let four = |s: u32| (v >> s & 15) as u8 * 17;
    let five = |s: u32| (((v >> s & 31) << 3) | ((v >> s & 31) >> 2)) as u8;
    match format {
        0 => [byte(24), byte(16), byte(8), byte(0)],
        1 => [byte(16), byte(8), byte(0), 255],
        2 => [five(11), five(6), five(1), (v & 1) as u8 * 255],
        3 => [five(11), ((v >> 5 & 63) * 255 / 63) as u8, five(0), 255],
        4 => [four(12), four(8), four(4), four(0)],
        5 => [byte(8), byte(8), byte(8), byte(0)],
        6 => [byte(8), byte(0), 255, 255],
        7 => [byte(0), byte(0), byte(0), 255],
        8 => [0, 0, 0, byte(0)],
        9 => [four(4), four(4), four(4), four(0)],
        10 => [four(0), four(0), four(0), 255],
        _ => [0, 0, 0, four(0)],
    }
}

/// The 16 colours of a block, row by row.
fn etc1(v: u64) -> [[u8; 3]; 16] {
    let bits = |s: u32, n: u32| (v >> s) as i32 & ((1 << n) - 1);
    let (differential, flip) = (bits(33, 1) == 1, bits(32, 1) == 1);
    let base: [[i32; 3]; 2] = if differential {
        let one = [59, 51, 43].map(|s| bits(s, 5));
        let step = [56, 48, 40].map(|s| {
            if bits(s, 3) > 3 {
                bits(s, 3) - 8
            } else {
                bits(s, 3)
            }
        });
        let two = [0, 1, 2].map(|i| (one[i] + step[i]) & 31);
        [one, two].map(|c| c.map(|x| x << 3 | x >> 2))
    } else {
        [[60, 52, 44], [56, 48, 40]].map(|c| c.map(|s| bits(s, 4) * 17))
    };
    let table = [bits(37, 3) as usize, bits(34, 3) as usize];
    let mut out = [[0; 3]; 16];
    for x in 0..4 {
        for y in 0..4 {
            let i = (x * 4 + y) as u32;
            let half = if flip { y / 2 } else { x / 2 };
            let m = MODIFIER[table[half]][bits(i, 1) as usize];
            let m = if bits(16 + i, 1) == 1 { -m } else { m };
            out[y * 4 + x] = base[half].map(|c| (c + m).clamp(0, 255) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_are_in_z_order() {
        // L8, the value is the index.
        let d: Vec<u8> = (0..64).collect();
        let out = to_rgba(&d, 8, 8, 7).unwrap();
        let at = |x: usize, y: usize| out[(y * 8 + x) * 4];
        assert_eq!(
            [at(0, 0), at(1, 0), at(0, 1), at(1, 1), at(2, 0), at(7, 7)],
            [0, 1, 2, 3, 4, 63]
        );
    }

    #[test]
    fn colours() {
        assert_eq!(pixel(0x11223344, 0), [0x11, 0x22, 0x33, 0x44]);
        assert_eq!(pixel(0xf800, 3), [255, 0, 0, 255]);
        assert_eq!(pixel(0xf00f, 4), [255, 0, 0, 255]);
    }

    #[test]
    fn etc_block_of_one_colour() {
        // Both halves 0x888 (4 bits each), table 0, every pixel +2.
        let out = etc1(0x8888_8800_0000_0000);
        assert!(out.iter().all(|c| *c == [138; 3]), "{out:?}");
    }

    #[test]
    fn too_little_data() {
        assert!(to_rgba(&[0; 10], 8, 8, 0).is_none());
        assert!(to_rgba(&[0; 10], 8, 8, 12).is_none());
        assert!(to_rgba(&[0; 999], 9, 8, 7).is_none());
        assert!(to_rgba(&[0; 999], 8, 8, 99).is_none());
    }
}
