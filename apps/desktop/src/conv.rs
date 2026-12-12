//! Screen forms → conversion specs, estimates and queue jobs.

use crate::st::{self, flag, setting, ss, with, Entry};
use crate::*;
use mm_core::fmt::{self, Kind};
use mm_core::job::{Check, Job, Post, Pre, Task};
use mm_core::ops::Op;
use mm_core::spec::*;
use mm_core::{est, name, plan, size, Ctx};
use slint::ComponentHandle;
use std::path::{Path, PathBuf};

pub const RES: [u32; 8] = [0, 2160, 1440, 1080, 720, 540, 480, 360];
pub const FPS: [f64; 11] = [0.0, 120.0, 60.0, 59.94, 50.0, 30.0, 29.97, 25.0, 24.0, 23.976, 15.0];
pub const VKBPS: [u32; 8] = [0, 64, 96, 128, 160, 192, 256, 320];
pub const AKBPS: [u32; 9] = [0, 32, 64, 96, 128, 160, 192, 256, 320];
pub const ARATE: [u32; 11] = [0, 8000, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000];
pub const DEPTH: [u32; 4] = [0, 16, 24, 32];
pub const CH: [u32; 4] = [0, 1, 2, 6];
pub const SCALERS: [&str; 6] = ["lanczos", "bicubic", "bilinear", "spline", "area", "neighbor"];
pub const COLORS: [&str; 4] = ["", "bt709", "bt2020", "bt601"];

pub fn hw_of(i: i32) -> HwPref {
    match i {
        1 => HwPref::Speed,
        2 => HwPref::Quality,
        3 => HwPref::Cpu,
        4 => HwPref::Nvenc,
        5 => HwPref::Qsv,
        6 => HwPref::Amf,
        _ => HwPref::Auto,
    }
}

pub fn default_hw() -> HwPref {
    hw_of(setting("hw", "0").parse().unwrap_or(0))
}

/// Formats for the Video screen: video containers, then audio-only outputs.
pub fn video_fmts() -> Vec<(&'static str, String)> {
    let mut v: Vec<(&str, String)> = fmt::of_kind(Kind::Video).map(|f| (f.key, f.label.to_string())).collect();
    v.extend(fmt::of_kind(Kind::Audio).map(|f| (f.key, format!("{} · audio only", f.label))));
    v
}

pub fn audio_fmts() -> Vec<(&'static str, String)> {
    fmt::of_kind(Kind::Audio).map(|f| (f.key, f.label.to_string())).collect()
}

pub fn image_fmts() -> Vec<(&'static str, String)> {
    fmt::of_kind(Kind::Image).map(|f| (f.key, if f.key == "igif" { "GIF".into() } else { f.label.to_string() })).collect()
}

pub fn venc_opts(fmt_key: &str) -> Vec<(&'static str, String)> {
    let Some(f) = fmt::get(fmt_key) else { return vec![("", "Auto".into())] };
    let def = fmt::VENC.iter().find(|v| v.2 == f.venc).map(|v| v.1).unwrap_or(f.venc);
    let mut v = vec![("", format!("Auto · {def}"))];
    if f.kind == Kind::Video && f.key != "gif" {
        v.extend(fmt::VENC.iter().filter(|e| fmt::venc_ok(f, e.0) && e.0 != "x264rgb").map(|e| (e.0, e.1.to_string())));
    }
    v
}

pub fn aenc_opts(fmt_key: &str) -> Vec<(&'static str, String)> {
    let Some(f) = fmt::get(fmt_key) else { return vec![("", "Auto".into())] };
    let def = fmt::AENC.iter().find(|a| a.2 == f.aenc).map(|a| a.1).unwrap_or(f.aenc);
    let mut v = vec![("", format!("Auto · {def}"))];
    v.extend(fmt::AENC.iter().filter(|a| fmt::aenc_ok(f, a.0)).map(|a| (a.0, a.1.to_string())));
    v
}

