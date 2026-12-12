//! Wiring for the conversion screens: Home, Video, Audio, Images, Documents and Compression.

use crate::conv::{self, *};
use crate::files::{self, bg};
use crate::st::{self, flag, post, setting, ss, with, Entry};
use crate::*;
use mm_core::fmt::{self, Kind};
use mm_core::job::{DocOp, Job, Task};
use mm_core::ops;
use mm_core::preset::Preset;
use mm_core::spec::*;
use mm_core::{name, size};
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};

pub const TMP: &str = "{TMP}";

pub use crate::tools::{editor_open, meta_open};

pub fn queue(jobs: Vec<Job>, errs: Vec<String>) {
    let n = jobs.len();
    let q = with(|s| s.q.clone());
    for j in jobs {
        q.add(j);
    }
    crate::manage::refresh_queue(true);
    if !errs.is_empty() {
        let first = errs[0].clone();
        st::toast(if n > 0 { format!("Queued {n}. {} couldn't be added: {first}", errs.len()) } else { first }, if n > 0 { "warn" } else { "err" });
    } else if n > 0 {
        st::toast(if n == 1 { "Added to the queue.".to_string() } else { format!("Added {n} jobs to the queue.") }, "ok");
    }
}

fn preset_conv(kind: &str, idx: i32) -> Option<(Preset, Conv)> {
    if idx <= 0 {
        return None;
    }
    let list = conv::presets_for(kind);
    let p = list.get(idx as usize - 1)?.clone();
    let c = p.conv.clone()?;
    Some((p, c))
}

// ---------------------------------------------------------------- Video

fn vid_lists(fmt_key: &str) {
    let ui_ = st::ui();
    let g = ui_.global::<Vid>();
    let encs = venc_opts(fmt_key);
    g.set_encs(st::strings(&encs.iter().map(|e| e.1.clone()).collect::<Vec<_>>()));
    let aencs = aenc_opts(fmt_key);
    g.set_aencs(st::strings(&aencs.iter().map(|e| e.1.clone()).collect::<Vec<_>>()));
    if g.get_enc() as usize >= encs.len() {
        g.set_enc(0);
    }
    if g.get_aenc() as usize >= aencs.len() {
        g.set_aenc(0);
    }
    vid_speeds();
}

fn vid_speeds() {
    let ui_ = st::ui();
    let g = ui_.global::<Vid>();
    let key = video_fmts().get(g.get_fmt() as usize).map(|f| f.0).unwrap_or("mp4");
    let encs = venc_opts(key);
    let ek = encs.get(g.get_enc() as usize).map(|e| e.0).unwrap_or("");
    let enc = fmt::venc(ek).map(|e| e.2).unwrap_or(fmt::get(key).map(|f| f.venc).unwrap_or(""));
    let sp = speeds(enc);
    g.set_speeds(st::strings(&sp.iter().map(|s| s.1).collect::<Vec<_>>()));
    if g.get_speed() as usize >= sp.len() {
        g.set_speed(0);
    }
}

/// Load a spec into the Video form.
pub fn vid_load(c: &Conv) {
    let ui_ = st::ui();
    let g = ui_.global::<Vid>();
    let fmts = video_fmts();
    let fi = fmts.iter().position(|f| f.0 == c.fmt).unwrap_or(0);
    g.set_fmt(fi as i32);
    vid_lists(&c.fmt);
    g.set_enc(venc_opts(&c.fmt).iter().position(|e| e.0 == c.v.enc).unwrap_or(0) as i32);
    vid_speeds();
    let target = if c.v.h > 0 { c.v.h } else { c.v.w };
    g.set_res(RES.iter().position(|r| *r == target).unwrap_or(if target > 0 { 8 } else { 0 }) as i32);
    if g.get_res() == 8 {
        g.set_cw(ss(if c.v.w > 0 { c.v.w.to_string() } else { String::new() }));
        g.set_ch(ss(if c.v.h > 0 { c.v.h.to_string() } else { String::new() }));
    }
    g.set_fps(FPS.iter().position(|f| (f - c.v.fps).abs() < 0.001).unwrap_or(0) as i32);
    match c.v.rate {
        Rate::Auto => g.set_rate(0),
        Rate::Crf { q } => {
            g.set_rate(1);
            g.set_crf(q as f32);
        }
        Rate::Kbps { kbps, cbr } => {
            g.set_rate(2);
            g.set_kbps(ss(kbps.to_string()));
            g.set_cbr(cbr);
        }
        Rate::Size { mb } => {
            g.set_rate(3);
            g.set_mb(ss(format!("{mb}")));
        }
    }
    g.set_conv(match c.mode {
        Mode::Auto => 0,
        Mode::Copy => 1,
        Mode::Encode => 2,
    });
    let key = c.fmt.as_str();
    let enc = fmt::venc(&c.v.enc).map(|e| e.2).unwrap_or(fmt::get(key).map(|f| f.venc).unwrap_or(""));
    g.set_speed(speeds(enc).iter().position(|s| s.0 == c.v.preset).unwrap_or(0) as i32);
    g.set_profile(ss(&c.v.profile));
    g.set_level(ss(&c.v.level));
    g.set_pix(ss(&c.v.pix));
    g.set_bit10(c.v.bit10);
    g.set_two_pass(c.v.two_pass);
    g.set_gop(ss(if c.v.gop > 0 { c.v.gop.to_string() } else { String::new() }));
    g.set_color(COLORS.iter().position(|x| *x == c.v.color).unwrap_or(0) as i32);
    g.set_aspect(ss(&c.v.aspect));
    g.set_deint(c.v.deint);
    g.set_tonemap(c.v.tonemap);
    g.set_faststart(c.v.faststart || c.fmt != "mp4");
    g.set_rotate([0, 90, 180, 270].iter().position(|r| *r == c.v.rotate).unwrap_or(0) as i32);
    g.set_hflip(c.v.hflip);
    g.set_vflip(c.v.vflip);
    g.set_aenc(aenc_opts(&c.fmt).iter().position(|a| a.0 == c.a.enc).unwrap_or(0) as i32);
    g.set_akbps(VKBPS.iter().position(|k| *k == c.a.kbps).unwrap_or(0) as i32);
    g.set_arate([0, 44100, 48000, 96000].iter().position(|r| *r == c.a.rate).unwrap_or(0) as i32);
    g.set_ach(CH.iter().position(|x| *x == c.a.ch).unwrap_or(0) as i32);
    g.set_all_tracks(c.a.all_tracks);
    g.set_no_audio(c.no_audio);
    g.set_strip(c.meta.strip);
    g.set_hw(match c.hw {
        HwPref::Auto => 0,
        HwPref::Speed => 1,
        HwPref::Quality => 2,
        HwPref::Cpu => 3,
        HwPref::Nvenc => 4,
        HwPref::Qsv => 5,
        HwPref::Amf => 6,
    });
    g.set_extra(ss(c.extra.join(" ")));
}

