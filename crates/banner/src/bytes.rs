//! Reads that can miss: little-endian for the 3DS, big-endian for the Wii and Wii U.

#[derive(Clone, Copy)]
pub struct Bytes<'a>(pub &'a [u8]);

impl<'a> Bytes<'a> {
    pub fn get(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(len)?)
    }

    pub fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    pub fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.get(at, 2)?.try_into().ok()?))
    }

    pub fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.get(at, 4)?.try_into().ok()?))
    }

    pub fn f32(&self, at: usize) -> Option<f32> {
        self.u32(at).map(f32::from_bits).filter(|v| v.is_finite())
    }

    pub fn floats<const N: usize>(&self, at: usize) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.f32(at + i * 4)?;
        }
        Some(out)
    }

    /// The place an offset counted from itself points to; None for "nothing".
    pub fn ptr(&self, at: usize) -> Option<usize> {
        let off = self.u32(at)? as i32;
        let to = usize::try_from(i64::try_from(at).ok()? + i64::from(off)).ok()?;
        (off != 0 && to < self.0.len()).then_some(to)
    }

    pub fn text(&self, at: usize) -> Option<String> {
        let rest = self.0.get(at..)?;
        let end = rest.iter().take(256).position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&rest[..end]).into_owned())
    }
}

#[derive(Clone, Copy)]
pub struct Big<'a>(pub &'a [u8]);

impl<'a> Big<'a> {
    pub fn get(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        self.0.get(at..at.checked_add(len)?)
    }

    pub fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    pub fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(self.get(at, 2)?.try_into().ok()?))
    }

    pub fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(self.get(at, 4)?.try_into().ok()?))
    }

    pub fn u64(&self, at: usize) -> Option<u64> {
        Some(u64::from_be_bytes(self.get(at, 8)?.try_into().ok()?))
    }

    pub fn floats<const N: usize>(&self, at: usize) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for (i, v) in out.iter_mut().enumerate() {
            *v = f32::from_bits(self.u32(at + i * 4)?);
            if !v.is_finite() {
                return None;
            }
        }
        Some(out)
    }

    pub fn text(&self, at: usize) -> Option<String> {
        Bytes(self.0).text(at)
    }
}

/// The text in a field of fixed size.
pub fn field(d: &[u8]) -> String {
    let end = d.iter().position(|b| *b == 0).unwrap_or(d.len());
    String::from_utf8_lossy(&d[..end]).into_owned()
}
