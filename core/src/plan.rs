//! Turns a `Conv` plus the probed source into FFmpeg argument arrays.
//! Arguments are always separate strings, never a shell line.

use crate::fmt::{self, Fmt, Kind};
use crate::probe::Probe;
use crate::size;
use crate::spec::*;

#[derive(Clone, Debug, Default)]
pub struct Ctx {
    /// Hardware encoders that passed a test encode, e.g. "h264_nvenc".
    pub hw: Vec<String>,
    /// Font file for text overlays.
    pub font: String,
    /// Unique two-pass log name (relative; FFmpeg runs inside the job's temp dir).
    pub log: String,
    /// Let FFmpeg pick a hardware decoder.
    pub hw_decode: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// One or two FFmpeg invocations (two for two-pass).
    pub steps: Vec<Vec<String>>,
    /// Every mapped stream is copied.
    pub remux: bool,
    pub vcopy: bool,
    pub acopy: bool,
    /// Output length in seconds, used for progress.
    pub dur: f64,
    /// Output picture size when known.
    pub dims: Option<(u32, u32)>,
    pub venc: String,
    pub aenc: String,
    /// Video and audio kbps when known (for estimates).
    pub vkbps: f64,
    pub akbps: f64,
    pub notes: Vec<String>,
    /// Encoder fell back from hardware: a CPU plan to retry with.
    pub hw_used: bool,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PlanErr {
    #[error("Unknown output format {0}")]
    Fmt(String),
    #[error("The source has no {0} stream")]
    Missing(&'static str),
    #[error("Can't copy without re-encoding: {0}")]
    NoCopy(String),
    #[error("{0} can't go into {1}")]
    Codec(String, String),
    #[error("Invalid advanced argument: {0}")]
    Arg(String),
    #[error("{0}")]
    Bad(String),
}

pub fn s<T: ToString>(v: T) -> String {
    v.to_string()
}

fn even(v: f64) -> u32 {
    let v = v.round().max(2.0) as u32;
    v - v % 2
}

/// Escape a path for use inside an FFmpeg filter argument.
pub fn fpath(p: &str) -> String {
    let p = p.replace('\\', "/");
    let p = p.replace(':', "\\:").replace('\'', "\\'").replace(',', "\\,").replace('[', "\\[").replace(']', "\\]");
    format!("'{p}'")
}

fn ftext(t: &str) -> String {
    t.replace('\\', "\\\\").replace(':', "\\:").replace('\'', "\u{2019}").replace('%', "\\%").replace(',', "\\,")
}

/// Final output size after crop, rotation and scaling.
pub fn out_dims(src: (u32, u32), v: &VOpts, crop: &Option<Crop>) -> (u32, u32) {
    let (mut w, mut h) = src;
    if let Some(c) = crop {
        if c.w > 0 && c.h > 0 {
            w = c.w.min(w);
            h = c.h.min(h);
        }
    }
    if v.rotate == 90 || v.rotate == 270 {
        std::mem::swap(&mut w, &mut h);
    }
    let (fw, fh) = (w as f64, h as f64);
    let (tw, th) = (v.w as f64, v.h as f64);
    let r = match (v.w > 0, v.h > 0) {
        (true, true) if v.fit => {
            let k = (tw / fw).min(th / fh).min(1.0);
            (fw * k, fh * k)
        }
        (true, true) => (tw, th),
        (true, false) => {
            let tw = if v.fit { tw.min(fw) } else { tw };
            (tw, fh * tw / fw)
        }
        (false, true) => {
            let th = if v.fit { th.min(fh) } else { th };
            (fw * th / fh, th)
        }
        _ => (fw, fh),
    };
    (even(r.0), even(r.1))
}

/// Map a 1-100 quality slider to a CRF/CQ value for an encoder.
pub fn q_to_crf(enc: &str, pct: u32) -> u32 {
    let p = pct.clamp(1, 100) as f64 / 100.0;
    let (best, worst) = match enc {
        "libsvtav1" | "av1_nvenc" | "av1_qsv" | "av1_amf" => (18.0, 55.0),
        "libvpx-vp9" | "libvpx" => (15.0, 50.0),
        "libx265" | "hevc_nvenc" | "hevc_qsv" | "hevc_amf" => (16.0, 36.0),
        "mpeg2video" | "mpeg4" | "wmv2" | "mjpeg" | "libtheora" => (2.0, 25.0),
        _ => (15.0, 35.0),
    };
    (worst - (worst - best) * p).round() as u32
}

fn default_crf(enc: &str) -> u32 {
    match enc {
        "libx264" => 21,
        "libx265" => 25,
        "libsvtav1" => 32,
        "libvpx-vp9" => 31,
        "libvpx" => 10,
        e if e.ends_with("_nvenc") || e.ends_with("_qsv") || e.ends_with("_amf") => {
            if e.starts_with("av1") { 30 } else if e.starts_with("hevc") { 26 } else { 23 }
        }
        _ => 4,
    }
}

/// Choose the actual video encoder, honoring the hardware preference.
fn pick_venc(cpu: &str, pref: HwPref, ctx: &Ctx, rate: &Rate, two_pass: bool) -> (String, bool) {
    let fam = match cpu {
        "libx264" => "h264",
        "libx265" => "hevc",
        "libsvtav1" => "av1",
        _ => return (cpu.into(), false),
    };
    let vendors: &[&str] = match pref {
        HwPref::Cpu | HwPref::Quality => return (cpu.into(), false),
        HwPref::Nvenc => &["nvenc"],
        HwPref::Qsv => &["qsv"],
        HwPref::Amf => &["amf"],
        HwPref::Auto | HwPref::Speed => &["nvenc", "qsv", "amf"],
    };
    // Exact target sizes rely on two-pass rate control, which hardware encoders don't share.
    if pref == HwPref::Auto && (matches!(rate, Rate::Size { .. }) || two_pass) {
        return (cpu.into(), false);
    }
    for v in vendors {
        let name = format!("{fam}_{v}");
        if ctx.hw.iter().any(|h| *h == name) {
            return (name, true);
        }
    }
    (cpu.into(), false)
}

pub fn check_extra(args: &[String]) -> Result<(), PlanErr> {
    const DENY: &[&str] = &["-i", "-y", "-n", "-f", "-filter_script", "-filter_complex_script", "-passlogfile", "-progress", "-dump_attachment", "-attach", "-report", "-vstats_file", "-sdp_file", "-init_hw_device", "-protocol_whitelist"];
    let mut want_val = false;
    for a in args {
        if a.contains('\n') || a.contains('\0') {
            return Err(PlanErr::Arg(a.clone()));
        }
        let opt = a.starts_with('-') && a.parse::<f64>().is_err();
        if opt {
            let base = a.split(':').next().unwrap_or(a);
            if DENY.contains(&base) {
                return Err(PlanErr::Arg(format!("{a} is not allowed here")));
            }
            want_val = true;
        } else if want_val {
            want_val = false;
        } else {
            return Err(PlanErr::Arg(format!("'{a}' has no option before it")));
        }
    }
    Ok(())
}

fn atempo(speed: f64) -> Vec<String> {
    let mut out = vec![];
    let mut r = speed;
    while r > 2.0 {
        out.push("atempo=2.0".into());
        r /= 2.0;
    }
    while r < 0.5 {
        out.push("atempo=0.5".into());
        r /= 0.5;
    }
    out.push(format!("atempo={r:.4}"));
    out
}

#[allow(non_snake_case)]
fn pos_xy(pos: &str, m: u32, w: &str, h: &str, W: &str, H: &str) -> (String, String) {
    let x = match pos {
        "tl" | "bl" => format!("{m}"),
        "tr" | "br" => format!("{W}-{w}-{m}"),
        _ => format!("({W}-{w})/2"),
    };
    let y = match pos {
        "tl" | "tr" | "top" => format!("{m}"),
        "bl" | "br" | "bottom" => format!("{H}-{h}-{m}"),
        _ => format!("({H}-{h})/2"),
    };
    (x, y)
}

fn opus_rate(r: u32) -> u32 {
    if [8000, 12000, 16000, 24000, 48000].contains(&r) { r } else { 48000 }
}

fn pcm_for(f: &Fmt, depth: u32, src_depth: Option<u32>) -> &'static str {
    let d = if depth > 0 { depth } else { src_depth.map(|d| if d > 16 { if d > 24 { 32 } else { 24 } } else { 16 }).unwrap_or(16) };
    let be = f.key == "aiff";
    match (d, be) {
        (24, false) => "pcm_s24le",
        (32, false) => "pcm_s32le",
        (24, true) => "pcm_s24be",
        (32, true) => "pcm_s32be",
        (_, true) => "pcm_s16be",
        _ => "pcm_s16le",
    }
}

/// Build the FFmpeg plan for converting `inp` to `out`.
pub fn plan(c: &Conv, p: &Probe, inp: &str, out: &str, ctx: &Ctx) -> Result<Plan, PlanErr> {
    let f = fmt::get(&c.fmt).ok_or_else(|| PlanErr::Fmt(c.fmt.clone()))?;
    check_extra(&c.extra)?;
    let e = &c.edit;
    let src_v = p.video();
    let src_a = p.audio();
    let is_gif = f.key == "gif";
    let want_v = f.kind != Kind::Audio && !c.no_video && src_v.is_some();
    let want_a = f.kind == Kind::Video && !is_gif && !c.no_audio && !e.mute && (src_a.is_some() || !e.audio_from.is_empty())
        || f.kind == Kind::Audio && !c.no_audio;
    if f.kind == Kind::Audio && src_a.is_none() && e.audio_from.is_empty() {
        return Err(PlanErr::Missing("audio"));
    }
    if f.kind == Kind::Video && src_v.is_none() && !want_a {
        return Err(PlanErr::Missing("video"));
    }
    let mut pl = Plan::default();

    // Timing.
    let full = p.dur();
    let start = e.start.max(0.0);
    let end = if e.end > start && (full <= 0.0 || e.end < full) { e.end } else { full };
    let seg = (end - start).max(0.0);
    let trimmed = start > 0.0 || (e.end > 0.0 && e.end < full);
    let speed = if e.speed > 0.0 && (e.speed - 1.0).abs() > 1e-6 { e.speed.clamp(0.25, 4.0) } else { 1.0 };
    let loops = e.loops.max(1);
    pl.dur = seg * loops as f64 / speed;

    // ---------- Inputs ----------
    let pre: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-loglevel".into(), "error".into(), "-progress".into(), "pipe:1".into(), "-nostats".into()];
    let mut inputs: Vec<String> = vec![];
    if ctx.hw_decode && want_v && c.hw != HwPref::Cpu {
        inputs.extend(["-hwaccel".into(), "auto".into()]);
    }
    if loops > 1 {
        inputs.extend(["-stream_loop".into(), s(loops - 1)]);
    }
    if start > 0.0 {
        inputs.extend(["-ss".into(), format!("{start:.3}")]);
    }
    inputs.extend(["-i".into(), inp.into()]);
    let mut n_in = 1u32;
    let audio_in = if !e.audio_from.is_empty() && want_a {
        inputs.extend(["-i".into(), e.audio_from.clone()]);
        n_in += 1;
        Some(n_in - 1)
    } else {
        None
    };
    let mark_in = match (&e.mark, want_v) {
        (Some(m), true) if !m.path.is_empty() => {
            inputs.extend(["-i".into(), m.path.clone()]);
            n_in += 1;
            Some(n_in - 1)
        }
        _ => None,
    };
    let sub_ins: Vec<u32> = if c.subs.drop || f.senc.is_empty() {
        vec![]
    } else {
        c.subs
            .add
            .iter()
            .map(|path| {
                inputs.extend(["-i".into(), path.clone()]);
                n_in += 1;
                n_in - 1
            })
            .collect()
    };
    let art_in = if !c.meta.art.is_empty() && matches!(f.key, "mp3" | "m4a" | "flac" | "alac") {
        inputs.extend(["-i".into(), c.meta.art.clone()]);
        n_in += 1;
        Some(n_in - 1)
    } else {
        None
    };

    // ---------- Video ----------
    let mut vargs: Vec<String> = vec![];
    let mut vmap: Vec<String> = vec![];
    let mut fc: Option<String> = None;
    if want_v {
        let sv = src_v.unwrap();
        let src_dims = (sv.width.unwrap_or(0), sv.height.unwrap_or(0));
        let v = &c.v;
        let dims = if src_dims.0 > 0 { Some(out_dims(src_dims, v, &e.crop)) } else { None };
        let mut vf: Vec<String> = vec![];
        if v.deint {
            vf.push("bwdif=mode=send_frame:parity=auto:deint=interlaced".into());
        }
        if let Some(cr) = &e.crop {
            if cr.w > 0 && cr.h > 0 {
                vf.push(format!("crop={}:{}:{}:{}", cr.w, cr.h, cr.x, cr.y));
            }
        }
        if speed != 1.0 {
            vf.push(format!("setpts=PTS/{speed:.4}"));
        }
        match v.rotate {
            90 => vf.push("transpose=1".into()),
            180 => vf.push("hflip,vflip".into()),
            270 => vf.push("transpose=2".into()),
            _ => {}
        }
        if v.hflip {
            vf.push("hflip".into());
        }
        if v.vflip {
            vf.push("vflip".into());
        }
        let hdr = sv.hdr().is_some();
        if v.tonemap && hdr {
            vf.push("zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p".into());
        }
        if let Some(d) = dims {
            let unscaled = out_dims(src_dims, &VOpts { rotate: v.rotate, ..Default::default() }, &e.crop);
            if d != unscaled {
                let algo = if v.scaler.is_empty() { "lanczos" } else { v.scaler.as_str() };
                vf.push(format!("scale={}:{}:flags={algo}", d.0, d.1));
            }
        }
        if v.fps > 0.0 && !is_gif {
            vf.push(format!("fps={}", v.fps));
        }
        if !c.subs.burn.is_empty() {
            if let Some(n) = c.subs.burn.strip_prefix('#') {
                vf.push(format!("subtitles={}:si={}", fpath(inp), n.parse::<u32>().unwrap_or(0)));
            } else {
                vf.push(format!("subtitles={}", fpath(&c.subs.burn)));
            }
        }
        if let Some(t) = &e.text {
            if !t.text.trim().is_empty() {
                let size = if t.size > 0 { t.size } else { (dims.map(|d| d.1).unwrap_or(720) / 18).max(14) };
                let (x, y) = pos_xy(if t.pos.is_empty() { "bottom" } else { &t.pos }, 32, "text_w", "text_h", "w", "h");
                let col = if t.color.is_empty() { "white".to_string() } else { t.color.replace('#', "0x") };
                let mut dt = format!("drawtext=text='{}':fontsize={size}:fontcolor={col}:x={x}:y={y}:box=1:boxcolor=black@0.35:boxborderw=12", ftext(&t.text));
                if !ctx.font.is_empty() {
                    dt.push_str(&format!(":fontfile={}", fpath(&ctx.font)));
                }
                if t.end > t.start {
                    dt.push_str(&format!(":enable='between(t,{:.3},{:.3})'", t.start, t.end));
                }
                vf.push(dt);
            }
        }
        if e.vfade_in > 0.0 {
            vf.push(format!("fade=t=in:st=0:d={:.3}", e.vfade_in));
        }
        if e.vfade_out > 0.0 && pl.dur > e.vfade_out {
            vf.push(format!("fade=t=out:st={:.3}:d={:.3}", pl.dur - e.vfade_out, e.vfade_out));
        }
        let ten = v.bit10;
        let cpu_enc = if is_gif {
            "gif".to_string()
        } else if v.enc.is_empty() {
            f.venc.to_string()
        } else {
            let ve = fmt::venc(&v.enc).ok_or_else(|| PlanErr::Codec(v.enc.clone(), f.label.into()))?;
            if !fmt::venc_ok(f, &v.enc) {
                return Err(PlanErr::Codec(ve.1.into(), f.label.into()));
            }
            ve.2.to_string()
        };
        let enc_codec = fmt::VENC.iter().find(|x| x.2 == cpu_enc && (v.enc.is_empty() || x.0 == v.enc)).map(|x| x.3).unwrap_or("");
        let same_codec = v.enc.is_empty() || enc_codec == sv.codec_name;
        let mut why: Vec<&str> = vec![];
        if !vf.is_empty() || mark_in.is_some() {
            why.push("filters or edits are applied");
        }
        if !same_codec {
            why.push("a different codec was chosen");
        }
        if !matches!(v.rate, Rate::Auto) {
            why.push("a quality or bitrate was set");
        }
        if !f.vcopy.contains(&sv.codec_name.as_str()) && f.key != "mkv" {
            why.push("the source codec isn't supported by this container");
        }
        if v.fps > 0.0 || v.bit10 || !v.pix.is_empty() || v.gop > 0 || !v.aspect.is_empty() || !v.color.is_empty() || v.two_pass || !v.profile.is_empty() {
            why.push("encoder settings were changed");
        }
        if trimmed && !e.lossless_trim && c.mode == Mode::Auto {
            why.push("frame-accurate trimming needs re-encoding");
        }
        if is_gif && sv.codec_name != "gif" {
            why.push("GIF output");
        }
        let copy = c.mode != Mode::Encode && why.is_empty();
        if c.mode == Mode::Copy && !copy {
            return Err(PlanErr::NoCopy(why.join(", ")));
        }
        pl.dims = dims;
        let label;
        if is_gif {
            let g = &c.gif;
            let gfps = if g.fps > 0.0 { g.fps } else { 15.0 };
            let gw = if g.w > 0 { g.w } else { dims.map(|d| d.0.min(480)).unwrap_or(480) };
            let colors = if g.colors >= 2 { g.colors.min(256) } else { 256 };
            let dither = if g.dither || g.colors == 0 { "sierra2_4a" } else { "none" };
            let mut chain = vf.clone();
            chain.retain(|x| !x.starts_with("scale="));
            chain.push(format!("fps={gfps}"));
            chain.push(format!("scale={gw}:-1:flags=lanczos"));
            fc = Some(format!("[0:v]{},split[a][b];[a]palettegen=max_colors={colors}:stats_mode=diff[p];[b][p]paletteuse=dither={dither}[vout]", chain.join(",")));
            vmap = vec!["-map".into(), "[vout]".into()];
            vargs.extend(["-loop".into(), "0".into()]);
            pl.venc = "gif".into();
            pl.dims = Some((gw, dims.map(|d| (d.1 as f64 * gw as f64 / d.0 as f64).round() as u32).unwrap_or(0)));
            label = None;
        } else if copy {
            vmap = vec!["-map".into(), format!("0:{}", sv.index)];
            vargs.extend(["-c:v".into(), "copy".into()]);
            pl.vcopy = true;
            pl.venc = "copy".into();
            pl.vkbps = sv.kbps().unwrap_or(0.0);
            label = None;
        } else {
            let (enc, hw) = pick_venc(&cpu_enc, c.hw, ctx, &v.rate, v.two_pass);
            pl.hw_used = hw;
            pl.venc = enc.clone();
            // Most encoders need even dimensions.
            if let Some(d) = dims {
                if !vf.iter().any(|x| x.starts_with("scale=")) && !matches!(enc.as_str(), "ffv1" | "prores_ks" | "png") {
                    let unscaled = out_dims(src_dims, &VOpts { rotate: v.rotate, ..Default::default() }, &e.crop);
                    let raw = if let Some(cr) = e.crop.as_ref().filter(|c| c.w > 0 && c.h > 0) { (cr.w, cr.h) } else { src_dims };
                    if raw.0 % 2 == 1 || raw.1 % 2 == 1 || unscaled != d {
                        vf.push(format!("scale={}:{}", d.0, d.1));
                    }
                }
            }
            if let Some(mi) = mark_in {
                let m = e.mark.as_ref().unwrap();
                let ow = dims.map(|d| d.0).unwrap_or(1280) as f64;
                let mw = even(ow * if m.scale > 0.0 { m.scale.min(1.0) } else { 0.18 });
                let op = if m.opacity > 0.0 { m.opacity.min(1.0) } else { 0.85 };
                let (x, y) = pos_xy(if m.pos.is_empty() { "br" } else { &m.pos }, 24, "w", "h", "W", "H");
                let base = if vf.is_empty() { "null".to_string() } else { vf.join(",") };
                fc = Some(format!("[0:{}]{base}[v0];[{mi}:v]scale={mw}:-1,format=rgba,colorchannelmixer=aa={op:.2}[wm];[v0][wm]overlay={x}:{y}:format=auto[vout]", sv.index));
                vmap = vec!["-map".into(), "[vout]".into()];
            } else {
                vmap = vec!["-map".into(), format!("0:{}", sv.index)];
                if !vf.is_empty() {
                    vargs.extend(["-vf".into(), vf.join(",")]);
                }
            }
            vargs.extend(["-c:v".into(), enc.clone()]);
            // Rate control.
            let dur = pl.dur;
            let akbps_guess = if want_a { if c.a.kbps > 0 { c.a.kbps as f64 } else { 160.0 } } else { 0.0 };
            match v.rate {
                Rate::Size { mb } => {
                    let t = size::target(mb, dur, akbps_guess).map_err(PlanErr::Bad)?;
                    vargs.extend(["-b:v".into(), format!("{}k", t.vkbps), "-maxrate".into(), format!("{}k", (t.vkbps as f64 * 1.5) as u32), "-bufsize".into(), format!("{}k", t.vkbps * 2)]);
                    pl.vkbps = t.vkbps as f64;
                }
                Rate::Kbps { kbps, cbr } => {
                    vargs.extend(["-b:v".into(), format!("{kbps}k")]);
                    if cbr {
                        vargs.extend(["-minrate".into(), format!("{kbps}k"), "-maxrate".into(), format!("{kbps}k"), "-bufsize".into(), format!("{}k", kbps * 2)]);
                        if enc == "libx264" {
                            vargs.extend(["-x264-params".into(), "nal-hrd=cbr".into()]);
                        }
                    }
                    pl.vkbps = kbps as f64;
                }
                Rate::Crf { q } => crf_args(&enc, q, &mut vargs),
                Rate::Auto => crf_args(&enc, default_crf(&enc), &mut vargs),
            }
            // Encoder specifics.
            match enc.as_str() {
                "libx264" | "libx265" => {
                    vargs.extend(["-preset".into(), if v.preset.is_empty() { "medium".into() } else { v.preset.clone() }]);
                    if !v.profile.is_empty() {
                        vargs.extend(["-profile:v".into(), v.profile.clone()]);
                    }
                    if !v.level.is_empty() {
                        vargs.extend(["-level:v".into(), v.level.clone()]);
                    }
                    if v.enc == "x264rgb" {
                        vargs.retain(|a| a != "-crf");
                        vargs.extend(["-qp".into(), "0".into()]);
                    }
                    if enc == "libx265" {
                        vargs.extend(["-tag:v".into(), "hvc1".into()]);
                    }
                }
                "libsvtav1" => vargs.extend(["-preset".into(), if v.preset.is_empty() { "8".into() } else { v.preset.clone() }]),
                "libvpx-vp9" => vargs.extend(["-row-mt".into(), "1".into(), "-deadline".into(), "good".into(), "-cpu-used".into(), if v.preset.is_empty() { "2".into() } else { v.preset.clone() }]),
                "libvpx" => vargs.extend(["-deadline".into(), "good".into(), "-cpu-used".into(), "2".into()]),
                "prores_ks" => vargs.extend(["-profile:v".into(), if v.profile.is_empty() { "3".into() } else { v.profile.clone() }, "-vendor".into(), "apl0".into()]),
                "dnxhd" => vargs.extend(["-profile:v".into(), if v.profile.is_empty() { "dnxhr_hq".into() } else { v.profile.clone() }]),
                "ffv1" => vargs.extend(["-level".into(), "3".into(), "-g".into(), "1".into(), "-slicecrc".into(), "1".into()]),
                e2 if e2.ends_with("_nvenc") => vargs.extend(["-preset".into(), if v.preset.is_empty() { if c.hw == HwPref::Speed { "p3".into() } else { "p5".into() } } else { v.preset.clone() }, "-tune".into(), "hq".into()]),
                e2 if e2.ends_with("_qsv") => vargs.extend(["-preset".into(), if c.hw == HwPref::Speed { "faster".into() } else { "medium".into() }]),
                e2 if e2.ends_with("_amf") => vargs.extend(["-quality".into(), if c.hw == HwPref::Speed { "speed".into() } else { "balanced".into() }]),
                _ => {}
            }
            // Pixel format.
            let pix = if !v.pix.is_empty() {
                Some(v.pix.clone())
            } else {
                match enc.as_str() {
                    "prores_ks" => Some("yuv422p10le".into()),
                    "dnxhd" => Some(if ten { "yuv422p10le".into() } else { "yuv422p".into() }),
                    "ffv1" => None,
                    "libx264" if ten => Some("yuv420p10le".into()),
                    "libx264" if v.enc == "x264rgb" => None,
                    "libx265" | "libsvtav1" | "libvpx-vp9" if ten || (sv.ten_bit() && !v.tonemap) => Some("yuv420p10le".into()),
                    e2 if (e2.starts_with("hevc_") || e2.starts_with("av1_")) && (ten || (sv.ten_bit() && !v.tonemap)) => Some("p010le".into()),
                    e2 if e2.ends_with("_nvenc") || e2.ends_with("_qsv") || e2.ends_with("_amf") => Some("nv12".into()),
                    "mjpeg" => Some("yuvj420p".into()),
                    "wmv2" | "mpeg2video" | "mpeg4" | "libx264" | "libtheora" | "libvpx" | "libx265" | "libsvtav1" | "libvpx-vp9" => Some("yuv420p".into()),
                    _ => None,
                }
            };
            if let Some(px) = pix {
                vargs.extend(["-pix_fmt".into(), px]);
            }
            // HDR preservation: carry color tags when encoding 10-bit HDR without tone mapping.
            if hdr && !v.tonemap {
                if let (Some(pr), Some(tr), Some(cs)) = (&sv.color_primaries, &sv.color_transfer, &sv.color_space) {
                    vargs.extend(["-color_primaries".into(), pr.clone(), "-color_trc".into(), tr.clone(), "-colorspace".into(), cs.clone()]);
                }
                if enc == "libx265" && !vargs.iter().any(|a| a == "-x265-params") {
                    vargs.extend(["-x265-params".into(), "hdr-opt=1:repeat-headers=1".into()]);
                }
                if !(ten || sv.ten_bit()) {
                    pl.notes.push("HDR source encoded to 8-bit; consider 10-bit or tone mapping.".into());
                }
            } else if !v.color.is_empty() {
                let (cs, pr, tr) = match v.color.as_str() {
                    "bt2020" => ("bt2020nc", "bt2020", "bt2020-10"),
                    "bt601" => ("smpte170m", "smpte170m", "smpte170m"),
                    _ => ("bt709", "bt709", "bt709"),
                };
                vargs.extend(["-colorspace".into(), cs.into(), "-color_primaries".into(), pr.into(), "-color_trc".into(), tr.into()]);
            }
            if v.gop > 0 {
                vargs.extend(["-g".into(), s(v.gop)]);
            }
            if !v.aspect.is_empty() {
                vargs.extend(["-aspect".into(), v.aspect.clone()]);
            }
            if matches!(enc.as_str(), "mpeg2video") && f.mux == "mxf" {
                vargs.extend(["-r".into(), "25".into()]);
            }
            label = Some(enc);
        }
        let _ = label;
    } else if f.kind == Kind::Video && !is_gif {
        vargs.push("-vn".into());
    }

    // ---------- Audio ----------
    let mut aargs: Vec<String> = vec![];
    let mut amap: Vec<String> = vec![];
    if want_a {
        let a = &c.a;
        let (ain, srcs): (u32, Vec<&crate::probe::Stream>) = match audio_in {
            Some(i) => (i, vec![]),
            None => {
                let all = p.audios();
                let pick: Vec<_> = if a.all_tracks {
                    all.clone()
                } else if a.tracks.is_empty() {
                    all.iter().take(1).copied().collect()
                } else {
                    a.tracks.iter().filter_map(|t| all.get(*t as usize).copied()).collect()
                };
                (0, pick)
            }
        };
        if audio_in.is_some() {
            amap.extend(["-map".into(), format!("{ain}:a:0")]);
        } else {
            for st in &srcs {
                amap.extend(["-map".into(), format!("0:{}", st.index)]);
            }
        }
        let first = srcs.first().copied().or(src_a);
        let mut af: Vec<String> = vec![];
        if a.cut_silence {
            af.push("silenceremove=start_periods=1:start_threshold=-50dB:stop_periods=-1:stop_threshold=-50dB:stop_duration=0.6".into());
        }
        if speed != 1.0 {
            af.extend(atempo(speed));
        }
        if a.gain.abs() > 0.01 {
            af.push(format!("volume={:.2}dB", a.gain));
        }
        if a.lufs < 0.0 {
            af.push(format!("loudnorm=I={:.1}:TP=-1.5:LRA=11", a.lufs));
        }
        if a.fade_in > 0.0 {
            af.push(format!("afade=t=in:st=0:d={:.3}", a.fade_in));
        }
        if a.fade_out > 0.0 && pl.dur > a.fade_out {
            af.push(format!("afade=t=out:st={:.3}:d={:.3}", pl.dur - a.fade_out, a.fade_out));
        }
        let mut enc = if a.enc.is_empty() {
            f.aenc.to_string()
        } else {
            let ae = fmt::aenc(&a.enc).ok_or_else(|| PlanErr::Codec(a.enc.clone(), f.label.into()))?;
            if !fmt::aenc_ok(f, &a.enc) {
                return Err(PlanErr::Codec(ae.1.into(), f.label.into()));
            }
            ae.2.to_string()
        };
        if enc.starts_with("pcm_") {
            // Lossy sources decode to float; 16-bit keeps everything they contain.
            let src_depth = first.filter(|s| fmt::lossless_audio(&s.codec_name)).and_then(|s| s.depth());
            let depth = if f.mux == "mxf" { a.depth.min(24) } else { a.depth };
            enc = pcm_for(f, depth, src_depth.map(|d| if f.mux == "mxf" { d.min(24) } else { d })).into();
        }
        let src_codec = first.map(|s| s.codec_name.clone()).unwrap_or_default();
        let enc_codec = fmt::AENC.iter().find(|x| x.2 == enc).map(|x| x.3.to_string()).unwrap_or_else(|| enc.clone());
        let codec_ok = if a.enc.is_empty() { f.acopy.contains(&src_codec.as_str()) || f.key == "mkv" } else { enc_codec == src_codec || (enc.starts_with("pcm_") && src_codec == enc) };
        let changed = !af.is_empty() || a.kbps > 0 || a.rate > 0 || a.ch > 0 || a.depth > 0 || audio_in.is_some() && !f.acopy.is_empty() && false;
        let copy = c.mode != Mode::Encode && codec_ok && !changed && !src_codec.is_empty() && (f.key == "mkv" || f.acopy.contains(&src_codec.as_str())) && !(trimmed && !e.lossless_trim && c.mode == Mode::Auto && want_v && !pl.vcopy);
        if c.mode == Mode::Copy && !copy {
            return Err(PlanErr::NoCopy("the audio needs to be re-encoded".into()));
        }
        if !af.is_empty() {
            aargs.extend(["-af".into(), af.join(",")]);
        }
        if copy {
            aargs.extend(["-c:a".into(), "copy".into()]);
            pl.acopy = true;
            pl.aenc = "copy".into();
            pl.akbps = first.and_then(|s| s.kbps()).unwrap_or(0.0);
        } else {
            aargs.extend(["-c:a".into(), enc.clone()]);
            let lossless = fmt::lossless_audio(&enc_codec) || enc.starts_with("pcm_");
            let src_rate = first.and_then(|s| s.rate()).unwrap_or(48000);
            let mut rate = if a.rate > 0 { a.rate } else { 0 };
            match enc.as_str() {
                "libopus" => rate = opus_rate(if rate > 0 { rate } else { src_rate }),
                "libopencore_amrnb" => rate = 8000,
                "ac3" | "eac3" | "mp2" if rate == 0 || rate > 48000 => rate = if src_rate == 44100 { 44100 } else { 48000 },
                "libmp3lame" if rate > 48000 || (rate == 0 && src_rate > 48000) => rate = 48000,
                "aac" | "libvorbis" | "wmav2" if rate > 96000 || (rate == 0 && src_rate > 96000) => rate = 48000,
                _ => {}
            }
            if f.mux == "mxf" || f.mux == "vob" {
                rate = 48000;
            }
            if rate > 0 {
                aargs.extend(["-ar".into(), s(rate)]);
            }
            let mut ch = a.ch;
            if enc == "libopencore_amrnb" {
                ch = 1;
            }
            if ch == 0 && matches!(enc.as_str(), "libmp3lame" | "wmav2" | "mp2") && first.and_then(|s| s.channels).unwrap_or(2) > 2 {
                ch = 2;
            }
            if ch > 0 {
                aargs.extend(["-ac".into(), s(ch)]);
            }
            if !lossless {
                let def = match enc.as_str() {
                    "libopus" => 128,
                    "ac3" => 448,
                    "eac3" => 640,
                    "mp2" => 224,
                    "libopencore_amrnb" => 0,
                    "aac" if f.kind == Kind::Video => 160,
                    _ => 192,
                };
                let k = if a.kbps > 0 { a.kbps } else { def };
                if enc == "libopencore_amrnb" {
                    aargs.extend(["-b:a".into(), "12.2k".into()]);
                } else {
                    aargs.extend(["-b:a".into(), format!("{k}k")]);
                }
                pl.akbps = k as f64 * if a.all_tracks { srcs.len().max(1) as f64 } else { 1.0 };
            } else {
                match enc.as_str() {
                    "flac" => {
                        aargs.extend(["-compression_level".into(), "8".into()]);
                        let d = if a.depth > 0 { a.depth } else { first.and_then(|s| s.depth()).unwrap_or(16) };
                        aargs.extend(["-sample_fmt".into(), if d > 16 { "s32".into() } else { "s16".into() }]);
                    }
                    "alac" => {
                        let d = if a.depth > 0 { a.depth } else { first.and_then(|s| s.depth()).unwrap_or(16) };
                        aargs.extend(["-sample_fmt".into(), if d > 16 { "s32p".into() } else { "s16p".into() }]);
                    }
                    _ => {}
                }
                let r = if rate > 0 { rate } else { src_rate } as f64;
                let d = if a.depth > 0 { a.depth } else { 16 } as f64;
                let chn = if ch > 0 { ch } else { first.and_then(|s| s.channels).unwrap_or(2) } as f64;
                pl.akbps = r * d * chn / 1000.0 * if enc == "flac" || enc == "alac" { 0.6 } else { 1.0 };
            }
            pl.aenc = enc.clone();
            if lossless && first.map(|s| !fmt::lossless_audio(&s.codec_name)).unwrap_or(false) {
                pl.notes.push("The source audio is lossy. A lossless format keeps it exactly as it is now but can't restore quality that was already lost.".into());
            }
        }
    } else if f.kind != Kind::Audio || c.no_audio {
        aargs.push("-an".into());
    }

    // ---------- Subtitles ----------
    let mut sargs: Vec<String> = vec![];
    let mut smap: Vec<String> = vec![];
    if want_v && !is_gif && !c.subs.drop && c.subs.burn.is_empty() && f.kind == Kind::Video {
        let mut n = 0;
        let text = ["subrip", "ass", "ssa", "webvtt", "mov_text", "text", "srt"];
        for st in p.subs() {
            let cp = f.scopy.contains(&st.codec_name.as_str());
            let conv = !f.senc.is_empty() && text.contains(&st.codec_name.as_str());
            if cp || conv {
                smap.extend(["-map".into(), format!("0:{}", st.index)]);
                sargs.extend([format!("-c:s:{n}"), if cp { "copy".into() } else { f.senc.into() }]);
                n += 1;
            } else {
                pl.notes.push(format!("Subtitle track {} ({}) can't be stored in {} and was left out.", st.index, st.codec_name, f.label));
            }
        }
        for i in &sub_ins {
            smap.extend(["-map".into(), format!("{i}:s:0")]);
            sargs.extend([format!("-c:s:{n}"), if f.key == "mkv" { "copy".into() } else { f.senc.into() }]);
            n += 1;
        }
    } else if !p.subs().is_empty() && f.kind == Kind::Video && !is_gif && c.subs.burn.is_empty() && !c.subs.drop {
        pl.notes.push(format!("{} can't hold subtitle tracks, so they were left out.", f.label));
    }
    if f.kind == Kind::Video && !is_gif && smap.is_empty() {
        sargs.push("-sn".into());
    }

    // ---------- Cover art for audio outputs ----------
    let mut art: Vec<String> = vec![];
    if f.kind == Kind::Audio && matches!(f.key, "mp3" | "m4a" | "flac" | "alac") && !c.meta.strip {
        if let Some(ai) = art_in {
            art.extend(["-map".into(), format!("{ai}:v:0"), "-c:v".into(), "mjpeg".into(), "-disposition:v:0".into(), "attached_pic".into()]);
        } else if let Some(a) = p.art().filter(|_| !c.meta.drop_art) {
            art.extend(["-map".into(), format!("0:{}", a.index), "-c:v".into(), "copy".into(), "-disposition:v:0".into(), "attached_pic".into()]);
        }
    }

    // ---------- Metadata ----------
    let mut meta: Vec<String> = vec![];
    if c.meta.strip {
        meta.extend(["-map_metadata".into(), "-1".into(), "-fflags".into(), "+bitexact".into()]);
        if want_v && !pl.vcopy && !is_gif {
            meta.extend(["-flags:v".into(), "+bitexact".into()]);
        }
        if want_a && !pl.acopy {
            meta.extend(["-flags:a".into(), "+bitexact".into()]);
        }
    } else if audio_in.is_none() {
        meta.extend(["-map_metadata".into(), "0".into()]);
    }
    if c.meta.drop_chapters || c.meta.strip {
        meta.extend(["-map_chapters".into(), "-1".into()]);
    }
    for (k, v) in &c.meta.set {
        let k = k.trim();
        if !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.') {
            meta.extend(["-metadata".into(), format!("{k}={v}")]);
        }
    }
    if f.key == "mp3" {
        meta.extend(["-id3v2_version".into(), "3".into()]);
    }