/// Spec for a file on the Video screen, starting from the chosen preset.
fn vid_spec(p: Option<&mm_core::Probe>) -> (Conv, String) {
    let ui_ = st::ui();
    let g = ui_.global::<Vid>();
    let mut c = vid_conv(p);
    let mut pname = String::new();
    if let Some((pr, base)) = preset_conv("video", g.get_preset()) {
        pname = pr.name.clone();
        if st::ui().global::<App>().get_mode() < 2 {
            // Keep the preset's encoder details that Creator mode doesn't show.
            let mut b = base.clone();
            b.fmt = c.fmt.clone();
            b.v.enc = c.v.enc.clone();
            b.v.rate = c.v.rate;
            b.v.w = c.v.w;
            b.v.h = c.v.h;
            b.v.fit = c.v.fit;
            b.v.fps = c.v.fps;
            b.v.rotate = c.v.rotate;
            b.v.hflip = c.v.hflip;
            b.v.vflip = c.v.vflip;
            b.a.enc = c.a.enc.clone();
            b.a.kbps = c.a.kbps;
            b.a.all_tracks = c.a.all_tracks;
            b.no_audio = c.no_audio;
            b.subs = c.subs.clone();
            b.meta.strip = c.meta.strip;
            b.hw = c.hw;
            c = b;
        }
    }
    (c, pname)
}

fn vid_convert() {
    let beside = st::ui().global::<Vid>().get_beside();
    let mut jobs = vec![];
    let mut errs = vec![];
    for e in files::entries("video") {
        let (c, pn) = vid_spec(e.probe.as_ref());
        match conv::ff_job("video", &e, &c, &pn, beside) {
            Ok(j) => jobs.push(j),
            Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
        }
    }
    queue(jobs, errs);
}

fn save_user_preset(name: &str, kind: &str, c: Option<Conv>, img: Option<ImgOpts>) {
    let id = format!("u{}", mm_store::now());
    let p = Preset { v: 1, id, name: name.trim().into(), group: "Yours".into(), kind: kind.into(), note: "Saved from your settings.".into(), rev: 1, conv: c, img, builtin: false };
    st::db(|d| {
        let _ = d.save_preset(&p);
    });
    crate::manage::load_presets();
    st::toast(format!("Saved preset \"{}\".", p.name), "ok");
}

// ---------------------------------------------------------------- Audio

fn aud_spec() -> (Conv, String) {
    let ui_ = st::ui();
    let g = ui_.global::<Aud>();
    let mut c = aud_conv();
    let mut pn = String::new();
    if let Some((p, base)) = preset_conv("audio", g.get_preset()) {
        pn = p.name;
        let mut b = base;
        b.fmt = c.fmt.clone();
        b.a.kbps = if c.a.kbps > 0 { c.a.kbps } else { b.a.kbps };
        b.edit = c.edit.clone();
        b.meta = c.meta.clone();
        if c.a.lufs != 0.0 {
            b.a.lufs = c.a.lufs;
        }
        c = b;
    }
    (c, pn)
}

fn aud_load(c: &Conv) {
    let ui_ = st::ui();
    let g = ui_.global::<Aud>();
    g.set_fmt(audio_fmts().iter().position(|f| f.0 == c.fmt).unwrap_or(0) as i32);
    g.set_kbps(AKBPS.iter().position(|k| *k == c.a.kbps).unwrap_or(0) as i32);
    g.set_rate(ARATE.iter().position(|k| *k == c.a.rate).unwrap_or(0) as i32);
    g.set_depth(DEPTH.iter().position(|k| *k == c.a.depth).unwrap_or(0) as i32);
    g.set_ch(CH.iter().position(|k| *k == c.a.ch).unwrap_or(0) as i32);
    g.set_norm(c.a.lufs < 0.0);
    if c.a.lufs < 0.0 {
        g.set_lufs(ss(format!("{}", c.a.lufs)));
    }
    g.set_silence(c.a.cut_silence);
}

fn aud_fmt_key() -> &'static str {
    audio_fmts().get(st::ui().global::<Aud>().get_fmt() as usize).map(|f| f.0).unwrap_or("mp3")
}

fn wave_for(path: PathBuf, set: impl Fn(slint::Image) + Send + 'static + Clone) {
    let cache = with(|s| s.cache.clone());
    bg(move || {
        let out = cache.join(format!("wave_{}.png", (st::fname(&path).len() as u64) ^ (std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0))));
        let a = ops::wave(&st::disp(&path), &st::disp(&out), 1200, 160, "white");
        if mm_engines::ff::quick(&a, &cache).is_ok() {
            post(move || {
                files::forget_image(&out);
                if let Some(img) = files::image(&out) {
                    set(img);
                }
            });
        }
    });
}

fn ffplay() -> Option<PathBuf> {
    let ff = mm_engines::bins::get().ffmpeg?;
    let p = ff.with_file_name(mm_engines::bins::exe("ffplay"));
    p.is_file().then_some(p).or_else(|| which_ffplay())
}

fn which_ffplay() -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(mm_engines::bins::exe("ffplay"))).find(|p| p.is_file()))
}

pub fn play(path: &Path, start: f64, secs: f64) -> bool {
    stop_play();
    let Some(fp) = ffplay() else {
        st::toast("Preview needs ffplay, which ships with the bundled FFmpeg. Reinstall to restore it.", "warn");
        return false;
    };
    let mut c = mm_engines::proc::cmd(&fp);
    c.args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-ss", &format!("{start:.2}")]);
    if secs > 0.0 {
        c.args(["-t", &format!("{secs:.2}")]);
    }
    c.arg(path);
    match c.spawn() {
        Ok(ch) => {
            with(|s| s.player = Some(ch));
            true
        }
        Err(_) => false,
    }
}

pub fn stop_play() {
    with(|s| {
        if let Some(mut c) = s.player.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    });
}

pub fn playing() -> bool {
    with(|s| match s.player.as_mut() {
        Some(c) => match c.try_wait() {
            Ok(Some(_)) => {
                s.player = None;
                false
            }
            _ => true,
        },
        None => false,
    })
}