pub fn speeds(enc: &str) -> Vec<(&'static str, &'static str)> {
    match enc {
        "libx264" | "libx265" | "" => vec![("", "Medium (default)"), ("ultrafast", "Ultrafast"), ("superfast", "Superfast"), ("veryfast", "Very fast"), ("faster", "Faster"), ("fast", "Fast"), ("slow", "Slow"), ("slower", "Slower"), ("veryslow", "Very slow")],
        "libsvtav1" => vec![("", "8 (default)"), ("4", "4 · slower, better"), ("6", "6"), ("10", "10"), ("12", "12 · fastest")],
        "libvpx-vp9" => vec![("", "2 (default)"), ("0", "0 · best"), ("1", "1"), ("3", "3"), ("4", "4"), ("5", "5 · fastest")],
        _ => vec![("", "Default")],
    }
}

fn num(s: &str) -> f64 {
    let s = s.trim().replace(',', ".");
    mm_core::ops::parse_time(&s).unwrap_or(0.0)
}

fn u(s: &str) -> u32 {
    s.trim().parse::<f64>().map(|v| v.max(0.0) as u32).unwrap_or(0)
}

/// Resolution choice as a target size, applied to the short side so vertical video works.
fn apply_res(v: &mut VOpts, target: u32, p: Option<&mm_core::Probe>) {
    if target == 0 {
        return;
    }
    let portrait = p.and_then(|p| p.video()).map(|s| s.height.unwrap_or(0) > s.width.unwrap_or(0)).unwrap_or(false);
    if portrait {
        v.w = target;
    } else {
        v.h = target;
    }
    v.fit = true;
}

pub fn vid_conv(p: Option<&mm_core::Probe>) -> Conv {
    let u_ = st::ui();
    let g = u_.global::<Vid>();
    let mode = u_.global::<App>().get_mode();
    let fmts = video_fmts();
    let key = fmts.get(g.get_fmt() as usize).map(|f| f.0).unwrap_or("mp4");
    let mut c = Conv::new(key);
    c.hw = default_hw();
    c.meta.strip = g.get_strip();
    let encs = venc_opts(key);
    let enc_key = encs.get(g.get_enc() as usize).map(|e| e.0).unwrap_or("");
    if mode == 0 {
        match g.get_quality() {
            0 => {
                let enc = fmt::venc(enc_key).map(|e| e.2).unwrap_or(fmt::get(key).map(|f| f.venc).unwrap_or("libx264"));
                c.v.rate = Rate::Crf { q: plan::q_to_crf(enc, 88) };
            }
            2 => {
                let enc = fmt::get(key).map(|f| f.venc).unwrap_or("libx264");
                c.v.rate = Rate::Crf { q: plan::q_to_crf(enc, 35) };
                apply_res(&mut c.v, 1080, p);
            }
            _ => {}
        }
        return c;
    }
    c.v.enc = enc_key.to_string();
    apply_res(&mut c.v, RES.get(g.get_res() as usize).copied().unwrap_or(0), p);
    if g.get_res() == 8 {
        c.v.w = u(&g.get_cw());
        c.v.h = u(&g.get_ch());
        c.v.fit = false;
    }
    c.v.fps = FPS.get(g.get_fps() as usize).copied().unwrap_or(0.0);
    c.v.rate = match g.get_rate() {
        1 => Rate::Crf { q: g.get_crf().round() as u32 },
        2 => Rate::Kbps { kbps: u(&g.get_kbps()).max(50), cbr: g.get_cbr() },
        3 => Rate::Size { mb: num(&g.get_mb()).max(0.1) },
        _ => Rate::Auto,
    };
    c.hw = hw_of(g.get_hw());
    c.v.rotate = [0, 90, 180, 270][g.get_rotate().clamp(0, 3) as usize];
    c.v.hflip = g.get_hflip();
    c.v.vflip = g.get_vflip();
    let aencs = aenc_opts(key);
    c.a.enc = aencs.get(g.get_aenc() as usize).map(|a| a.0.to_string()).unwrap_or_default();
    c.a.kbps = VKBPS.get(g.get_akbps() as usize).copied().unwrap_or(0);
    c.a.all_tracks = g.get_all_tracks();
    c.no_audio = g.get_no_audio();
    match g.get_subs() {
        1 => c.subs.drop = true,
        2 => c.subs.burn = if g.get_sub_file().is_empty() { "#0".into() } else { g.get_sub_file().to_string() },
        3 if !g.get_sub_file().is_empty() => c.subs.add = vec![g.get_sub_file().to_string()],
        _ => {}
    }
    if mode >= 2 {
        c.mode = match g.get_conv() {
            1 => Mode::Copy,
            2 => Mode::Encode,
            _ => Mode::Auto,
        };
        let enc = fmt::venc(enc_key).map(|e| e.2).unwrap_or(fmt::get(key).map(|f| f.venc).unwrap_or(""));
        c.v.preset = speeds(enc).get(g.get_speed() as usize).map(|s| s.0.to_string()).unwrap_or_default();
        c.v.profile = g.get_profile().trim().to_string();
        c.v.level = g.get_level().trim().to_string();
        c.v.pix = g.get_pix().trim().to_string();
        c.v.bit10 = g.get_bit10();
        c.v.two_pass = g.get_two_pass();
        c.v.gop = u(&g.get_gop());
        c.v.scaler = SCALERS.get(g.get_scaler() as usize).unwrap_or(&"lanczos").to_string();
        c.v.color = COLORS.get(g.get_color() as usize).unwrap_or(&"").to_string();
        c.v.aspect = g.get_aspect().trim().to_string();
        c.v.deint = g.get_deint();
        c.v.tonemap = g.get_tonemap();
        c.v.faststart = g.get_faststart();
        c.a.rate = [0, 44100, 48000, 96000].get(g.get_arate() as usize).copied().unwrap_or(0);
        c.a.ch = CH.get(g.get_ach() as usize).copied().unwrap_or(0);
        c.extra = split_args(&g.get_extra());
    }
    c
}

