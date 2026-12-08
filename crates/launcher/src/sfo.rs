//! PSF files (`param.sfo`): the metadata of PS3 discs and PS Vita apps.

/// A PlayStation title ID: four capital letters and five digits (`PCSE00082` on the
/// Vita, `BLUS30443` on the PS3).
pub fn valid_title_id(id: &str) -> bool {
    id.len() == 9
        && id[..4].bytes().all(|b| b.is_ascii_uppercase())
        && id[4..].bytes().all(|b| b.is_ascii_digit())
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// A text value from a PSF (`param.sfo`) file: header `\0PSF`, version, key table
/// offset, data table offset, entry count; then 16-byte entries (key offset u16, format
/// u16, length u32, max length u32, data offset u32).
pub fn string(b: &[u8], key: &str) -> Option<String> {
    if b.get(..4)? != b"\0PSF" {
        return None;
    }
    let keys = u32_at(b, 8)?;
    let data = u32_at(b, 12)?;
    let count = u32_at(b, 16)?;
    (0..count.min(1024)).find_map(|i| {
        let e = 20 + i * 16;
        let k = keys.checked_add(u16_at(b, e)?)?;
        let name = b.get(k..)?.split(|&c| c == 0).next()?;
        if name != key.as_bytes() {
            return None;
        }
        // UTF-8 text (0x0204) or UTF-8 without terminator (0x0004); not integers.
        if !matches!(u16_at(b, e + 2)?, 0x0204 | 0x0004) {
            return None;
        }
        let len = u32_at(b, e + 4)?;
        let at = data.checked_add(u32_at(b, e + 12)?)?;
        let v = b.get(at..at.checked_add(len)?)?;
        let v = v.split(|&c| c == 0).next()?;
        Some(String::from_utf8_lossy(v).trim().to_string())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A param.sfo with the given text entries.
    pub fn build(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        let mut table = Vec::new();
        for (k, v) in entries {
            let len = v.len() as u32 + 1;
            table.extend((keys.len() as u16).to_le_bytes());
            table.extend(0x0204u16.to_le_bytes());
            table.extend(len.to_le_bytes());
            table.extend(len.to_le_bytes());
            table.extend((data.len() as u32).to_le_bytes());
            keys.extend(k.as_bytes());
            keys.push(0);
            data.extend(v.as_bytes());
            data.push(0);
        }
        while keys.len() % 4 != 0 {
            keys.push(0);
        }
        let key_start = 20 + table.len() as u32;
        let data_start = key_start + keys.len() as u32;
        let mut out = b"\0PSF".to_vec();
        out.extend(0x0101u32.to_le_bytes());
        out.extend(key_start.to_le_bytes());
        out.extend(data_start.to_le_bytes());
        out.extend((entries.len() as u32).to_le_bytes());
        out.extend(table);
        out.extend(keys);
        out.extend(data);
        out
    }

    #[test]
    fn reads_text_from_param_sfo() {
        let b = build(&[
            ("CATEGORY", "gd"),
            ("CONTENT_ID", "UP9000-PCSE00082_00-0000000000000000"),
            ("TITLE", "Example"),
            ("TITLE_ID", "PCSE00082"),
        ]);
        assert_eq!(string(&b, "TITLE_ID").as_deref(), Some("PCSE00082"));
        assert_eq!(string(&b, "TITLE").as_deref(), Some("Example"));
        assert_eq!(string(&b, "VERSION"), None);
        assert_eq!(string(b"junk", "TITLE_ID"), None);
        // Truncated files never panic.
        for n in 0..b.len() {
            let _ = string(&b[..n], "TITLE_ID");
        }
    }

    #[test]
    fn checks_title_ids() {
        assert!(valid_title_id("PCSE00082"));
        assert!(valid_title_id("BLUS30443"));
        assert!(!valid_title_id("BLUS-30443"));
        assert!(!valid_title_id("blus30443"));
        assert!(!valid_title_id("../../x"));
        assert!(!valid_title_id("ÄBCD12345"));
    }
}