// ---------------------------------------------------------------- Images

fn img_run() {
    let ui_ = st::ui();
    let g = ui_.global::<Img>();
    let beside = g.get_beside();
    let all = files::entries("image");
    let mut jobs = vec![];
    let mut errs = vec![];
    let num = |s: slint::SharedString| s.trim().parse::<f64>().unwrap_or(0.0);
    let t = |s: slint::SharedString| ops::parse_time(&s).unwrap_or(0.0);
    match g.get_tool() {
        0 => {
            let o = img_opts();
            for e in all {
                if e.kind != "image" {
                    errs.push(format!("{} is a video; use Screenshot or Video → frames.", st::fname(&e.path)));
                    continue;
                }
                match conv::img_job(&e, &o, beside) {
                    Ok(j) => jobs.push(j),
                    Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
                }
            }
            if jobs.len() == 1 {
                with(|s| s.last_out = Some((PathBuf::from(&jobs[0].inp), PathBuf::new())));
            }
        }
        1 | 3 | 4 => {
            for e in all.iter().filter(|e| e.kind == "video") {
                let Some(p) = &e.probe else { continue };
                let stem = name::stem(&e.path);
                let r = match g.get_tool() {
                    1 => {
                        let ext = if g.get_frame_fmt() == 1 { "jpg" } else { "png" };
                        conv::out_path("image", &e.path, "", beside, "", "", "frames").map(|o| o.with_file_name(format!("{stem}_frames"))).map(|o| {
                            let out = name::free(o.parent().unwrap(), &st::fname(&o), "", &|_| false);
                            let op = ops::frames(&st::disp(&e.path), TMP, num(g.get_fps()), ext, t(g.get_start()), t(g.get_end()), p.dur());
                            conv::op_job("image", &e.path, &out, format!("{} → frames", st::fname(&e.path)), op, TMP)
                        })
                    }
                    3 => {
                        let ext = if g.get_frame_fmt() == 1 { "jpg" } else { "png" };
                        conv::out_path("image", &e.path, ext, beside, "", "", ext).map(|out| {
                            let mut a = ops::shot(&st::disp(&e.path), TMP, t(g.get_at()).min((p.dur() - 0.05).max(0.0)), 0);
                            if let Some(i) = a.iter().position(|x| x == "-y") {
                                a[i] = "-n".into();
                            }
                            let op = ops::Op { steps: vec![a], pre: vec![], check: mm_core::job::Check::Image, dur: 0.0, dir: false };
                            conv::op_job("image", &e.path, &out, format!("{} → screenshot", st::fname(&e.path)), op, TMP)
                        })
                    }
                    _ => conv::out_path("image", &e.path, "jpg", beside, "", "", "jpg").map(|out| {
                        let op = ops::sheet(&st::disp(&e.path), TMP, p.dur(), num(g.get_cols()).max(1.0) as u32, num(g.get_rows()).max(1.0) as u32, (num(g.get_tw()) / num(g.get_cols()).max(1.0)).max(80.0) as u32);
                        conv::op_job("image", &e.path, &out, format!("{} → contact sheet", st::fname(&e.path)), op, TMP)
                    }),
                };
                match r {
                    Ok(j) => jobs.push(j),
                    Err(err) => errs.push(err),
                }
            }
            if jobs.is_empty() && errs.is_empty() {
                errs.push("Add a video for this tool.".into());
            }
        }
        2 => {
            let mut imgs: Vec<String> = all.iter().filter(|e| e.kind == "image").map(|e| st::disp(&e.path)).collect();
            imgs.sort();
            if imgs.is_empty() {
                errs.push("Add images to turn into a video.".into());
            } else {
                let gif = g.get_as_gif();
                let first = PathBuf::from(&imgs[0]);
                let ext = if gif { "gif" } else { "mp4" };
                match conv::out_path("image", &first, ext, beside, "", "", ext) {
                    Ok(o) => {
                        let out = name::free(o.parent().unwrap(), &format!("{}_slideshow", name::stem(&first)), ext, &|_| false);
                        let op = ops::slideshow(&imgs, TMP, num(g.get_show_fps()).max(0.05), num(g.get_tw()).max(16.0) as u32, gif);
                        jobs.push(conv::op_job("image", &first, &out, format!("{} images → {}", imgs.len(), ext.to_uppercase()), op, TMP));
                    }
                    Err(e) => errs.push(e),
                }
            }
        }
        _ => {}
    }
    queue(jobs, errs);
}

// ---------------------------------------------------------------- Documents