/// Split an argument string, honoring double quotes.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    for ch in s.chars() {
        match ch {
            '"' => q = !q,
            c if c.is_whitespace() && !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn aud_conv() -> Conv {
    let u_ = st::ui();
    let g = u_.global::<Aud>();
    let mode = u_.global::<App>().get_mode();
    let key = audio_fmts().get(g.get_fmt() as usize).map(|f| f.0).unwrap_or("mp3");
    let mut c = Conv::new(key);
    c.a.kbps = AKBPS.get(g.get_kbps() as usize).copied().unwrap_or(0);
    if mode >= 1 {
        c.a.rate = ARATE.get(g.get_rate() as usize).copied().unwrap_or(0);
        c.a.depth = DEPTH.get(g.get_depth() as usize).copied().unwrap_or(0);
        c.a.ch = CH.get(g.get_ch() as usize).copied().unwrap_or(0);
        if g.get_norm() {
            let l = g.get_lufs().trim().parse::<f64>().unwrap_or(-14.0);
            c.a.lufs = if l > 0.0 { -l } else if l == 0.0 { -14.0 } else { l };
        }
        c.a.gain = g.get_gain() as f64;
        c.a.fade_in = num(&g.get_fade_in());
        c.a.fade_out = num(&g.get_fade_out());
        c.a.cut_silence = g.get_silence();
        c.edit.start = num(&g.get_start());
        c.edit.end = num(&g.get_end());
        c.meta.strip = g.get_strip();
        c.meta.art = g.get_art().to_string();
    }
    c
}

pub fn img_opts() -> ImgOpts {
    let ui_ = st::ui();
    let g = ui_.global::<Img>();
    let key = image_fmts().get(g.get_fmt() as usize).map(|f| f.0).unwrap_or("jpg");
    let mut o = ImgOpts { fmt: key.into(), quality: g.get_quality().round() as u32, lossless: g.get_lossless(), ..Default::default() };
    match g.get_size_mode() {
        1 => o.w = u(&g.get_w()),
        2 => o.h = u(&g.get_h()),
        3 => o.pct = u(&g.get_pct()),
        4 => {
            o.w = u(&g.get_w());
            o.h = u(&g.get_h());
        }
        _ => {}
    }
    o.rotate = [0, 90, 180, 270][g.get_rotate().clamp(0, 3) as usize];
    o.hflip = g.get_hflip();
    o.vflip = g.get_vflip();
    if g.get_crop() {
        o.crop = Some(Crop { x: u(&g.get_cx()), y: u(&g.get_cy()), w: u(&g.get_cw()), h: u(&g.get_ch()) });
    }
    if g.get_bg() {
        o.bg = g.get_bg_color().to_string();
    }
    o.keep_exif = g.get_exif();
    o.dpi = u(&g.get_dpi());
    o
}

pub fn ctx(log: &str) -> Ctx {
    Ctx { hw: with(|s| s.caps.enc.clone()), font: mm_engines::bins::font(), log: log.into(), hw_decode: flag("hw_decode", true) }
}

fn quote(a: &str) -> String {
    if a.is_empty() || a.contains(' ') || a.contains('"') {
        format!("\"{}\"", a.replace('"', "\\\""))
    } else {
        a.to_string()
    }
}

pub fn show_args(steps: &[Vec<String>]) -> String {
    steps.iter().map(|s| format!("ffmpeg {}", s.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join("\n\n")
}

/// Estimate for the first file with this spec.
pub fn estimate(c: &Conv, e: &Entry) -> Est {
    let mut out = Est::default();
    let Some(p) = &e.probe else {
        out.err = ss(if e.err.is_empty() { "Reading the file…" } else { &e.err });
        return out;
    };
    let inp = st::disp(&e.path);
    match plan::plan(c, p, &inp, "output", &ctx("pass")) {
        Err(err) => out.err = ss(err.to_string()),
        Ok(pl) => {
            let px = pl.dims.map(|d| d.0 as u64 * d.1 as u64).unwrap_or(0);
            let hist = st::db(|d| d.speed(&pl.venc, px));
            let es = est::estimate(&pl, p, hist);
            out.size = ss(if es.bytes > 0 { format!("{}{}", if es.firm { "" } else { "~" }, size::bytes(es.bytes)) } else { String::new() });
            out.time = ss(if pl.remux { "Seconds".into() } else if es.secs > 0.0 { format!("~{}", size::hms(es.secs.max(1.0))) } else { String::new() });
            out.dims = ss(match pl.dims {
                Some((w, h)) if !pl.venc.is_empty() => format!("{w}×{h}"),
                _ => fmt::get(&c.fmt).map(|f| f.label.to_string()).unwrap_or_default(),
            });
            out.audio = ss(&es.audio);
            out.ratio = ss(if es.ratio > 0.0 { format!("{:.0}%", es.ratio * 100.0) } else { String::new() });
            out.remux = pl.remux;
            out.firm = es.firm;
            out.src_size = ss(size::bytes(p.size()));
            if !pl.vcopy && !pl.venc.is_empty() && pl.venc != "gif" && pl.dur > 0.0 {
                let vk = (es.bytes as f64 * 8.0 / pl.dur / 1000.0 - pl.akbps).max(0.0);
                let fps = p.video().and_then(|v| v.fps()).unwrap_or(30.0);
                let (w, h) = pl.dims.unwrap_or((1920, 1080));
                if !matches!(pl.venc.as_str(), "prores_ks" | "dnxhd" | "ffv1") {
                    let g = size::grade(size::bpp(vk, w, h, fps), &pl.venc);
                    out.grade = ss(match g {
                        size::Grade::Poor => "VERY LOW QUALITY",
                        size::Grade::Low => "LOW QUALITY",
                        size::Grade::Fair => "FAIR QUALITY",
                        size::Grade::Good => "GOOD QUALITY",
                        size::Grade::High => "NEAR SOURCE",
                    });
                    out.grade_kind = ss(match g {
                        size::Grade::Poor => "err",
                        size::Grade::Low => "warn",
                        size::Grade::Fair => "off",
                        _ => "ok",
                    });
                }
            }
            let mut notes = pl.notes.clone();
            if pl.hw_used {
                notes.push(format!("Hardware encoder: {}.", pl.venc));
            }
            out.notes = ss(notes.join(" "));
            out.args = ss(show_args(&pl.steps));
        }
    }
    out
}

/// Pick a collision-free output path for a source file.
pub fn out_path(tool: &str, src: &Path, ext: &str, beside: bool, preset: &str, res: &str, fmt_key: &str) -> Result<PathBuf, String> {
    let base = if beside { src.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| st::out_dir(tool)) } else { st::out_dir(tool) };
    let (date, time) = st::stamp();
    let org = match setting("organize", "0").as_str() {
        "1" => "date",
        "2" => "format",
        _ => "",
    };
    let dir = if beside { base } else { name::org_dir(&base, org, &date, fmt_key) };
    if !dir.exists() {
        if flag("make_dirs", true) {
            std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        } else {
            return Err(format!("The output folder {} doesn't exist.", dir.display()));
        }
    }
    let vars = name::Vars { name: name::stem(src), ext: ext.into(), fmt: fmt_key.into(), res: res.into(), preset: preset.into(), date, time };
    let stem = name::expand(&setting("name_tpl", "{name}"), &vars);
    let taken = with(|s| s.q.reserved());
    Ok(name::free(&dir, &stem, ext, &|p| taken.contains(p)))
}

fn tmp_for(out: &Path, dir: bool) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) % 1_000_000_000;
    let parent = out.parent().unwrap_or(Path::new("."));
    parent.join(format!(".~{}.{n}.{}", name::stem(out), if dir { "mmdir" } else { "mmpart" }))
}