    // ---------- Output ----------
    let mut tail: Vec<String> = vec![];
    if trimmed && seg > 0.0 {
        tail.extend(["-t".into(), format!("{:.3}", seg * loops as f64 / speed)]);
    }
    if matches!(f.mux, "mp4" | "mov" | "ipod") && (c.v.faststart || f.kind == Kind::Audio) {
        tail.extend(["-movflags".into(), "+faststart".into()]);
    }
    if f.key == "m2ts" {
        tail.extend(["-mpegts_m2ts_mode".into(), "1".into()]);
    }
    if f.mux == "webm" && pl.venc != "copy" {
        // WebM wants cues at the front for seeking in browsers.
        tail.extend(["-cues_to_front".into(), "1".into()]);
    }
    tail.extend(c.extra.iter().cloned());
    tail.extend(["-f".into(), f.mux.into(), "-n".into(), out.into()]);

    let mut fcargs = vec![];
    if let Some(g) = &fc {
        fcargs.extend(["-filter_complex".into(), g.clone()]);
    }

    let body = |pass: Option<u8>| -> Vec<String> {
        let mut a = pre.clone();
        a.extend(inputs.clone());
        a.extend(fcargs.clone());
        a.extend(vmap.clone());
        if pass != Some(1) {
            a.extend(amap.clone());
            a.extend(smap.clone());
            a.extend(art.clone());
        }
        a.extend(vargs.clone());
        if let Some(n) = pass {
            if pl.venc == "libx265" {
                let i = a.iter().position(|x| x == "-x265-params");
                let extra = format!("pass={n}:stats={}.log", ctx.log);
                match i {
                    Some(i) => a[i + 1] = format!("{}:{extra}", a[i + 1]),
                    None => a.extend(["-x265-params".into(), extra]),
                }
            } else {
                a.extend(["-pass".into(), s(n), "-passlogfile".into(), ctx.log.clone()]);
            }
        }
        if pass == Some(1) {
            a.extend(["-an".into(), "-sn".into()]);
            if trimmed && seg > 0.0 {
                a.extend(["-t".into(), format!("{:.3}", seg * loops as f64 / speed)]);
            }
            a.extend(["-f".into(), "null".into(), "-".into()]);
        } else {
            a.extend(aargs.clone());
            a.extend(sargs.clone());
            a.extend(meta.clone());
            a.extend(tail.clone());
        }
        a
    };