fn doc_run() {
    let ui_ = st::ui();
    let g = ui_.global::<Docs>();
    let beside = g.get_beside();
    let all = files::entries("doc");
    let pdfs: Vec<&Entry> = all.iter().filter(|e| fmt::ext_of(&e.path) == "pdf").collect();
    let mut jobs = vec![];
    let mut errs = vec![];
    let mk = |src: &Path, out: PathBuf, title: String, op: DocOp, dir: bool| -> Job {
        let tmp = out.parent().unwrap_or(Path::new(".")).join(format!(".~{}.{}.{}", name::stem(&out), mm_store::now(), if dir { "mmdir" } else { "mmpart" }));
        Job {
            tool: "doc".into(),
            title,
            inp: st::disp(src),
            out: st::disp(&out),
            tmp: st::disp(&tmp),
            out_dir: dir,
            task: Some(Task::Doc { op }),
            in_size: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0),
            ..Default::default()
        }
    };
    let out = |src: &Path, ext: &str, suffix: &str| -> Result<PathBuf, String> {
        let o = conv::out_path("doc", src, ext, beside, "", "", ext)?;
        if suffix.is_empty() {
            return Ok(o);
        }
        Ok(name::free(o.parent().unwrap(), &format!("{}{suffix}", name::stem(src)), ext, &|_| false))
    };
    let tool = g.get_tool();
    let need_pdf = matches!(tool, 0 | 4 | 5 | 6 | 7 | 8);
    if need_pdf && pdfs.is_empty() {
        st::toast("Add PDF files for this operation.", "warn");
        return;
    }
    match tool {
        0 => {
            for e in &pdfs {
                match out(&e.path, "", "_pages") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("{} → images", st::fname(&e.path)), DocOp::PdfToImg { src: st::disp(&e.path), fmt: if g.get_img_fmt() == 1 { "jpg".into() } else { "png".into() }, dpi: g.get_dpi().trim().parse().unwrap_or(150), pages: g.get_pages().to_string() }, true)),
                    Err(err) => errs.push(err),
                }
            }
        }
        1 => {
            let imgs: Vec<String> = all.iter().filter(|e| e.kind == "image").map(|e| st::disp(&e.path)).collect();
            if imgs.is_empty() {
                st::toast("Add images to combine into a PDF.", "warn");
                return;
            }
            let first = PathBuf::from(&imgs[0]);
            match out(&first, "pdf", if imgs.len() > 1 { "_images" } else { "" }) {
                Ok(o) => jobs.push(mk(&first, o, format!("{} images → PDF", imgs.len()), DocOp::ImgsToPdf { srcs: imgs, page: ["fit", "a4", "letter"][g.get_page().clamp(0, 2) as usize].into() }, false)),
                Err(e) => errs.push(e),
            }
        }
        2 => {
            for e in all.iter().filter(|e| matches!(fmt::ext_of(&e.path).as_str(), "txt" | "md" | "markdown")) {
                let md = fmt::ext_of(&e.path) != "txt";
                match out(&e.path, "pdf", "") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("{} → PDF", st::fname(&e.path)), DocOp::TextToPdf { src: st::disp(&e.path), md }, false)),
                    Err(err) => errs.push(err),
                }
            }
        }
        3 => {
            for e in all.iter().filter(|e| matches!(fmt::ext_of(&e.path).as_str(), "docx" | "doc" | "odt" | "rtf" | "html" | "htm")) {
                match out(&e.path, "pdf", "") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("{} → PDF", st::fname(&e.path)), DocOp::Office { src: st::disp(&e.path) }, false)),
                    Err(err) => errs.push(err),
                }
            }
        }
        4 => {
            for e in &pdfs {
                match out(&e.path, "txt", "") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("{} → text", st::fname(&e.path)), DocOp::PdfText { src: st::disp(&e.path) }, false)),
                    Err(err) => errs.push(err),
                }
            }
        }
        5 => {
            if pdfs.len() < 2 {
                st::toast("Add at least two PDFs to merge.", "warn");
                return;
            }
            match out(&pdfs[0].path, "pdf", "_merged") {
                Ok(o) => jobs.push(mk(&pdfs[0].path, o, format!("Merge {} PDFs", pdfs.len()), DocOp::Merge { srcs: pdfs.iter().map(|e| st::disp(&e.path)).collect() }, false)),
                Err(e) => errs.push(e),
            }
        }
        6 => {
            for e in &pdfs {
                match out(&e.path, "", "_split") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("Split {}", st::fname(&e.path)), DocOp::Split { src: st::disp(&e.path), every: g.get_every().trim().parse().unwrap_or(1) }, true)),
                    Err(err) => errs.push(err),
                }
            }
        }
        7 => {
            if g.get_pages().trim().is_empty() {
                st::toast("List the pages to keep, like 1-3, 5.", "warn");
                return;
            }
            for e in &pdfs {
                match out(&e.path, "pdf", "_pages") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("Pages from {}", st::fname(&e.path)), DocOp::Extract { src: st::disp(&e.path), pages: g.get_pages().to_string() }, false)),
                    Err(err) => errs.push(err),
                }
            }
        }
        8 => {
            for e in &pdfs {
                match out(&e.path, "pdf", "_compressed") {
                    Ok(o) => jobs.push(mk(&e.path, o, format!("Compress {}", st::fname(&e.path)), DocOp::Compress { src: st::disp(&e.path) }, false)),
                    Err(err) => errs.push(err),
                }
            }
        }
        _ => {}
    }
    if jobs.is_empty() && errs.is_empty() {
        errs.push("None of the files fit this operation.".into());
    }
    queue(jobs, errs);
}

// ---------------------------------------------------------------- Compression