fn base_job(tool: &str, src: &Path, out: &Path, title: String) -> Job {
    Job {
        tool: tool.into(),
        title,
        inp: st::disp(src),
        out: st::disp(out),
        in_size: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0),
        ..Default::default()
    }
}

/// A conversion job for one file.
pub fn ff_job(tool: &str, e: &Entry, c: &Conv, preset: &str, beside: bool) -> Result<Job, String> {
    let p = e.probe.as_ref().ok_or_else(|| if e.err.is_empty() { "The file is still being read.".to_string() } else { e.err.clone() })?;
    let f = fmt::get(&c.fmt).ok_or("Unknown format")?;
    let dims_guess = p.video().map(|v| (v.width.unwrap_or(0), v.height.unwrap_or(0)));
    let res = dims_guess.map(|_| {
        let d = plan::out_dims(dims_guess.unwrap(), &c.v, &c.edit.crop);
        format!("{}p", d.1.min(d.0))
    });
    let out = out_path(tool, &e.path, f.ext, beside, preset, &res.unwrap_or_default(), f.key)?;
    let tmp = tmp_for(&out, false);
    let log = format!("mm{}", std::process::id() as u64 * 1000 + (mm_store::now() % 1000) as u64);
    let cx = ctx(&log);
    let pl = plan::plan(c, p, &st::disp(&e.path), &st::disp(&tmp), &cx).map_err(|e| e.to_string())?;
    let cpu = if pl.hw_used {
        let mut c2 = c.clone();
        c2.hw = HwPref::Cpu;
        plan::plan(&c2, p, &st::disp(&e.path), &st::disp(&tmp), &Ctx { hw: vec![], ..cx.clone() }).map(|p| p.steps).unwrap_or_default()
    } else {
        vec![]
    };
    let px = pl.dims.map(|d| d.0 as u64 * d.1 as u64).unwrap_or(0);
    let es = est::estimate(&pl, p, st::db(|d| d.speed(&pl.venc, px)));
    let has_v = f.kind != Kind::Audio && !pl.venc.is_empty();
    let has_a = !pl.aenc.is_empty();
    let check = if f.key == "gif" { Check::File } else { Check::Media { v: has_v, a: has_a && f.key != "gif", dur: if c.edit.loops > 1 { 0.0 } else { pl.dur } } };
    let mut j = base_job(tool, &e.path, &out, format!("{} → {}", st::fname(&e.path), f.label));
    j.tmp = st::disp(&tmp);
    j.task = Some(Task::Ff { steps: pl.steps.clone(), cpu, dur: pl.dur, pre: vec![], post: vec![], check });
    j.notes = pl.notes.clone();
    j.hw = pl.hw_used;
    j.enc = pl.venc.clone();
    j.dims = pl.dims.map(|d| format!("{}×{}", d.0, d.1)).unwrap_or_default();
    j.preset = preset.into();
    j.out_size = es.bytes;
    Ok(j)
}

