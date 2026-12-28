//! The consoles' menu sounds, to WAV: CWAV (3DS), BNS (Wii) and BTSND (Wii U).

use crate::bytes::{Big, Bytes};

/// The longest are some 10 seconds.
const MAX_SAMPLES: usize = 48_000 * 60;

pub fn cwav(d: &[u8]) -> Option<Vec<u8>> {
    if !d.starts_with(b"CWAV") {
        return None;
    }
    let b = Bytes(d);
    let info = b.u32(0x18)? as usize;
    let data = b.u32(0x24)? as usize;
    let codec = b.u8(info + 8)?;
    let rate = b.u32(info + 12)?;
    let len = b.u32(info + 20)? as usize;
    let list = info + 0x1c;
    let channels = b.u32(list)? as usize;
    if !(1..=2).contains(&channels)
        || len == 0
        || len > MAX_SAMPLES
        || !(4000..=96_000).contains(&rate)
    {
        return None;
    }
    let mut pcm = Vec::with_capacity(channels);
    for c in 0..channels {
        let about = list + b.u32(list + 8 + c * 8)? as usize;
        let from = data + 8 + b.u32(about + 4)? as usize;
        pcm.push(match codec {
            0 => b
                .get(from, len)?
                .iter()
                .map(|s| i16::from(*s as i8) << 8)
                .collect(),
            1 => (0..len)
                .map(|i| Some(b.u16(from + i * 2)? as i16))
                .collect::<Option<_>>()?,
            2 => {
                let table = about + b.u32(about + 12)? as usize;
                let mut coef = [0; 16];
                for (i, k) in coef.iter_mut().enumerate() {
                    *k = i32::from(b.u16(table + i * 2)? as i16);
                }
                dsp(d.get(from..)?, &coef, len)?
            }
            _ => return None,
        });
    }
    Some(wav(&pcm, rate))
}

/// A channel each, all as long.
fn wav(pcm: &[Vec<i16>], rate: u32) -> Vec<u8> {
    let channels = pcm.len();
    let len = pcm.first().map_or(0, Vec::len);
    let size = (len * channels * 2) as u32;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((channels as u16).to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * channels as u32 * 2).to_le_bytes());
    out.extend((channels as u16 * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for i in 0..len {
        for c in pcm {
            out.extend(c[i].to_le_bytes());
        }
    }
    out
}

/// The Wii's: `sound.bin` without its checksum.
pub fn bns(d: &[u8]) -> Option<Vec<u8>> {
    // Some are ordinary files, and need no help.
    if d.starts_with(b"RIFF") {
        return Some(d.to_vec());
    }
    if !d.starts_with(b"BNS ") {
        return None;
    }
    let b = Big(d);
    let (info, data) = (b.u32(16)? as usize + 8, b.u32(24)? as usize + 8);
    let (codec, channels) = (b.u8(info)?, usize::from(b.u8(info + 2)?));
    let rate = u32::from(b.u16(info + 4)?);
    let len = b.u32(info + 12)? as usize;
    if codec != 0 || !(1..=2).contains(&channels) || len == 0 || len > MAX_SAMPLES || rate < 4000 {
        return None;
    }
    let list = info + b.u32(info + 16)? as usize;
    let mut pcm = Vec::new();
    for c in 0..channels {
        let about = info + b.u32(list + c * 4)? as usize;
        let table = info + b.u32(about + 4)? as usize;
        let mut coef = [0; 16];
        for (i, k) in coef.iter_mut().enumerate() {
            *k = i32::from(b.u16(table + i * 2)? as i16);
        }
        pcm.push(dsp(d.get(data + b.u32(about)? as usize..)?, &coef, len)?);
    }
    Some(wav(&pcm, rate))
}

/// The Wii U's: 8 bytes, then plain samples for two channels.
pub fn btsnd(d: &[u8]) -> Option<Vec<u8>> {
    let frames = d.get(8..)?.as_chunks::<4>().0;
    if frames.is_empty() || frames.len() > MAX_SAMPLES {
        return None;
    }
    let side = |at: usize| {
        frames
            .iter()
            .map(|f| i16::from_be_bytes([f[at], f[at + 1]]))
            .collect()
    };
    Some(wav(&[side(0), side(2)], 48_000))
}

/// Nintendo's DSP-ADPCM: frames of 8 bytes for 14 samples.
fn dsp(d: &[u8], coef: &[i32; 16], len: usize) -> Option<Vec<i16>> {
    let mut out = Vec::with_capacity(len + 14);
    let (mut h1, mut h2) = (0i32, 0i32);
    for frame in 0.. {
        if out.len() >= len {
            break;
        }
        // The last one can be cut short.
        let f = d.get(frame * 8..)?;
        let head = *f.first()?;
        let (scale, k) = (1i64 << (head & 15), usize::from(head >> 4 & 7) * 2);
        for i in 0..14 {
            if out.len() >= len {
                break;
            }
            let byte = *f.get(1 + i / 2)?;
            let nibble = if i % 2 == 0 { byte >> 4 } else { byte & 15 };
            let signed = i64::from(((nibble << 4) as i8) >> 4);
            let v = (signed * scale * 2048
                + 1024
                + i64::from(coef[k]) * i64::from(h1)
                + i64::from(coef[k + 1]) * i64::from(h2))
                >> 11;
            let v = v.clamp(-32768, 32767) as i32;
            (h2, h1) = (h1, v);
            out.push(v as i16);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(codec: u8, samples: u32, body: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; 0x100];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0x18, 0x40); // info
        put(0x24, 0x100); // data
        put(0x4c, 32000);
        put(0x54, samples);
        put(0x5c, 1); // channels
        put(0x64, 0x10); // about it at 0x6c
        put(0x6c + 12, 0x14); // its table at 0x80
        d[..4].copy_from_slice(b"CWAV");
        d[0x48] = codec;
        d.extend([0; 8]);
        d.extend(body);
        d
    }

    #[test]
    fn plain_samples() {
        let w = cwav(&made(1, 2, &[1, 0, 0xff, 0xff])).unwrap();
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[44..], [1, 0, 0xff, 0xff]);
    }

    #[test]
    fn compressed_samples() {
        // Scale 2^4, no prediction: nibbles 1, -1, 7, 0.
        let w = cwav(&made(2, 4, &[0x04, 0x1f, 0x70, 0, 0, 0, 0, 0])).unwrap();
        let s: Vec<i16> = w[44..]
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(s, [16, -16, 112, 0]);
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(cwav(b"CWAV").is_none());
        assert!(cwav(&made(9, 2, &[0; 8])).is_none());
        assert!(cwav(&made(1, 400, &[0; 8])).is_none());
    }

    #[test]
    fn wii_u_samples() {
        let w = btsnd(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4]).unwrap();
        assert_eq!(&w[44..], [2, 1, 4, 3]);
        assert!(btsnd(&[0; 9]).is_none());
        assert!(bns(b"BNS ").is_none());
    }
}