/// The spec a compression goal resolves to for one file.
pub fn cmp_spec(e: &Entry) -> Result<(Conv, Option<ImgOpts>), String> {
    let ui_ = st::ui();
    let g = ui_.global::<Cmp>();
    let goal = g.get_goal();
    let p = e.probe.as_ref();
    let hw = match g.get_hw() {
        1 => HwPref::Speed,
        2 => HwPref::Quality,
        3 => HwPref::Cpu,
        _ => HwPref::Auto,
    };
    let src_ext = fmt::ext_of(&e.path);
    let target_mb = match goal {
        3 => Some(g.get_mb().trim().parse::<f64>().unwrap_or(25.0).max(0.1)),
        4 => Some(19.0),
        5 => Some(9.6),
        _ => None,
    };
    if e.kind == "image" {
        let keep = matches!(src_ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "avif");
        let mut o = ImgOpts { fmt: if keep { if src_ext == "jpeg" { "jpg".into() } else { src_ext.clone() } } else { "jpg".into() }, ..Default::default() };
        let w = p.and_then(|p| p.video()).and_then(|v| v.width).unwrap_or(0);
        o.quality = match goal {
            0 | 8 => 92,
            1 => 82,
            2 => 62,
            9 => (100.0 - g.get_crf() * 2.0).clamp(10.0, 100.0) as u32,
            _ => 78,
        };
        if o.fmt == "png" && goal != 0 && goal != 8 {
            o.fmt = "webp".into();
        }
        let cap = match goal {
            2 => 1920,
            4 | 5 | 6 => 2048,
            7 => 1600,
            _ => 0,
        };
        if cap > 0 && w > cap {
            o.w = cap;
        }
        if let (Some(mb), Some(pr)) = (target_mb, p) {
            // Rough: scale so pixels × ~1.5 bits fit the target.
            let px = pr.video().map(|v| v.width.unwrap_or(1) as f64 * v.height.unwrap_or(1) as f64).unwrap_or(1.0);
            let budget_px = mb * 1024.0 * 1024.0 * 8.0 / 1.6;
            if px > budget_px {
                o.w = (w as f64 * (budget_px / px).sqrt()) as u32;
            }
        }
        return Ok((Conv::default(), Some(o)));
    }
    if e.kind == "audio" {
        let dur = p.map(|p| p.dur()).unwrap_or(0.0);
        let mut c = Conv::new("m4a");
        c.a.enc = "aac".into();
        c.a.kbps = match goal {
            0 => 256,
            1 => 160,
            2 => 96,
            8 => {
                c = Conv::new("flac");
                0
            }
            9 => (320.0 - g.get_crf() * 6.0).clamp(48.0, 320.0) as u32,
            _ => 128,
        };
        if goal == 2 {
            c = Conv::new("opus");
            c.a.kbps = 64;
        }
        if let Some(mb) = target_mb {
            if dur <= 0.0 {
                return Err("The length is unknown, so a target size can't be used.".into());
            }
            let k = (mb * 1024.0 * 1024.0 * 8.0 * 0.98 / dur / 1000.0).floor();
            if k < 24.0 {
                return Err(format!("{mb} MB is too small for {} of audio.", size::hms(dur)));
            }
            c = Conv::new("m4a");
            c.a.enc = "aac".into();
            c.a.kbps = (k as u32).min(320);
        }
        return Ok((c, None));
    }
    let mut c = Conv::new(if goal == 8 { "mkv" } else if src_ext == "webm" && goal == 7 { "webm" } else { "mp4" });
    c.mode = Mode::Encode;
    c.hw = hw;
    c.v.faststart = true;
    let short = |c: &mut Conv, t: u32| {
        let portrait = p.and_then(|p| p.video()).map(|s| s.height.unwrap_or(0) > s.width.unwrap_or(0)).unwrap_or(false);
        if portrait {
            c.v.w = t
        } else {
            c.v.h = t
        }
        c.v.fit = true;
    };
    match goal {
        0 => {
            c.v.enc = "h264".into();
            c.v.rate = Rate::Crf { q: 18 };
            c.v.preset = "slow".into();
            c.a.kbps = 256;
        }
        1 => {
            c.v.enc = "h264".into();
            c.v.rate = Rate::Crf { q: 23 };
            c.a.kbps = 160;
        }
        2 => {
            c.v.enc = "hevc".into();
            c.v.rate = Rate::Crf { q: 30 };
            short(&mut c, 720);
            c.a.kbps = 96;
        }
        6 => {
            c.v.enc = "h264".into();
            c.v.rate = Rate::Crf { q: 21 };
            c.v.profile = "high".into();
            short(&mut c, 1080);
            c.a.kbps = 160;
        }
        7 => {
            c.v.enc = if c.fmt == "webm" { "vp9".into() } else { "h264".into() };
            c.v.rate = Rate::Crf { q: if c.fmt == "webm" { 34 } else { 25 } };
            short(&mut c, 720);
            c.a.kbps = 128;
        }
        8 => {
            c.v.enc = "hevc".into();
            c.v.rate = Rate::Crf { q: 18 };
            c.v.bit10 = true;
            c.v.preset = "slow".into();
            c.a.all_tracks = true;
        }
        9 => {
            c.v.enc = ["h264", "hevc", "av1"][g.get_codec().clamp(0, 2) as usize].into();
            c.v.rate = Rate::Crf { q: g.get_crf().round() as u32 };
        }
        _ => {}
    }
    if let Some(mb) = target_mb {
        c.v.enc = "h264".into();
        c.v.rate = Rate::Size { mb };
        c.a.kbps = if mb < 15.0 { 96 } else { 128 };
        c.hw = HwPref::Cpu;
        if g.get_downscale() {
            if let Some(pr) = p {
                if let (Some(v), Ok(t)) = (pr.video(), size::target(mb, pr.dur(), c.a.kbps as f64)) {
                    let (w, h) = (v.width.unwrap_or(0), v.height.unwrap_or(0));
                    let (lw, sh) = (w.max(h), w.min(h));
                    if let Some(nh) = size::auto_height(t.vkbps as f64, lw, sh, v.fps().unwrap_or(30.0), "libx264") {
                        short(&mut c, nh);
                    }
                }
            }
        }
    }
    Ok((c, None))
}

fn cmp_run() {
    let beside = st::ui().global::<Cmp>().get_beside();
    let mut jobs = vec![];
    let mut errs = vec![];
    for e in files::entries("compress") {
        let r = cmp_spec(&e).and_then(|(c, img)| match img {
            Some(o) => conv::img_job(&e, &o, beside),
            None => conv::ff_job("compress", &e, &c, "", beside),
        });
        match r {
            Ok(mut j) => {
                j.tool = "compress".into();
                jobs.push(j)
            }
            Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
        }
    }
    queue(jobs, errs);
}

// ---------------------------------------------------------------- Home

fn home_fmts() -> Vec<(&'static str, String, Kind)> {
    let mut v: Vec<(&str, String, Kind)> = fmt::of_kind(Kind::Video).map(|f| (f.key, format!("{} · video", f.label), Kind::Video)).collect();
    v.extend(fmt::of_kind(Kind::Audio).map(|f| (f.key, format!("{} · audio", f.label), Kind::Audio)));
    v.extend(fmt::of_kind(Kind::Image).map(|f| (f.key, format!("{} · image", if f.key == "igif" { "GIF" } else { f.label }), Kind::Image)));
    v
}

fn home_convert() {
    let fm = home_fmts();
    let Some((key, label, kind)) = fm.get(st::ui().global::<Home>().get_fmt() as usize).cloned() else { return };
    let mut jobs = vec![];
    let mut errs = vec![];
    for e in files::entries("home") {
        let r = match (e.kind.as_str(), kind) {
            ("image", Kind::Image) => conv::img_job(&e, &ImgOpts { fmt: key.into(), ..Default::default() }, false),
            ("image", _) => Err(format!("images can't become {label}")),
            (_, Kind::Image) => Err("pick an image format only for images (use Images › Screenshot for video)".into()),
            ("audio", Kind::Video) if key != "gif" => Err("audio-only files need an audio format".into()),
            _ => {
                let mut c = Conv::new(key);
                c.hw = default_hw();
                c.meta.strip = flag("strip_default", false);
                conv::ff_job("video", &e, &c, "", false)
            }
        };
        match r {
            Ok(j) => jobs.push(j),
            Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
        }
    }
    if !jobs.is_empty() {
        files::clear("home");
    }
    queue(jobs, errs);
}

