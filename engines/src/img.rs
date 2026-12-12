//! Image helpers FFmpeg doesn't cover: SVG rasterization, EXIF carry-over and DPI.

use std::path::Path;

pub fn svg_to_png(src: &Path, dst: &Path, width: u32) -> Result<(), String> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(src).map_err(|e| e.to_string())?;
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_data(&data, &opt).map_err(|e| format!("This SVG couldn't be read: {e}"))?;
    let sz = tree.size();
    let w = if width > 0 { width as f32 } else { sz.width().max(1.0) };
    let k = w / sz.width().max(1.0);
    let (pw, ph) = ((sz.width() * k).ceil().max(1.0) as u32, (sz.height() * k).ceil().max(1.0) as u32);
    if pw as u64 * ph as u64 > 400_000_000 {
        return Err("That size is too large to rasterize.".into());
    }
    let mut pix = tiny_skia::Pixmap::new(pw, ph).ok_or("Couldn't allocate the image.")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pix.as_mut());
    pix.save_png(dst).map_err(|e| e.to_string())
}

fn jpeg_segments(b: &[u8]) -> Vec<(u8, usize, usize)> {
    // (marker, start, end) for segments before the scan.
    let mut v = vec![];
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return v;
    }
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            break;
        }
        let m = b[i + 1];
        if m == 0xDA || m == 0xD9 {
            break;
        }
        let len = ((b[i + 2] as usize) << 8) | b[i + 3] as usize;
        let end = i + 2 + len;
        if end > b.len() {
            break;
        }
        v.push((m, i, end));
        i = end;
    }
    v
}

/// Copy the EXIF block from a source JPEG into an output JPEG.
pub fn copy_exif(src: &Path, dst: &Path) -> Result<bool, String> {
    let s = std::fs::read(src).map_err(|e| e.to_string())?;
    let exif = jpeg_segments(&s).into_iter().find(|(m, a, _)| *m == 0xE1 && s.get(a + 4..a + 10) == Some(b"Exif\0\0"));
    let Some((_, a, e)) = exif else { return Ok(false) };
    let mut d = std::fs::read(dst).map_err(|e| e.to_string())?;
    let segs = jpeg_segments(&d);
    let at = segs.iter().find(|(m, _, _)| *m == 0xE0).map(|(_, _, end)| *end).unwrap_or(2);
    d.splice(at..at, s[a..e].iter().copied());
    std::fs::write(dst, d).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Remove EXIF, XMP, IPTC and comments from a JPEG, or text/EXIF chunks from a PNG, without re-encoding.
pub fn strip_meta(path: &Path) -> Result<bool, String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut out: Vec<u8>;
    if b.starts_with(&[0xFF, 0xD8]) {
        let segs = jpeg_segments(&b);
        let end = segs.last().map(|s| s.2).unwrap_or(2);
        out = b[..2].to_vec();
        for (m, a, e) in &segs {
            let drop = matches!(m, 0xE1 | 0xED | 0xFE) || (*m >= 0xE3 && *m <= 0xEF && *m != 0xEE);
            if !drop {
                out.extend_from_slice(&b[*a..*e]);
            }
        }
        out.extend_from_slice(&b[end..]);
    } else if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        out = b[..8].to_vec();
        let mut i = 8;
        while i + 12 <= b.len() {
            let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            let kind = &b[i + 4..i + 8];
            let end = (i + 12 + len).min(b.len());
            if !matches!(kind, b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"tIME") {
                out.extend_from_slice(&b[i..end]);
            }
            i = end;
        }
    } else {
        return Ok(false);
    }
    std::fs::write(path, out).map_err(|e| e.to_string())?;
    Ok(true)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Set DPI in a JPEG (JFIF density) or PNG (pHYs chunk).
pub fn set_dpi(path: &Path, dpi: u32) -> Result<(), String> {
    let mut b = std::fs::read(path).map_err(|e| e.to_string())?;
    if b.starts_with(&[0xFF, 0xD8]) {
        let segs = jpeg_segments(&b);
        if let Some((_, a, _)) = segs.iter().find(|(m, a, _)| *m == 0xE0 && b.get(a + 4..a + 9) == Some(b"JFIF\0")) {
            let o = a + 11;
            b[o] = 1;
            b[o + 1..o + 3].copy_from_slice(&(dpi as u16).to_be_bytes());
            b[o + 3..o + 5].copy_from_slice(&(dpi as u16).to_be_bytes());
        } else {
            let mut app0 = vec![0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 1];
            app0.extend((dpi as u16).to_be_bytes());
            app0.extend((dpi as u16).to_be_bytes());
            app0.extend([0, 0]);
            b.splice(2..2, app0);
        }
    } else if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        let ppm = (dpi as f64 / 0.0254).round() as u32;
        let mut chunk = b"pHYs".to_vec();
        chunk.extend(ppm.to_be_bytes());
        chunk.extend(ppm.to_be_bytes());
        chunk.push(1);
        let crc = crc32(&chunk);
        let mut full = 9u32.to_be_bytes().to_vec();
        full.extend(&chunk);
        full.extend(crc.to_be_bytes());
        // Remove an existing pHYs, then insert after IHDR (8 + 25 bytes).
        let mut i = 8;
        while i + 8 <= b.len() {
            let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            if &b[i + 4..i + 8] == b"pHYs" {
                b.drain(i..i + 12 + len);
                break;
            }
            if &b[i + 4..i + 8] == b"IDAT" {
                break;
            }
            i += 12 + len;
        }
        b.splice(33..33, full);
    } else {
        return Ok(());
    }
    std::fs::write(path, b).map_err(|e| e.to_string())
}

#[cfg(test)]
mod t {
    #[test]
    fn crc() {
        assert_eq!(super::crc32(b"IEND"), 0xAE42_6082);
    }
}
