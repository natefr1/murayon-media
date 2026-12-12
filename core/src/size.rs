//! Target-size bitrate math and quality warnings.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub total_kbps: f64,
    pub vkbps: u32,
    pub akbps: f64,
}

/// Container overhead as a share of the file (MP4/MKV indexes, headers).
pub const OVERHEAD: f64 = 0.03;

/// Video bitrate that fits `mb` MiB for a clip of `dur` seconds with `akbps` audio.
pub fn target(mb: f64, dur: f64, akbps: f64) -> Result<Target, String> {
    if mb <= 0.0 {
        return Err("Enter a target size above 0 MB.".into());
    }
    if dur <= 0.0 {
        return Err("The source length is unknown, so a target size can't be calculated.".into());
    }
    let bits = mb * 1024.0 * 1024.0 * 8.0 * (1.0 - OVERHEAD);
    let total = bits / dur / 1000.0;
    let v = total - akbps;
    if v < 50.0 {
        return Err(format!(
            "{mb:.1} MB is too small for {}: it leaves {:.0} kbps for video. Try a larger target, lower audio quality or a shorter clip.",
            hms(dur),
            v.max(0.0)
        ));
    }
    Ok(Target { total_kbps: total, vkbps: v.floor() as u32, akbps })
}

/// Bits per pixel per frame, a rough indicator of perceived quality for H.264-class codecs.
pub fn bpp(vkbps: f64, w: u32, h: u32, fps: f64) -> f64 {
    if w == 0 || h == 0 || fps <= 0.0 {
        return 0.0;
    }
    vkbps * 1000.0 / (w as f64 * h as f64 * fps)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Poor,
    Low,
    Fair,
    Good,
    High,
}

impl Grade {
    pub fn label(self) -> &'static str {
        match self {
            Grade::Poor => "Very low quality: visible blocking likely",
            Grade::Low => "Low quality: softness in motion",
            Grade::Fair => "Fair quality",
            Grade::Good => "Good quality",
            Grade::High => "Near source quality",
        }
    }
}

/// Codec efficiency relative to H.264.
pub fn eff(enc: &str) -> f64 {
    if enc.contains("265") || enc.contains("hevc") || enc.contains("vp9") {
        1.4
    } else if enc.contains("av1") {
        1.7
    } else if enc.contains("mpeg2") || enc.contains("mpeg4") || enc.contains("wmv") {
        0.6
    } else {
        1.0
    }
}

pub fn grade(bpp: f64, enc: &str) -> Grade {
    let b = bpp * eff(enc);
    if b < 0.02 {
        Grade::Poor
    } else if b < 0.045 {
        Grade::Low
    } else if b < 0.08 {
        Grade::Fair
    } else if b < 0.15 {
        Grade::Good
    } else {
        Grade::High
    }
}

/// Pick a smaller height when the bitrate is too thin for the source resolution.
pub fn auto_height(vkbps: f64, w: u32, h: u32, fps: f64, enc: &str) -> Option<u32> {
    for cand in [h, 1080, 720, 540, 480, 360, 240] {
        if cand > h {
            continue;
        }
        let cw = (w as f64 * cand as f64 / h as f64).round() as u32;
        if grade(bpp(vkbps, cw, cand, fps), enc) as u8 >= Grade::Fair as u8 || cand == 240 {
            return if cand == h { None } else { Some(cand) };
        }
    }
    None
}

pub fn hms(sec: f64) -> String {
    let s = sec.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", n / 1024.0 / 1024.0 / 1024.0)
    } else if n >= 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    } else if n >= 1024.0 {
        format!("{:.0} KB", n / 1024.0)
    } else {
        format!("{n:.0} B")
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn fits() {
        let t = target(10.0, 60.0, 128.0).unwrap();
        let out_mb = (t.vkbps as f64 + 128.0) * 60.0 * 1000.0 / 8.0 / 1024.0 / 1024.0;
        assert!(out_mb < 10.0 && out_mb > 9.5, "{out_mb}");
        assert!(target(1.0, 3600.0, 128.0).is_err());
    }
    #[test]
    fn grades() {
        assert_eq!(grade(bpp(8000.0, 1920, 1080, 30.0), "libx264"), Grade::Good);
        assert_eq!(auto_height(800.0, 1920, 1080, 30.0, "libx264"), Some(540));
    }
}