pub fn use_preset(id: &str) {
    let Some(p) = with(|s| s.presets.iter().find(|p| p.id == id).cloned()) else { return };
    let home = files::entries("home");
    let targets: Vec<Entry> = home.into_iter().filter(|e| match p.kind.as_str() {
        "image" => e.kind == "image",
        "audio" => e.kind == "audio" || e.kind == "video",
        _ => e.kind == "video",
    }).collect();
    if targets.is_empty() {
        // No files on Home: open the matching screen with the preset applied.
        apply_preset_to_screen(&p);
        return;
    }
    let mut jobs = vec![];
    let mut errs = vec![];
    for e in &targets {
        let r = match (&p.conv, &p.img) {
            (Some(c), _) => conv::ff_job(if p.kind == "audio" { "audio" } else { "video" }, e, c, &p.name, false),
            (_, Some(o)) => conv::img_job(e, o, false),
            _ => Err("empty preset".into()),
        };
        match r {
            Ok(j) => jobs.push(j),
            Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
        }
    }
    for e in &targets {
        with(|s| {
            if let Some(v) = s.files.get_mut("home") {
                v.retain(|x| x.path != e.path);
            }
        });
    }
    files::refresh("home");
    queue(jobs, errs);
}

pub fn apply_preset_to_screen(p: &Preset) {
    let u = st::ui();
    match (p.kind.as_str(), &p.conv, &p.img) {
        ("audio", Some(c), _) => {
            let i = conv::presets_for("audio").iter().position(|x| x.id == p.id).map(|i| i + 1).unwrap_or(0);
            u.global::<Aud>().set_preset(i as i32);
            aud_load(c);
            crate::nav("audio");
        }
        ("image", _, Some(o)) => {
            let g = u.global::<Img>();
            g.set_tool(0);
            g.set_fmt(image_fmts().iter().position(|f| f.0 == o.fmt).unwrap_or(0) as i32);
            if o.quality > 0 {
                g.set_quality(o.quality as f32);
            }
            if o.w > 0 {
                g.set_size_mode(1);
                g.set_w(ss(o.w.to_string()));
            }
            crate::nav("images");
        }
        (_, Some(c), _) => {
            let i = conv::presets_for("video").iter().position(|x| x.id == p.id).map(|i| i + 1).unwrap_or(0);
            u.global::<Vid>().set_preset(i as i32);
            if u.global::<App>().get_mode() == 0 {
                u.global::<App>().set_mode(1);
            }
            vid_load(c);
            crate::nav("video");
        }
        _ => {}
    }
    st::toast(format!("Applied \"{}\".", p.name), "ok");
}

// ---------------------------------------------------------------- Shared hooks

