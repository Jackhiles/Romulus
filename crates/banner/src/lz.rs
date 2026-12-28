//! Nintendo's LZ77 variants 0x10 and 0x11.

/// Banners unpack to well under this.
const MAX: usize = 16 << 20;

pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    let long = match d.first()? {
        0x10 => false,
        0x11 => true,
        _ => return None,
    };
    let size =
        usize::from(*d.get(1)?) | usize::from(*d.get(2)?) << 8 | usize::from(*d.get(3)?) << 16;
    if size == 0 || size > MAX {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let mut p = 4;
    while out.len() < size {
        let flags = *d.get(p)?;
        p += 1;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags >> bit & 1 == 0 {
                out.push(*d.get(p)?);
                p += 1;
                continue;
            }
            let b = |i: usize| d.get(p + i).map(|b| usize::from(*b));
            let (len, back, used) = match b(0)? >> 4 {
                n if !long => (n + 3, (b(0)? & 15) << 8 | b(1)?, 2),
                0 => (
                    ((b(0)? & 15) << 4 | b(1)? >> 4) + 0x11,
                    (b(1)? & 15) << 8 | b(2)?,
                    3,
                ),
                1 => (
                    ((b(0)? & 15) << 12 | b(1)? << 4 | b(2)? >> 4) + 0x111,
                    (b(2)? & 15) << 8 | b(3)?,
                    4,
                ),
                n => (n + 1, (b(0)? & 15) << 8 | b(1)?, 2),
            };
            p += used;
            let from = out.len().checked_sub(back + 1)?;
            for i in 0..len {
                out.push(out[from + i]);
            }
        }
    }
    out.truncate(size);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_copies() {
        // "ab", then 6 bytes from 2 back.
        let d = [0x11, 8, 0, 0, 0b0010_0000, b'a', b'b', 0x50, 0x01];
        assert_eq!(unpack(&d).unwrap(), b"abababab");
        let d = [0x10, 8, 0, 0, 0b0010_0000, b'a', b'b', 0x30, 0x01];
        assert_eq!(unpack(&d).unwrap(), b"abababab");
    }

    #[test]
    fn refuses_nonsense() {
        assert!(unpack(&[]).is_none());
        assert!(unpack(&[0x12, 8, 0, 0]).is_none());
        // Cut short, and a copy from before the start.
        assert!(unpack(&[0x11, 8, 0, 0, 0, b'a']).is_none());
        assert!(unpack(&[0x11, 8, 0, 0, 0x80, 0x50, 0x01]).is_none());
    }
}