    let two = want_v && !pl.vcopy && !is_gif && (c.v.two_pass || matches!(c.v.rate, Rate::Size { .. })) && matches!(pl.venc.as_str(), "libx264" | "libx265" | "libvpx-vp9" | "libvpx" | "mpeg2video" | "mpeg4");
    if two {
        pl.steps = vec![body(Some(1)), body(Some(2))];
    } else {
        pl.steps = vec![body(None)];
    }
    pl.remux = (!want_v || pl.vcopy) && (!want_a || pl.acopy) && fc.is_none();
    if pl.remux {
        pl.notes.insert(0, "Fast lossless remux: streams are copied without re-encoding.".into());
    }
    Ok(pl)
}

fn crf_args(enc: &str, q: u32, a: &mut Vec<String>) {
    match enc {
        "libx264" | "libx265" | "libsvtav1" => a.extend(["-crf".into(), s(q)]),
        "libvpx-vp9" => a.extend(["-crf".into(), s(q), "-b:v".into(), "0".into()]),
        "libvpx" => a.extend(["-crf".into(), s(q.clamp(4, 63)), "-b:v".into(), "8M".into()]),
        e if e.ends_with("_nvenc") => a.extend(["-rc".into(), "vbr".into(), "-cq".into(), s(q), "-b:v".into(), "0".into()]),
        e if e.ends_with("_qsv") => a.extend(["-global_quality".into(), s(q)]),
        e if e.ends_with("_amf") => a.extend(["-rc".into(), "cqp".into(), "-qp_i".into(), s(q), "-qp_p".into(), s(q), "-qp_b".into(), s(q + 2)]),
        "mpeg2video" | "mpeg4" | "wmv2" | "mjpeg" | "libtheora" | "flv" => a.extend(["-q:v".into(), s(q.clamp(1, 31))]),
        _ => {}
    }
}