/// Called after a tool's file list changes.
pub fn files_changed(tool: &str) {
    with(|s| {
        s.est_key.remove(tool);
    });
    let u = st::ui();
    match tool {
        "video" => {
            let hdr = files::current("video").and_then(|e| e.probe).and_then(|p| p.video().and_then(|v| v.hdr())).is_some();
            u.global::<Vid>().set_has_hdr(hdr);
        }
        "audio" => {
            let g = u.global::<Aud>();
            match files::current("audio") {
                Some(e) => {
                    g.set_dur(ss(e.probe.as_ref().map(|p| format!("{} · {}", st::fname(&e.path), size::hms(p.dur()))).unwrap_or_default()));
                    let tracks: Vec<Opt> = e
                        .probe
                        .as_ref()
                        .map(|p| {
                            p.audios()
                                .iter()
                                .enumerate()
                                .map(|(i, a)| Opt {
                                    label: ss(format!("Track {} · {}", i + 1, files::codec_name(&a.codec_name))),
                                    sub: ss(format!("{} {} {}", a.lang(), a.title(), a.channels.map(|c| format!("· {c} ch")).unwrap_or_default()).trim()),
                                    size: ss(""),
                                    val: ss(a.index.to_string()),
                                    on: false,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    g.set_tracks(st::model(tracks));
                    if e.probe.as_ref().and_then(|p| p.audio()).is_some() {
                        let w = st::ui().as_weak();
                        wave_for(e.path.clone(), move |img| {
                            if let Some(u) = w.upgrade() {
                                u.global::<Aud>().set_wave(img);
                                u.global::<Aud>().set_has_wave(true);
                            }
                        });
                    } else {
                        g.set_has_wave(false);
                    }
                }
                None => {
                    g.set_has_wave(false);
                    g.set_tracks(st::model(vec![]));
                    g.set_dur(ss(""));
                }
            }
        }
        "image" => {
            let info = files::current("image").and_then(|e| e.probe).and_then(|p| p.video().map(|v| format!("Selected image is {}×{} px.", v.width.unwrap_or(0), v.height.unwrap_or(0)))).unwrap_or_default();
            u.global::<Img>().set_info(ss(info));
        }
        _ => {}
    }
}

/// Periodic estimate refresh for the visible screen.
pub fn tick() {
    let u = st::ui();
    let page = u.global::<App>().get_page().to_string();
    match page.as_str() {
        "video" => {
            let Some(e) = files::current("video") else {
                u.global::<Vid>().set_est(Est::default());
                return;
            };
            let (c, _) = vid_spec(e.probe.as_ref());
            let key = format!("{:?}{}{}", c, e.path.display(), e.probe.is_some());
            if with(|s| s.est_key.get("video") == Some(&key)) {
                return;
            }
            with(|s| s.est_key.insert("video".into(), key));
            u.global::<Vid>().set_est(conv::estimate(&c, &e));
        }
        "audio" => {
            let g = u.global::<Aud>();
            g.set_playing(playing());
            let Some(e) = files::current("audio") else {
                g.set_est(Est::default());
                return;
            };
            let (c, _) = aud_spec();
            let key = format!("{:?}{}{}", c, e.path.display(), e.probe.is_some());
            if with(|s| s.est_key.get("audio") == Some(&key)) {
                return;
            }
            with(|s| s.est_key.insert("audio".into(), key));
            let src_lossy = e.probe.as_ref().and_then(|p| p.audio()).map(|a| !fmt::lossless_audio(&a.codec_name)).unwrap_or(false);
            let out_lossless = matches!(aud_fmt_key(), "wav" | "flac" | "aiff" | "alac");
            g.set_lossy_src(src_lossy);
            g.set_lossless_out(out_lossless);
            g.set_est(conv::estimate(&c, &e));
        }
        "compress" => {
            let g = u.global::<Cmp>();
            let all = files::entries("compress");
            let Some(e) = files::current("compress") else {
                g.set_orig(ss(""));
                g.set_est_size(ss(""));
                g.set_pct(ss(""));
                g.set_grade(ss(""));
                g.set_time(ss(""));
                g.set_warn(ss(""));
                return;
            };
            let key = format!("{}{}{}{}{}{}{}", g.get_goal(), g.get_mb(), g.get_codec(), g.get_crf(), g.get_downscale(), e.path.display(), all.len());
            if with(|s| s.est_key.get("compress") == Some(&key)) && e.probe.is_some() {
                return;
            }
            with(|s| s.est_key.insert("compress".into(), key));
            let orig: u64 = all.iter().filter_map(|e| std::fs::metadata(&e.path).ok()).map(|m| m.len()).sum();
            g.set_orig(ss(size::bytes(orig)));
            g.set_warn(ss(""));
            g.set_grade(ss(""));
            match cmp_spec(&e) {
                Err(err) => {
                    g.set_warn(ss(err));
                    g.set_est_size(ss(""));
                    g.set_pct(ss(""));
                }
                Ok((_, Some(_))) => {
                    g.set_est_size(ss("Varies"));
                    g.set_pct(ss(""));
                    g.set_time(ss("Seconds"));
                    g.set_est(Est::default());
                }
                Ok((c, None)) => {
                    let est = conv::estimate(&c, &e);
                    let src = e.probe.as_ref().map(|p| p.size()).unwrap_or(0) as f64;
                    let est_bytes = parse_size(&est.size);
                    g.set_est_size(est.size.clone());
                    g.set_time(est.time.clone());
                    if src > 0.0 && est_bytes > 0.0 {
                        let saving = (1.0 - est_bytes / src) * 100.0;
                        g.set_pct(ss(if saving >= 0.0 { format!("{saving:.0}%") } else { format!("+{:.0}%", -saving) }));
                        if saving < 0.0 {
                            g.set_warn(ss("This goal would make the file larger than it already is. Try Balanced or Smallest file, or keep the original."));
                        }
                    } else {
                        g.set_pct(ss(""));
                    }
                    g.set_grade(est.grade.clone());
                    g.set_grade_kind(est.grade_kind.clone());
                    if est.grade.as_str() == "VERY LOW QUALITY" {
                        g.set_warn(ss("At this size the picture will be visibly degraded. Choose a larger target or allow a lower resolution."));
                    }
                    if !est.err.is_empty() {
                        g.set_warn(est.err.clone());
                    }
                    g.set_est(est);
                }
            }
        }
        _ => {}
    }
}

fn parse_size(s: &str) -> f64 {
    let s = s.trim_start_matches('~');
    let mut it = s.split_whitespace();
    let n: f64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    match it.next() {
        Some("GB") => n * 1024.0 * 1024.0 * 1024.0,
        Some("MB") => n * 1024.0 * 1024.0,
        Some("KB") => n * 1024.0,
        _ => n,
    }
}

pub fn set_dirs() {
    let u = st::ui();
    u.global::<Vid>().set_dir(ss(st::disp(&st::out_dir("video"))));
    u.global::<Aud>().set_dir(ss(st::disp(&st::out_dir("audio"))));
    u.global::<Img>().set_dir(ss(st::disp(&st::out_dir("image"))));
    u.global::<Docs>().set_dir(ss(st::disp(&st::out_dir("doc"))));
    u.global::<Cmp>().set_dir(ss(st::disp(&st::out_dir("compress"))));
    u.global::<Dl>().set_dir(ss(st::disp(&st::out_dir("download"))));
    u.global::<Bt>().set_dir(ss(st::disp(&st::out_dir("batch"))));
    u.global::<Home>().set_dir(ss(st::disp(&st::out_dir("video"))));
    u.global::<Ed>().set_dir(ss(st::disp(&st::out_dir("editor"))));
}

pub fn setup() {
    let u = st::ui();
    // Video
    let vg = u.global::<Vid>();
    vg.set_fmts(st::strings(&video_fmts().iter().map(|f| f.1.clone()).collect::<Vec<_>>()));
    vid_lists("mp4");
    vg.set_strip(flag("strip_default", false));
    vg.set_hw(setting("hw", "0").parse().unwrap_or(0));
    vg.on_fmt_changed(|i| {
        let key = video_fmts().get(i as usize).map(|f| f.0).unwrap_or("mp4");
        let ui_ = st::ui();
    let g = ui_.global::<Vid>();
        g.set_enc(0);
        g.set_aenc(0);
        vid_lists(key);
    });
    vg.on_enc_changed(|_| vid_speeds());
    vg.on_convert(vid_convert);
    vg.on_pick_sub(|| {
        if let Some(p) = rfd::FileDialog::new().add_filter("Subtitles", &["srt", "ass", "ssa", "vtt"]).pick_file() {
            st::ui().global::<Vid>().set_sub_file(ss(st::disp(&p)));
        }
    });
    vg.on_apply_preset(|i| {
        if let Some((_, c)) = preset_conv("video", i) {
            vid_load(&c);
        }
    });
    vg.on_save_preset(|n| {
        let (c, _) = vid_spec(files::current("video").and_then(|e| e.probe).as_ref());
        let kind = if fmt::get(&c.fmt).map(|f| f.kind == Kind::Audio).unwrap_or(false) { "audio" } else { "video" };
        save_user_preset(&n, kind, Some(c), None);
    });
    // Audio
    let ag = u.global::<Aud>();
    ag.set_fmts(st::strings(&audio_fmts().iter().map(|f| f.1.clone()).collect::<Vec<_>>()));
    ag.set_strip(flag("strip_default", false));
    ag.on_convert(|| {
        let beside = st::ui().global::<Aud>().get_beside();
        let (c, pn) = aud_spec();
        let mut jobs = vec![];
        let mut errs = vec![];
        for e in files::entries("audio") {
            match conv::ff_job("audio", &e, &c, &pn, beside) {
                Ok(j) => jobs.push(j),
                Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
            }
        }
        queue(jobs, errs);
    });
    ag.on_merge(|| {
        let all = files::entries("audio");
        let probes: Vec<mm_core::Probe> = all.iter().filter_map(|e| e.probe.clone()).collect();
        if probes.len() != all.len() || all.len() < 2 {
            st::toast("Add at least two readable files to merge.", "warn");
            return;
        }
        let key = aud_fmt_key();
        let f = fmt::get(key).unwrap();
        let beside = st::ui().global::<Aud>().get_beside();
        let r = conv::out_path("audio", &all[0].path, f.ext, beside, "", "", key).map(|o| name::free(o.parent().unwrap(), &format!("{}_merged", name::stem(&all[0].path)), f.ext, &|_| false));
        match r {
            Ok(out) => {
                let op = ops::merge(&all.iter().map(|e| st::disp(&e.path)).collect::<Vec<_>>(), &probes, TMP, f.mux, false, true);
                queue(vec![conv::op_job("audio", &all[0].path, &out, format!("Merge {} files → {}", all.len(), f.label), op, TMP)], vec![]);
            }
            Err(e) => st::toast(e, "err"),
        }
    });
    ag.on_split(|| {
        let ui_ = st::ui();
    let g = ui_.global::<Aud>();
        let times = ops::times(&g.get_split_at());
        if times.is_empty() {
            st::toast("Enter split times like 1:30, 3:00.", "warn");
            return;
        }
        let mut jobs = vec![];
        let mut errs = vec![];
        for e in files::entries("audio") {
            let Some(p) = &e.probe else { continue };
            let Some(a) = p.audio() else { continue };
            let (ext, mux) = ops::track_ext(&a.codec_name);
            match conv::out_path("audio", &e.path, "", g.get_beside(), "", "", "parts") {
                Ok(o) => {
                    let out = name::free(o.parent().unwrap(), &format!("{}_parts", name::stem(&e.path)), "", &|_| false);
                    let op = ops::split_audio(&st::disp(&e.path), TMP, &name::stem(&e.path), ext, mux, &times, p.dur());
                    jobs.push(conv::op_job("audio", &e.path, &out, format!("Split {}", st::fname(&e.path)), op, TMP));
                }
                Err(err) => errs.push(err),
            }
        }
        queue(jobs, errs);
    });
    ag.on_extract(|i| {
        let Some(e) = files::current("audio") else { return };
        let Some(p) = &e.probe else { return };
        let Some(a) = p.audios().get(i as usize).map(|a| (*a).clone()) else { return };
        let (ext, mux) = ops::track_ext(&a.codec_name);
        match conv::out_path("audio", &e.path, ext, st::ui().global::<Aud>().get_beside(), "", "", ext) {
            Ok(o) => {
                let out = name::free(o.parent().unwrap(), &format!("{}_track{}", name::stem(&e.path), i + 1), ext, &|_| false);
                let op = ops::track(&st::disp(&e.path), TMP, a.index, mux, p.dur());
                queue(vec![conv::op_job("audio", &e.path, &out, format!("Track {} of {}", i + 1, st::fname(&e.path)), op, TMP)], vec![]);
            }
            Err(e) => st::toast(e, "err"),
        }
    });
    ag.on_pick_art(|| {
        if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["jpg", "jpeg", "png", "webp"]).pick_file() {
            st::ui().global::<Aud>().set_art(ss(st::disp(&p)));
        }
    });
    ag.on_play(|| {
        if let Some(e) = files::current("audio") {
            let start = ops::parse_time(&st::ui().global::<Aud>().get_start()).unwrap_or(0.0);
            if play(&e.path, start, 0.0) {
                st::ui().global::<Aud>().set_playing(true);
            }
        }
    });
    ag.on_stop(|| {
        stop_play();
        st::ui().global::<Aud>().set_playing(false);
    });
    ag.on_apply_preset(|i| {
        if let Some((_, c)) = preset_conv("audio", i) {
            aud_load(&c);
        }
    });
    // Images
    let ig = u.global::<Img>();
    ig.set_fmts(st::strings(&image_fmts().iter().map(|f| f.1.clone()).collect::<Vec<_>>()));
    ig.on_run(img_run);
    ig.on_close_cmp(|| st::ui().global::<Img>().set_cmp(false));
    // Documents
    let dg = u.global::<Docs>();
    let (pdfium, office) = mm_engines::doc::engines();
    dg.set_pdfium(pdfium);
    dg.set_office(office);
    dg.on_run(doc_run);
    // Compression
    u.global::<Cmp>().on_run(cmp_run);
    // Home
    let hg = u.global::<Home>();
    hg.set_fmts(st::strings(&home_fmts().iter().map(|f| f.1.clone()).collect::<Vec<_>>()));
    hg.on_convert(home_convert);
    hg.on_clear(|| files::clear("home"));
    hg.on_go_url(|| {
        let u = st::ui();
        let url = u.global::<Home>().get_url();
        if url.trim().is_empty() {
            return;
        }
        u.global::<Dl>().set_url(url);
        u.global::<Home>().set_url(ss(""));
        crate::nav("download");
        crate::tools::dl_analyze();
    });
    hg.on_paste_url(|| {
        if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            st::ui().global::<Home>().set_url(ss(t.trim()));
        }
    });
    hg.on_use_preset(|id| use_preset(&id));
    set_dirs();
    refresh_preset_lists();
}

pub fn refresh_preset_lists() {
    let u = st::ui();
    let names = |kind: &str| {
        let mut v = vec!["None".to_string()];
        v.extend(conv::presets_for(kind).iter().map(|p| p.name.clone()));
        st::strings(&v)
    };
    u.global::<Vid>().set_presets(names("video"));
    u.global::<Aud>().set_presets(names("audio"));
}

/// Show the before/after comparison for a finished single-image conversion.
pub fn image_done(j: &Job) {
    let want = with(|s| s.last_out.as_ref().map(|(src, _)| src == &PathBuf::from(&j.inp)).unwrap_or(false));
    if !want {
        return;
    }
    let u = st::ui();
    let g = u.global::<Img>();
    let src = PathBuf::from(&j.inp);
    let out = PathBuf::from(&j.out);
    let before = if fmt::ext_of(&src) == "svg" { None } else { slint::Image::load_from_path(&src).ok() };
    let preview = |p: &Path| -> Option<slint::Image> {
        slint::Image::load_from_path(p).ok().or_else(|| {
            let cache = with(|s| s.cache.clone());
            let png = cache.join(format!("cmp_{}.png", mm_store::now()));
            let a = ops::shot(&st::disp(p), &st::disp(&png), 0.0, 0);
            mm_engines::ff::quick(&a, &cache).ok()?;
            slint::Image::load_from_path(&png).ok()
        })
    };
    let before = before.or_else(|| preview(&src));
    let after = preview(&out);
    if let (Some(b), Some(a)) = (before, after) {
        let bs = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        let as_ = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        g.set_before(b);
        g.set_after(a);
        g.set_before_info(ss(format!("{} · {}", fmt::ext_of(&src).to_uppercase(), size::bytes(bs))));
        g.set_after_info(ss(format!("{} · {}", fmt::ext_of(&out).to_uppercase(), size::bytes(as_))));
        g.set_split(0.5);
        g.set_cmp(true);
    }
    with(|s| s.last_out = None);
}

#[allow(dead_code)]
fn _m<T: Clone + 'static>(m: &slint::ModelRc<T>) -> usize {
    m.row_count()
}
