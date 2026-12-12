//! Output estimates. Values are approximate unless the bitrate is fixed.

use crate::plan::Plan;
use crate::probe::Probe;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Est {
    pub bytes: u64,
    /// True when the size comes from a fixed bitrate or a copy.
    pub firm: bool,
    pub secs: f64,
    pub ratio: f64,
    pub dims: String,
    pub audio: String,
    pub speed: f64,
}

/// Bits per pixel an H.264 CRF encode tends to land on, halving every 6 CRF steps.
fn crf_bpp(q: f64) -> f64 {
    0.11 * 2f64.powf((23.0 - q) / 6.0)
}

/// `speed` is a realtime multiple from history (0 when unknown).
pub fn estimate(pl: &Plan, p: &Probe, speed_hist: f64) -> Est {
    let mut e = Est::default();
    let dur = pl.dur;
    let src_size = p.size() as f64;
    let src_dur = p.dur().max(0.001);
    let v = p.video();
    let (w, h) = pl.dims.unwrap_or((v.and_then(|v| v.width).unwrap_or(0), v.and_then(|v| v.height).unwrap_or(0)));
    let fps = v.and_then(|v| v.fps()).unwrap_or(30.0);
    let args = pl.steps.last().cloned().unwrap_or_default();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let vk = if pl.venc.is_empty() {
        0.0
    } else if pl.vcopy {
        v.and_then(|v| v.kbps()).unwrap_or_else(|| (src_size * 8.0 / src_dur / 1000.0 - pl.akbps).max(0.0))
    } else if pl.vkbps > 0.0 {
        e.firm = true;
        pl.vkbps
    } else if pl.venc == "gif" {
        (w as f64 * h as f64 * 15.0 * 0.9 / 1000.0).max(50.0)
    } else {
        let q = get("-crf").or_else(|| get("-cq")).or_else(|| get("-global_quality")).or_else(|| get("-qp_i")).and_then(|s| s.parse::<f64>().ok());
        let eff = crate::size::eff(&pl.venc);
        let bpp = match (pl.venc.as_str(), q) {
            ("prores_ks", _) => 1.9,
            ("dnxhd", _) => 1.6,
            ("ffv1", _) => 3.5,
            (enc, Some(q)) if enc.contains("av1") => crf_bpp(q * 0.62),
            (enc, Some(q)) if enc.contains("vp9") || enc.contains("vpx") => crf_bpp(q * 0.72),
            (_, Some(q)) if q < 32.0 && get("-q:v").is_none() => crf_bpp(q) / eff,
            _ => match get("-q:v").and_then(|s| s.parse::<f64>().ok()) {
                Some(qs) => 0.45 / qs.max(1.0),
                None => 0.1,
            },
        };
        bpp * w as f64 * h as f64 * fps / 1000.0
    };
    let ak = if pl.acopy { p.audio().and_then(|a| a.kbps()).unwrap_or(pl.akbps) } else { pl.akbps };
    let total = (vk + ak) * dur * 1000.0 / 8.0 * 1.02;
    e.bytes = if pl.remux && (dur - src_dur).abs() < 0.5 { src_size as u64 } else { total as u64 };
    if pl.remux {
        e.firm = true;
    }
    e.ratio = if src_size > 0.0 { e.bytes as f64 / src_size } else { 0.0 };
    e.dims = if w > 0 { format!("{w}×{h}") } else { String::new() };
    e.audio = if pl.aenc.is_empty() { String::new() } else if pl.acopy { "Original".into() } else { format!("{:.0} kbps {}", ak, pl.aenc) };
    let px = (w.max(1) as f64 * h.max(1) as f64) / (1920.0 * 1080.0);
    let guess = if pl.remux {
        60.0
    } else if pl.hw_used {
        6.0 / px.max(0.25)
    } else {
        match pl.venc.as_str() {
            "libx264" => 2.0 / px.max(0.25),
            "libx265" => 0.6 / px.max(0.25),
            "libsvtav1" => 0.8 / px.max(0.25),
            "libvpx-vp9" => 0.35 / px.max(0.25),
            "" => 40.0,
            _ => 3.0 / px.max(0.25),
        }
    };
    e.speed = if speed_hist > 0.0 { speed_hist } else { guess };
    e.secs = dur / e.speed.max(0.01) * pl.steps.len() as f64;
    e
}