/// Plan for still-image conversion.
pub fn plan_img(o: &ImgOpts, p: &Probe, inp: &str, out: &str) -> Result<Plan, PlanErr> {
    let f = fmt::get(&o.fmt).filter(|f| f.kind == Kind::Image).ok_or_else(|| PlanErr::Fmt(o.fmt.clone()))?;
    let v = p.video().ok_or(PlanErr::Missing("image"))?;
    let (sw, sh) = (v.width.unwrap_or(0), v.height.unwrap_or(0));
    let mut vf: Vec<String> = vec![];
    let (mut w, mut h) = (sw, sh);
    if let Some(c) = &o.crop {
        if c.w > 0 && c.h > 0 {
            vf.push(format!("crop={}:{}:{}:{}", c.w, c.h, c.x, c.y));
            w = c.w;
            h = c.h;
        }
    }
    match o.rotate {
        90 => {
            vf.push("transpose=1".into());
            std::mem::swap(&mut w, &mut h);
        }
        180 => vf.push("hflip,vflip".into()),
        270 => {
            vf.push("transpose=2".into());
            std::mem::swap(&mut w, &mut h);
        }
        _ => {}
    }
    if o.hflip {
        vf.push("hflip".into());
    }
    if o.vflip {
        vf.push("vflip".into());
    }
    let (mut tw, mut th) = (w, h);
    if o.pct > 0 && o.pct != 100 {
        tw = (w as f64 * o.pct as f64 / 100.0).round().max(1.0) as u32;
        th = (h as f64 * o.pct as f64 / 100.0).round().max(1.0) as u32;
    } else if o.w > 0 && o.h > 0 {
        tw = o.w;
        th = o.h;
    } else if o.w > 0 && w > 0 {
        tw = o.w;
        th = ((h as f64) * o.w as f64 / w as f64).round().max(1.0) as u32;
    } else if o.h > 0 && h > 0 {
        th = o.h;
        tw = ((w as f64) * o.h as f64 / h as f64).round().max(1.0) as u32;
    }
    if f.key == "ico" {
        let m = tw.max(th);
        if m > 256 {
            tw = (tw as f64 * 256.0 / m as f64).round().max(1.0) as u32;
            th = (th as f64 * 256.0 / m as f64).round().max(1.0) as u32;
        }
    }
    if (tw, th) != (w, h) && tw > 0 {
        vf.push(format!("scale={tw}:{th}:flags=lanczos"));
    }
    let alpha_ok = matches!(f.key, "png" | "webp" | "avif" | "tiff" | "ico" | "igif");
    let has_alpha = v.pix_fmt.as_deref().map(|p| p.contains('a') && !p.contains("gray") || p.starts_with("pal") || p.contains("rgba") || p.contains("yuva")).unwrap_or(false);
    let mut fc: Option<String> = None;
    let fill = if !o.bg.is_empty() { Some(o.bg.replace('#', "0x")) } else if !alpha_ok && has_alpha { Some("0xffffff".to_string()) } else { None };
    if let Some(col) = fill {
        let chain = if vf.is_empty() { "format=rgba".to_string() } else { format!("{},format=rgba", vf.join(",")) };
        fc = Some(format!("color=c={col}:s={tw}x{th}[bg];[0:v]{chain}[fg];[bg][fg]overlay=shortest=1:format=auto,format=rgb24[vout]"));
        vf.clear();
    }
    let mut a: Vec<String> = vec!["-hide_banner".into(), "-nostdin".into(), "-loglevel".into(), "error".into(), "-progress".into(), "pipe:1".into(), "-nostats".into(), "-i".into(), inp.into()];
    if let Some(g) = fc {
        a.extend(["-filter_complex".into(), g, "-map".into(), "[vout]".into()]);
    } else {
        a.extend(["-map".into(), "0:v:0".into()]);
        if !vf.is_empty() {
            a.extend(["-vf".into(), vf.join(",")]);
        }
    }
    let q = o.quality.clamp(0, 100);
    match f.key {
        "jpg" => {
            let qs = if q == 0 { 3 } else { (2.0 + (100 - q) as f64 * 29.0 / 99.0).round() as u32 };
            a.extend(["-c:v".into(), "mjpeg".into(), "-q:v".into(), s(qs.clamp(2, 31)), "-pix_fmt".into(), "yuvj444p".into(), "-frames:v".into(), "1".into()]);
        }
        "png" => a.extend(["-c:v".into(), "png".into(), "-compression_level".into(), "9".into(), "-frames:v".into(), "1".into()]),
        "webp" => {
            a.extend(["-c:v".into(), "libwebp".into()]);
            if o.lossless {
                a.extend(["-lossless".into(), "1".into()]);
            } else {
                a.extend(["-quality".into(), s(if q == 0 { 82 } else { q })]);
            }
            a.extend(["-frames:v".into(), "1".into()]);
        }
        "avif" => {
            let crf = if o.lossless { 0 } else if q == 0 { 28 } else { ((100 - q) as f64 * 0.63).round() as u32 };
            a.extend(["-c:v".into(), "libaom-av1".into(), "-still-picture".into(), "1".into(), "-crf".into(), s(crf), "-cpu-used".into(), "6".into(), "-frames:v".into(), "1".into()]);
        }
        "bmp" => a.extend(["-c:v".into(), "bmp".into(), "-frames:v".into(), "1".into()]),
        "tiff" => a.extend(["-c:v".into(), "tiff".into(), "-compression_algo".into(), "deflate".into(), "-frames:v".into(), "1".into()]),
        "ico" => a.extend(["-c:v".into(), "png".into(), "-pix_fmt".into(), "rgba".into(), "-frames:v".into(), "1".into()]),
        "igif" => a.extend(["-c:v".into(), "gif".into(), "-frames:v".into(), "1".into()]),
        _ => {}
    }
    a.extend(["-map_metadata".into(), "-1".into(), "-f".into(), f.mux.into()]);
    if f.mux == "image2" {
        a.extend(["-update".into(), "1".into()]);
    }
    a.extend(["-n".into(), out.into()]);
    Ok(Plan { steps: vec![a], dims: Some((tw, th)), venc: f.venc.into(), dur: 0.0, ..Default::default() })
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::probe::parse;

    fn src(vc: &str, ac: &str) -> Probe {
        parse(&format!(
            r#"{{"streams":[{{"index":0,"codec_name":"{vc}","codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30/1","pix_fmt":"yuv420p"}},
            {{"index":1,"codec_name":"{ac}","codec_type":"audio","sample_rate":"48000","channels":2}}],
            "format":{{"format_name":"mov","duration":"60.0","size":"75000000"}}}}"#
        ))
        .unwrap()
    }

    fn has(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }

    #[test]
    fn remux_when_compatible() {
        let p = plan(&Conv::new("mp4"), &src("h264", "aac"), "in.mkv", "out.mp4", &Ctx::default()).unwrap();
        assert!(p.remux);
        assert!(has(&p.steps[0], &["-c:v", "copy"]));
        assert!(has(&p.steps[0], &["-c:a", "copy"]));
    }

    #[test]
    fn encode_when_incompatible() {
        let p = plan(&Conv::new("webm"), &src("h264", "aac"), "in.mp4", "out.webm", &Ctx::default()).unwrap();
        assert!(!p.remux);
        assert!(has(&p.steps[0], &["-c:v", "libvpx-vp9"]));
        assert!(has(&p.steps[0], &["-c:a", "libopus"]));
    }

    #[test]
    fn copy_mode_refuses() {
        let mut c = Conv::new("webm");
        c.mode = Mode::Copy;
        assert!(matches!(plan(&c, &src("h264", "aac"), "a", "b", &Ctx::default()), Err(PlanErr::NoCopy(_))));
    }

    #[test]
    fn audio_extract() {
        let p = plan(&Conv::new("mp3"), &src("h264", "aac"), "in.mp4", "out.mp3", &Ctx::default()).unwrap();
        let a = &p.steps[0];
        assert!(!a.iter().any(|x| x == "0:0"));
        assert!(has(a, &["-c:a", "libmp3lame"]));
        assert!(has(a, &["-b:a", "192k"]));
    }

    #[test]
    fn target_size_two_pass() {
        let mut c = Conv::new("mp4");
        c.v.rate = Rate::Size { mb: 10.0 };
        let p = plan(&c, &src("h264", "aac"), "in.mp4", "o.mp4", &Ctx { log: "x".into(), ..Default::default() }).unwrap();
        assert_eq!(p.steps.len(), 2);
        assert!(has(&p.steps[0], &["-pass", "1"]));
        assert!(p.vkbps > 1000.0 && p.vkbps < 1300.0, "{}", p.vkbps);
    }

    #[test]
    fn hw_pick() {
        let mut c = Conv::new("mp4");
        c.v.rate = Rate::Crf { q: 23 };
        let ctx = Ctx { hw: vec!["h264_nvenc".into()], ..Default::default() };
        let p = plan(&c, &src("hevc", "aac"), "a", "b", &ctx).unwrap();
        assert_eq!(p.venc, "h264_nvenc");
        c.hw = HwPref::Cpu;
        let p = plan(&c, &src("hevc", "aac"), "a", "b", &ctx).unwrap();
        assert_eq!(p.venc, "libx264");
    }

    #[test]
    fn scale_even_and_fit() {
        let v = VOpts { h: 720, fit: true, ..Default::default() };
        assert_eq!(out_dims((1920, 1080), &v, &None), (1280, 720));
        let v = VOpts { h: 2160, fit: true, ..Default::default() };
        assert_eq!(out_dims((1920, 1080), &v, &None), (1920, 1080));
        let v = VOpts { rotate: 90, ..Default::default() };
        assert_eq!(out_dims((1921, 1081), &v, &None), (1080, 1920));
    }

    #[test]
    fn extra_args() {
        assert!(check_extra(&["-tune".into(), "film".into()]).is_ok());
        assert!(check_extra(&["-y".into()]).is_err());
        assert!(check_extra(&["-tune".into(), "film".into(), "out.mp4".into()]).is_err());
    }

    #[test]
    fn gif_palette() {
        let p = plan(&Conv::new("gif"), &src("h264", "aac"), "a", "b.gif", &Ctx::default()).unwrap();
        let a = p.steps[0].join(" ");
        assert!(a.contains("palettegen"));
        assert!(!a.contains("-c:a"));
    }

    #[test]
    fn trim_forces_encode_in_auto() {
        let mut c = Conv::new("mp4");
        c.edit.start = 5.0;
        c.edit.end = 10.0;
        let p = plan(&c, &src("h264", "aac"), "a", "b", &Ctx::default()).unwrap();
        assert!(!p.vcopy);
        assert!((p.dur - 5.0).abs() < 1e-6);
        c.edit.lossless_trim = true;
        let p = plan(&c, &src("h264", "aac"), "a", "b", &Ctx::default()).unwrap();
        assert!(p.vcopy);
    }

    #[test]
    fn filter_paths() {
        assert_eq!(fpath("C:\\a b\\x.srt"), "'C\\:/a b/x.srt'");
    }
}