pub fn img_job(e: &Entry, o: &ImgOpts, beside: bool) -> Result<Job, String> {
    let f = fmt::get(&o.fmt).ok_or("Unknown format")?;
    let out = out_path("image", &e.path, f.ext, beside, "", "", f.key)?;
    let tmp = tmp_for(&out, false);
    let mut pre = vec![];
    let src_is_svg = fmt::ext_of(&e.path) == "svg";
    let (inp, probe) = if src_is_svg {
        // Rasterize first; the probe is made up from the SVG size.
        let w = if o.w > 0 { o.w } else { 2048 };
        pre.push(Pre::Svg { src: st::disp(&e.path), png: "svg.png".into(), w });
        let fake = mm_core::probe::parse(&format!(r#"{{"streams":[{{"index":0,"codec_type":"video","codec_name":"png","width":{w},"height":{w},"pix_fmt":"rgba","nb_frames":"1"}}],"format":{{"format_name":"png_pipe"}}}}"#)).unwrap();
        ("svg.png".to_string(), fake)
    } else {
        (st::disp(&e.path), e.probe.clone().ok_or_else(|| if e.err.is_empty() { "The image is still being read.".to_string() } else { e.err.clone() })?)
    };
    let pl = plan::plan_img(o, &probe, &inp, &st::disp(&tmp)).map_err(|e| e.to_string())?;
    let mut post = vec![];
    if o.dpi > 0 && matches!(f.key, "jpg" | "png") {
        post.push(Post::Dpi { dpi: o.dpi });
    }
    let src_ext = fmt::ext_of(&e.path);
    if o.keep_exif && f.key == "jpg" && matches!(src_ext.as_str(), "jpg" | "jpeg") {
        post.push(Post::Exif { src: st::disp(&e.path) });
    }
    let mut j = base_job("image", &e.path, &out, format!("{} → {}", st::fname(&e.path), if f.key == "igif" { "GIF" } else { f.label }));
    j.tmp = st::disp(&tmp);
    j.task = Some(Task::Ff { steps: pl.steps, cpu: vec![], dur: 0.0, pre, post, check: Check::Image });
    j.dims = pl.dims.map(|d| format!("{}×{}", d.0, d.1)).unwrap_or_default();
    j.out_size = j.in_size;
    if o.keep_exif && f.key != "jpg" {
        j.notes.push("EXIF is only carried over for JPEG to JPEG.".into());
    }
    Ok(j)
}

/// Job for an `ops::Op`. `out` is the final path (file or folder).
pub fn op_job(tool: &str, src: &Path, out: &Path, title: String, mut op: Op, tmp_marker: &str) -> Job {
    let tmp = tmp_for(out, op.dir);
    let t = st::disp(&tmp);
    for s in op.steps.iter_mut() {
        for a in s.iter_mut() {
            if a == tmp_marker {
                *a = t.clone();
            } else if a.contains(tmp_marker) {
                *a = a.replace(tmp_marker, &t);
            }
        }
    }
    let mut j = base_job(tool, src, out, title);
    j.tmp = t;
    j.out_dir = op.dir;
    j.task = Some(Task::Ff { steps: op.steps, cpu: vec![], dur: op.dur, pre: op.pre, post: vec![], check: op.check });
    j.out_size = j.in_size;
    j
}

/// Read a FileItem list's preset choices (batch) by index.
pub fn presets_for(kind: &str) -> Vec<mm_core::preset::Preset> {
    with(|s| s.presets.iter().filter(|p| kind.is_empty() || p.kind == kind).cloned().collect())
}

