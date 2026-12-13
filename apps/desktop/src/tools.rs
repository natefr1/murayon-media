//! Downloader, Media Editor and Metadata Studio.

use crate::conv;
use crate::files::{self, bg};
use crate::screens::{queue, TMP};
use crate::st::{self, flag, post, setting, ss, with};
use crate::*;
use mm_core::fmt::{self, Kind};
use mm_core::job::{Check, DlReq, Job, Post, Task};
use mm_core::ops;
use mm_core::spec::*;
use mm_core::{name, size};
use mm_engines::{ff, ytdlp};
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};

// ================================================================ Downloader

fn urls() -> Vec<String> {
    st::ui().global::<Dl>().get_url().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Quality choices before (or without) analysis: yt-dlp picks the closest available one.
pub fn generic_qualities() {
    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
    let mut opts = vec![Opt { label: ss("Best available"), sub: ss("Highest quality the source offers"), size: ss(""), val: ss("0"), on: true }];
    for (h, l) in [(2160, "2160p · 4K"), (1440, "1440p · 2K"), (1080, "1080p"), (720, "720p"), (480, "480p"), (360, "360p"), (240, "240p"), (144, "144p")] {
        opts.push(Opt { label: ss(l), sub: ss("or the closest below it"), size: ss(""), val: ss(h.to_string()), on: false });
    }
    g.set_qualities(st::model(opts));
    if g.get_q() < 0 || g.get_q() > 8 {
        g.set_q(0);
    }
    g.set_generic(true);
}

pub fn dl_analyze() {
    let list = urls();
    let u = st::ui();
    let g = u.global::<Dl>();
    g.set_err(ss(""));
    if list.len() > 1 {
        g.set_links(list.len() as i32);
        g.set_has_info(false);
        return;
    }
    let Some(url) = list.first().cloned() else { return };
    if let Err(e) = ytdlp::check_url(&url) {
        g.set_err(ss(e));
        return;
    }
    g.set_busy(true);
    g.set_has_info(false);
    g.set_has_thumb(false);
    g.set_url_list(url.contains("list="));
    with(|s| s.dl_info = None);
    generic_qualities();
    let seq = with(|s| {
        s.dl_seq += 1;
        s.dl_seq
    });
    let cache = with(|s| s.cache.join(format!("dl{seq}")));
    std::thread::spawn(move || {
        let r = ytdlp::analyze(&url, false);
        let url2 = url.clone();
        post(move || {
            if with(|s| s.dl_seq) != seq {
                return;
            }
            let ui_ = st::ui();
    let g = ui_.global::<Dl>();
            g.set_busy(false);
            match r {
                Err(e) => g.set_err(ss(format!("{e} You can still pick a quality and format below and press Download."))),
                Ok(info) => show_info(info),
            }
        });
        if let Some(t) = ytdlp::thumb(&url2, &cache) {
            post(move || {
                if with(|s| s.dl_seq) != seq {
                    return;
                }
                if let Some(img) = files::image(&t) {
                    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
                    g.set_thumb(img);
                    g.set_has_thumb(true);
                }
            });
        }
    });
}

fn vcodec(s: &str) -> &'static str {
    if s.starts_with("avc") || s.starts_with("h264") {
        "H.264"
    } else if s.starts_with("vp09") || s.starts_with("vp9") {
        "VP9"
    } else if s.starts_with("av01") {
        "AV1"
    } else if s.starts_with("hev") || s.starts_with("hvc") {
        "HEVC"
    } else {
        ""
    }
}

fn show_info(info: ytdlp::Info) {
    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
    g.set_title(ss(if info.title.is_empty() { "Untitled" } else { &info.title }));
    g.set_author(ss(info.author()));
    g.set_site(ss(info.site()));
    g.set_dur(ss(info.duration.map(size::hms).unwrap_or_default()));
    g.set_playlist(info.is_playlist());
    g.set_live(info.is_live.unwrap_or(false));
    g.set_count(ss(info.playlist_count.or(info.entries.as_ref().map(|e| e.len() as u64)).map(|n| format!("{n} ITEMS")).unwrap_or_default()));
    g.set_whole_list(info.is_playlist());
    let mut opts = vec![Opt { label: ss("Best available"), sub: ss("Highest quality the source offers"), size: ss(info.size_for(info.heights().first().copied().unwrap_or(0), false).map(|b| format!("~{}", size::bytes(b as u64))).unwrap_or_default()), val: ss("0"), on: true }];
    let hs = if info.is_playlist() { vec![2160, 1440, 1080, 720, 480, 360] } else { info.heights() };
    for h in hs {
        let best = info.formats.iter().filter(|f| f.has_v() && f.height == Some(h)).max_by(|a, b| a.tbr.unwrap_or(0.0).partial_cmp(&b.tbr.unwrap_or(0.0)).unwrap());
        let mut sub = vec![];
        if let Some(b) = best {
            let c = vcodec(b.vcodec.as_deref().unwrap_or(""));
            if !c.is_empty() {
                sub.push(c.to_string());
            }
            if let Some(f) = b.fps.filter(|f| *f > 31.0) {
                sub.push(format!("{} fps", f.round()));
            }
            if b.dynamic_range.as_deref().map(|d| d != "SDR").unwrap_or(false) {
                sub.push("HDR".into());
            }
        }
        if info.is_playlist() {
            sub.push("or the closest available".into());
        }
        let label = match h {
            2160 => "2160p · 4K".to_string(),
            4320 => "4320p · 8K".to_string(),
            1440 => "1440p · 2K".to_string(),
            _ => format!("{h}p"),
        };
        opts.push(Opt { label: ss(label), sub: ss(sub.join(" · ")), size: ss(info.size_for(h, false).map(|b| format!("~{}", size::bytes(b as u64))).unwrap_or_default()), val: ss(h.to_string()), on: false });
    }
    g.set_qualities(st::model(opts));
    g.set_q(0);
    g.set_generic(false);
    g.set_has_info(true);
    g.set_links(1);
    with(|s| s.dl_info = Some(info));
}

fn then_conv(i: i32) -> Option<Conv> {
    if i <= 0 {
        return None;
    }
    let mut all = conv::presets_for("video");
    all.extend(conv::presets_for("audio"));
    all.get(i as usize - 1).and_then(|p| p.conv.clone())
}

fn dl_req(playlist: bool) -> DlReq {
    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
    let audio = g.get_kind() == 1;
    let qv: u32 = g.get_qualities().row_data(g.get_q() as usize).map(|o| o.val.parse().unwrap_or(0)).unwrap_or(0);
    let browsers = ["", "edge", "chrome", "firefox", "brave", "opera", "vivaldi"];
    DlReq {
        audio,
        height: if audio { 0 } else { qv },
        fmt: if audio { ["mp3", "m4a", "aac", "opus", "flac", "wav", "best"][g.get_afmt().clamp(0, 6) as usize].into() } else { ["mp4", "mkv", "webm"][g.get_vfmt().clamp(0, 2) as usize].into() },
        akbps: [0, 128, 160, 192, 256, 320][g.get_akbps().clamp(0, 5) as usize],
        subs: g.get_subs(),
        auto_subs: g.get_auto_subs(),
        sub_langs: g.get_langs().to_string(),
        thumb: g.get_thumb_file(),
        embed_thumb: g.get_embed_thumb(),
        meta: g.get_meta(),
        chapters: g.get_chapters(),
        split_chapters: g.get_split_chapters(),
        playlist,
        tpl: setting("dl_tpl", ""),
        limit: if g.get_limit().trim().is_empty() { setting("dl_limit", "") } else { g.get_limit().to_string() },
        cookies_browser: browsers.get(setting("dl_cookies", "0").parse::<usize>().unwrap_or(0)).unwrap_or(&"").to_string(),
        then: then_conv(g.get_then()),
        fid: String::new(),
    }
}

fn dl_job(url: &str, title: &str, req: DlReq) -> Job {
    let dir = st::out_dir("download");
    let dir = match setting("organize", "0").as_str() {
        "1" => dir.join(st::stamp().0),
        _ => dir,
    };
    Job { tool: "download".into(), title: title.into(), inp: url.into(), out: st::disp(&dir), task: Some(Task::Dl { url: url.into(), req: Box::new(req) }), ..Default::default() }
}

fn dl_go() {
    let list = urls();
    if list.is_empty() {
        return;
    }
    let open: Vec<String> = with(|s| s.q.snapshot().1.into_iter().filter(|j| j.tool == "download" && j.state.open()).map(|j| j.inp).collect());
    let mut jobs = vec![];
    let mut errs = vec![];
    if list.len() > 1 {
        for u in &list {
            if open.contains(u) {
                errs.push(format!("{u} is already in the queue"));
                continue;
            }
            match ytdlp::check_url(u) {
                Ok(u) => {
                    let mut r = dl_req(false);
                    r.height = 0;
                    jobs.push(dl_job(&u, &u, r));
                }
                Err(e) => errs.push(format!("{u}: {e}")),
            }
        }
    } else {
        let u = &list[0];
        if open.contains(u) {
            st::toast("That link is already downloading.", "warn");
            return;
        }
        let info = with(|s| s.dl_info.clone());
        let ui_ = st::ui();
        let dg = ui_.global::<Dl>();
        let pl = (info.as_ref().map(|i| i.is_playlist()).unwrap_or(false) || u.contains("list=")) && dg.get_whole_list();
        if let Err(e) = ytdlp::check_url(u) {
            st::toast(e, "err");
            return;
        }
        let title = info.map(|i| i.title).filter(|t| !t.is_empty()).unwrap_or_else(|| u.clone());
        jobs.push(dl_job(u, &title, dl_req(pl)));
    }
    queue(jobs, errs);
    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
    g.set_url(ss(""));
    g.set_has_info(false);
    g.set_links(0);
    g.set_err(ss(""));
    g.set_url_list(false);
    generic_qualities();
}

pub fn dl_engine_version() {
    std::thread::spawn(|| {
        let v = ytdlp::version();
        post(move || st::ui().global::<Dl>().set_engine(ss(v)));
    });
}

pub fn dl_update(channel: String, report: bool) {
    st::toast("Updating yt-dlp…", "acc");
    std::thread::spawn(move || {
        let r = ytdlp::update(&channel);
        post(move || {
            match r {
                Ok(m) => st::toast(m, "ok"),
                Err(e) => {
                    if report {
                        st::toast(e, "err")
                    }
                }
            }
            dl_engine_version();
            crate::prefs::refresh_deps();
        });
    });
}

pub fn dl_tick() {
    let ui_ = st::ui();
    let g = ui_.global::<Dl>();
    let n = urls().len() as i32;
    if n != g.get_links() && !(n == 1 && g.get_has_info()) {
        g.set_links(if n > 1 { n } else { 0 });
    }
}

// ================================================================ Editor

fn ed_fmts(video: bool) -> Vec<(&'static str, String)> {
    if video {
        let mut v: Vec<(&str, String)> = fmt::of_kind(Kind::Video).map(|f| (f.key, f.label.to_string())).collect();
        v.extend(fmt::of_kind(Kind::Audio).map(|f| (f.key, format!("{} · audio", f.label))));
        v
    } else {
        fmt::of_kind(Kind::Audio).map(|f| (f.key, f.label.to_string())).collect()
    }
}

fn tlabel(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor();
    format!("{}:{:05.2}", m as u64, t - m * 60.0)
}

pub fn editor_open(p: PathBuf) {
    crate::nav("editor");
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    g.set_loading(true);
    g.set_name(ss(st::fname(&p)));
    bg(move || {
        let r = ff::probe(&p);
        post(move || {
            let ui_ = st::ui();
    let g = ui_.global::<Ed>();
            g.set_loading(false);
            match r {
                Err(e) => st::toast(e, "err"),
                Ok(pr) => {
                    let dur = pr.dur().max(0.04);
                    let video = pr.video().is_some() && !pr.still();
                    let fm = ed_fmts(video);
                    let src_key = fmt::get(&fmt::ext_of(&p)).map(|f| f.key).unwrap_or("mp4");
                    g.set_fmts(st::strings(&fm.iter().map(|f| f.1.clone()).collect::<Vec<_>>()));
                    g.set_fmt(fm.iter().position(|f| f.0 == src_key).unwrap_or(0) as i32);
                    g.set_has_file(true);
                    g.set_has_video(video);
                    g.set_dur(dur as f32);
                    g.set_pos(0.0);
                    g.set_start(0.0);
                    g.set_end(dur as f32);
                    g.set_has_frame(false);
                    g.set_has_wave(false);
                    let e = st::Entry { path: p.clone(), probe: Some(pr.clone()), kind: files::kind_str(&p).into(), ..Default::default() };
                    g.set_info(ss(files::info(&e)));
                    g.set_key_note(ss(if video { "Lossless cuts start at the keyframe before your start point, so the clip may begin up to a few seconds early. Turn it off for frame-accurate cuts (re-encodes)." } else { "" }));
                    let tracks: Vec<Opt> = pr.audios().iter().enumerate().map(|(i, a)| Opt { label: ss(format!("Track {} · {}", i + 1, files::codec_name(&a.codec_name))), sub: ss(format!("{} {}", a.lang(), a.title()).trim()), size: ss(""), val: ss(a.index.to_string()), on: false }).collect();
                    g.set_tracks(st::model(tracks));
                    let subs: Vec<Opt> = pr.subs().iter().map(|s| Opt { label: ss(format!("{} · {}", s.codec_name, if s.lang().is_empty() { "und".into() } else { s.lang() })), sub: ss(s.title()), size: ss(""), val: ss(s.index.to_string()), on: false }).collect();
                    g.set_sub_streams(st::model(subs));
                    let chaps: Vec<(f64, String)> = pr.chapters.iter().map(|c| (c.start_time.parse().unwrap_or(0.0), c.tags.get("title").cloned().unwrap_or_default())).collect();
                    with(|s| {
                        s.ed = st::EdSt { path: Some(p.clone()), probe: Some(pr.clone()), chaps, seq: s.ed.seq };
                    });
                    chap_model();
                    labels();
                    frame_at(0.0);
                    if pr.audio().is_some() {
                        let w = st::ui().as_weak();
                        crate::screens::stop_play();
                        let path = p.clone();
                        let cache = with(|s| s.cache.clone());
                        bg(move || {
                            let out = cache.join(format!("edwave_{}.png", mm_store::now()));
                            if ff::quick(&ops::wave(&st::disp(&path), &st::disp(&out), 1600, 120, "white"), &cache).is_ok() {
                                post(move || {
                                    if let (Some(u), Some(img)) = (w.upgrade(), files::image(&out)) {
                                        u.global::<Ed>().set_wave(img);
                                        u.global::<Ed>().set_has_wave(true);
                                    }
                                });
                            }
                        });
                    }
                }
            }
        });
    });
}

fn labels() {
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    g.set_pos_label(ss(format!("{} / {}", tlabel(g.get_pos() as f64), tlabel(g.get_dur() as f64))));
    g.set_start_label(ss(tlabel(g.get_start() as f64)));
    g.set_end_label(ss(tlabel(g.get_end() as f64)));
}

fn frame_at(t: f64) {
    let Some((path, video)) = with(|s| s.ed.path.clone().map(|p| (p, s.ed.probe.as_ref().map(|p| p.video().is_some()).unwrap_or(false)))) else { return };
    labels();
    if !video {
        return;
    }
    let seq = with(|s| {
        s.ed.seq += 1;
        s.ed.seq
    });
    let cache = with(|s| s.cache.clone());
    st::ui().global::<Ed>().set_loading(true);
    bg(move || {
        let out = cache.join(format!("frame{}.jpg", seq % 4));
        let ok = ff::quick(&ops::shot(&st::disp(&path), &st::disp(&out), t, 1280), &cache).is_ok();
        post(move || {
            if with(|s| s.ed.seq) != seq {
                return;
            }
            let ui_ = st::ui();
    let g = ui_.global::<Ed>();
            g.set_loading(false);
            if ok {
                files::forget_image(&out);
                if let Ok(img) = slint::Image::load_from_path(&out) {
                    g.set_frame(img);
                    g.set_has_frame(true);
                }
            }
        });
    });
}

fn ed_entry() -> Option<st::Entry> {
    with(|s| s.ed.path.clone().map(|p| st::Entry { path: p.clone(), probe: s.ed.probe.clone(), kind: files::kind_str(&p).into(), ..Default::default() }))
}

fn fnum(s: slint::SharedString) -> f64 {
    ops::parse_time(&s.replace(',', ".")).unwrap_or(0.0)
}

fn ed_conv(fmt_key: &str) -> Conv {
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    let mut c = Conv::new(fmt_key);
    c.hw = conv::default_hw();
    let dur = g.get_dur() as f64;
    let (s0, e0) = (g.get_start() as f64, g.get_end() as f64);
    if s0 > 0.01 {
        c.edit.start = s0;
    }
    if e0 < dur - 0.01 {
        c.edit.end = e0;
    }
    c.edit.lossless_trim = g.get_lossless();
    if g.get_crop() {
        let n = |v: slint::SharedString| v.trim().parse::<u32>().unwrap_or(0);
        c.edit.crop = Some(Crop { x: n(g.get_cx()), y: n(g.get_cy()), w: n(g.get_cw()), h: n(g.get_ch()) });
    }
    c.v.rotate = [0, 90, 180, 270][g.get_rotate().clamp(0, 3) as usize];
    c.v.hflip = g.get_hflip();
    c.v.vflip = g.get_vflip();
    let sp = g.get_speed() as f64;
    if (sp - 1.0).abs() > 0.01 {
        c.edit.speed = sp;
    }
    c.edit.loops = g.get_loops().trim().parse().unwrap_or(1);
    if g.get_text_on() && !g.get_text().trim().is_empty() {
        c.edit.text = Some(Text {
            text: g.get_text().to_string(),
            pos: ["tl", "tr", "bl", "br", "c", "bottom", "top"][g.get_text_pos().clamp(0, 6) as usize].into(),
            size: g.get_text_size().trim().parse().unwrap_or(0),
            color: g.get_text_color().to_string(),
            start: fnum(g.get_text_from()),
            end: fnum(g.get_text_to()),
        });
    }
    if g.get_mark_on() && !g.get_mark().is_empty() {
        c.edit.mark = Some(Mark { path: g.get_mark().to_string(), pos: ["tl", "tr", "bl", "br", "c"][g.get_mark_pos().clamp(0, 4) as usize].into(), scale: g.get_mark_scale() as f64 / 100.0, opacity: g.get_mark_op() as f64 / 100.0 });
    }
    c.edit.vfade_in = fnum(g.get_vfade_in());
    c.edit.vfade_out = fnum(g.get_vfade_out());
    c.a.fade_in = fnum(g.get_afade_in());
    c.a.fade_out = fnum(g.get_afade_out());
    match g.get_audio() {
        1 if !g.get_audio_file().is_empty() => c.edit.audio_from = g.get_audio_file().to_string(),
        2 => c.edit.mute = true,
        _ => {}
    }
    match g.get_subs() {
        1 if !g.get_sub_file().is_empty() => c.subs.add = vec![g.get_sub_file().to_string()],
        2 if !g.get_sub_file().is_empty() => c.subs.burn = g.get_sub_file().to_string(),
        _ => {}
    }
    c
}

fn ed_out(e: &st::Entry, ext: &str, suffix: &str) -> Result<PathBuf, String> {
    let o = conv::out_path("editor", &e.path, ext, false, "", "", ext)?;
    Ok(name::free(o.parent().unwrap(), &format!("{}{suffix}", name::stem(&e.path)), ext, &|_| false))
}

fn ed_export() {
    let Some(e) = ed_entry() else { return };
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    let video = g.get_has_video();
    let Some((key, _)) = ed_fmts(video).get(g.get_fmt() as usize).cloned() else { return };
    let c = ed_conv(key);
    match conv::ff_job("edit", &e, &c, "", false) {
        Ok(mut j) => {
            let f = fmt::get(key).unwrap();
            if let Ok(out) = ed_out(&e, f.ext, "_edit") {
                j.out = st::disp(&out);
            }
            queue(vec![j], vec![]);
        }
        Err(err) => st::toast(err, "err"),
    }
}

fn ed_gif() {
    let Some(e) = ed_entry() else { return };
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    let mut c = ed_conv("gif");
    c.gif = Gif { fps: g.get_gif_fps().trim().parse().unwrap_or(15.0), w: g.get_gif_w().trim().parse().unwrap_or(480), colors: 0, dither: true };
    match conv::ff_job("edit", &e, &c, "", false) {
        Ok(mut j) => {
            if let Ok(out) = ed_out(&e, "gif", "") {
                j.out = st::disp(&out);
            }
            queue(vec![j], vec![]);
        }
        Err(err) => st::toast(err, "err"),
    }
}

fn chap_model() {
    let rows: Vec<KV> = with(|s| s.ed.chaps.iter().map(|(t, n)| KV { k: ss(tlabel(*t)), v: ss(n) }).collect());
    st::ui().global::<Ed>().set_chapters(st::model(rows));
}

fn ed_setup() {
    let ui_ = st::ui();
    let g = ui_.global::<Ed>();
    g.on_open(|| files::pick("edit"));
    g.on_seek(|t| frame_at(t as f64));
    g.on_step(|n| {
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        let fps = with(|s| s.ed.probe.as_ref().and_then(|p| p.video()).and_then(|v| v.fps())).unwrap_or(30.0);
        let t = (g.get_pos() as f64 + n as f64 / fps).clamp(0.0, g.get_dur() as f64);
        g.set_pos(t as f32);
        frame_at(t);
    });
    g.on_mark_in(|| {
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        g.set_start(g.get_pos().min(g.get_end() - 0.04));
        labels();
    });
    g.on_mark_out(|| {
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        g.set_end(g.get_pos().max(g.get_start() + 0.04));
        labels();
    });
    g.on_reset_range(|| {
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        g.set_start(0.0);
        g.set_end(g.get_dur());
        labels();
    });
    g.on_export(ed_export);
    g.on_gif(ed_gif);
    g.on_merge(|| {
        let all = files::entries("merge");
        let probes: Vec<mm_core::Probe> = all.iter().filter_map(|e| e.probe.clone()).collect();
        if all.len() < 2 || probes.len() != all.len() {
            st::toast("Add at least two readable clips.", "warn");
            return;
        }
        let copy = st::ui().global::<Ed>().get_merge_copy();
        if copy {
            let sig = |p: &mm_core::Probe| (p.video().map(|v| (v.codec_name.clone(), v.width, v.height)), p.audio().map(|a| a.codec_name.clone()));
            if probes.iter().any(|p| sig(p) != sig(&probes[0])) {
                st::toast("These clips don't share codecs and size, so they can't be joined without re-encoding. Turn that option off.", "warn");
                return;
            }
        }
        let audio_only = probes.iter().all(|p| p.video().is_none());
        let (ext, mux) = if copy {
            let k = fmt::get(&fmt::ext_of(&all[0].path)).map(|f| (f.ext, f.mux)).unwrap_or(("mkv", "matroska"));
            (k.0, k.1)
        } else if audio_only {
            ("m4a", "ipod")
        } else {
            ("mp4", "mp4")
        };
        match ed_out(&all[0], ext, "_merged") {
            Ok(out) => {
                let op = ops::merge(&all.iter().map(|e| st::disp(&e.path)).collect::<Vec<_>>(), &probes, TMP, mux, copy, audio_only);
                queue(vec![conv::op_job("edit", &all[0].path, &out, format!("Merge {} clips", all.len()), op, TMP)], vec![]);
            }
            Err(e) => st::toast(e, "err"),
        }
    });
    g.on_split(|| {
        let Some(e) = ed_entry() else { return };
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        let times = ops::times(&g.get_split_at());
        if times.is_empty() {
            st::toast("Enter split times like 1:30, 3:00.", "warn");
            return;
        }
        let f = fmt::get(&fmt::ext_of(&e.path)).filter(|f| f.kind != Kind::Image).map(|f| (f.ext, f.mux)).unwrap_or(("mkv", "matroska"));
        let dur = e.probe.as_ref().map(|p| p.dur()).unwrap_or(0.0);
        match ed_out(&e, "", "_parts") {
            Ok(out) => {
                let op = ops::split(&st::disp(&e.path), TMP, &name::stem(&e.path), f.0, f.1, &times, g.get_split_copy(), dur);
                queue(vec![conv::op_job("edit", &e.path, &out, format!("Split {}", st::fname(&e.path)), op, TMP)], vec![]);
            }
            Err(err) => st::toast(err, "err"),
        }
    });
    g.on_frames(|| {
        let Some(e) = ed_entry() else { return };
        let ui_ = st::ui();
    let g = ui_.global::<Ed>();
        let dur = e.probe.as_ref().map(|p| p.dur()).unwrap_or(0.0);
        match ed_out(&e, "", "_frames") {
            Ok(out) => {
                let end = if (g.get_end() as f64) < dur - 0.01 { g.get_end() as f64 } else { 0.0 };
                let op = ops::frames(&st::disp(&e.path), TMP, g.get_frames_fps().trim().parse().unwrap_or(1.0), "png", g.get_start() as f64, end, dur);
                queue(vec![conv::op_job("edit", &e.path, &out, format!("Frames from {}", st::fname(&e.path)), op, TMP)], vec![]);
            }
            Err(err) => st::toast(err, "err"),
        }
    });
    g.on_extract_track(|i| {
        let Some(e) = ed_entry() else { return };
        let Some(p) = e.probe.clone() else { return };
        let Some(a) = p.audios().get(i as usize).map(|a| (*a).clone()) else { return };
        let (ext, mux) = ops::track_ext(&a.codec_name);
        match ed_out(&e, ext, &format!("_track{}", i + 1)) {
            Ok(out) => queue(vec![conv::op_job("edit", &e.path, &out, format!("Audio track {} of {}", i + 1, st::fname(&e.path)), ops::track(&st::disp(&e.path), TMP, a.index, mux, p.dur()), TMP)], vec![]),
            Err(err) => st::toast(err, "err"),
        }
    });
    g.on_extract_sub(|i| {
        let Some(e) = ed_entry() else { return };
        let Some(p) = e.probe.clone() else { return };
        let Some(s) = p.subs().get(i as usize).map(|s| (*s).clone()) else { return };
        let f = ["srt", "ass", "vtt"][st::ui().global::<Ed>().get_sub_fmt().clamp(0, 2) as usize];
        if matches!(s.codec_name.as_str(), "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle") {
            st::toast("This subtitle track is made of images and can't be converted to text without OCR.", "warn");
            return;
        }
        match ed_out(&e, f, &format!("_sub{}", i + 1)) {
            Ok(out) => {
                let mut j = conv::op_job("edit", &e.path, &out, format!("Subtitles from {}", st::fname(&e.path)), ops::sub(&st::disp(&e.path), TMP, Some(s.index), f), TMP);
                j.out_size = 0;
                queue(vec![j], vec![]);
            }
            Err(err) => st::toast(err, "err"),
        }
    });
    g.on_convert_sub(|| {
        let Some(src) = rfd::FileDialog::new().add_filter("Subtitles", &["srt", "ass", "ssa", "vtt"]).pick_file() else { return };
        let f = ["srt", "ass", "vtt"][st::ui().global::<Ed>().get_sub_fmt().clamp(0, 2) as usize];
        let dir = src.parent().unwrap_or(Path::new(".")).to_path_buf();
        let out = name::free(&dir, &name::stem(&src), f, &|_| false);
        let mut j = conv::op_job("edit", &src, &out, format!("{} → {}", st::fname(&src), f.to_uppercase()), ops::sub(&st::disp(&src), TMP, None, f), TMP);
        j.out_size = 0;
        queue(vec![j], vec![]);
    });
    g.on_pick(|what| {
        let (name, exts): (&str, &[&str]) = match what.as_str() {
            "mark" => ("Images", &["png", "jpg", "jpeg", "webp"]),
            "audio" => ("Audio", fmt::AUDIO_IN),
            _ => ("Subtitles", &["srt", "ass", "ssa", "vtt"]),
        };
        if let Some(p) = rfd::FileDialog::new().add_filter(name, exts).pick_file() {
            let ui_ = st::ui();
    let g = ui_.global::<Ed>();
            let v = ss(st::disp(&p));
            match what.as_str() {
                "mark" => g.set_mark(v),
                "audio" => g.set_audio_file(v),
                _ => g.set_sub_file(v),
            }
        }
    });
    g.on_chap_add(|| {
        let t = st::ui().global::<Ed>().get_pos() as f64;
        with(|s| {
            let n = s.ed.chaps.len() + 1;
            s.ed.chaps.push((t, format!("Chapter {n}")));
            s.ed.chaps.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        });
        chap_model();
    });
    g.on_chap_remove(|i| {
        with(|s| {
            if (i as usize) < s.ed.chaps.len() {
                s.ed.chaps.remove(i as usize);
            }
        });
        chap_model();
    });
    g.on_chap_edit(|i, t, title| {
        with(|s| {
            if let Some(c) = s.ed.chaps.get_mut(i as usize) {
                if let Some(v) = ops::parse_time(&t) {
                    c.0 = v;
                }
                c.1 = title.to_string();
            }
        });
    });
    g.on_chap_save(|| {
        let Some(e) = ed_entry() else { return };
        let dur = e.probe.as_ref().map(|p| p.dur()).unwrap_or(0.0);
        let mut chaps = with(|s| s.ed.chaps.clone());
        chaps.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let list: Vec<(f64, f64, String)> = chaps.iter().enumerate().map(|(i, (t, n))| (*t, chaps.get(i + 1).map(|c| c.0).unwrap_or(dur), n.clone())).collect();
        let f = fmt::get(&fmt::ext_of(&e.path)).map(|f| (f.ext, f.mux)).unwrap_or(("mkv", "matroska"));
        match ed_out(&e, f.0, "_chapters") {
            Ok(out) => queue(vec![conv::op_job("edit", &e.path, &out, format!("Chapters for {}", st::fname(&e.path)), ops::chapters(&st::disp(&e.path), TMP, f.1, &list, dur), TMP)], vec![]),
            Err(err) => st::toast(err, "err"),
        }
    });
    g.on_play(|| {
        let Some(p) = with(|s| s.ed.path.clone()) else { return };
        let t = st::ui().global::<Ed>().get_pos() as f64;
        crate::screens::play(&p, t, 0.0);
    });
}

// ================================================================ Metadata

fn ts(t: std::io::Result<std::time::SystemTime>) -> String {
    t.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| {
            let s = d.as_secs() as i64;
            let days = s / 86400;
            let z = days + 719468;
            let era = z.div_euclid(146097);
            let doe = z - era * 146097;
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let dd = doy - (153 * mp + 2) / 5 + 1;
            let mm = if mp < 10 { mp + 3 } else { mp - 9 };
            let yy = yoe + era * 400 + if mm <= 2 { 1 } else { 0 };
            format!("{yy:04}-{mm:02}-{dd:02} {:02}:{:02} UTC", s % 86400 / 3600, s % 3600 / 60)
        })
        .unwrap_or_else(|| "—".into())
}

pub fn meta_open(p: PathBuf) {
    crate::nav("metadata");
    bg(move || {
        let r = ff::probe(&p);
        let cache = with_cache();
        let thumb = r.as_ref().ok().and_then(|pr| if pr.art().is_some() || pr.still() { files::make_thumb(&p, pr, &cache) } else { None });
        post(move || match r {
            Err(e) => st::toast(e, "err"),
            Ok(pr) => meta_show(p, pr, thumb),
        });
    });
}

fn with_cache() -> PathBuf {
    // Called from a worker: the cache path is fixed after startup.
    crate::CACHE.get().cloned().unwrap_or_else(std::env::temp_dir)
}

fn meta_show(p: PathBuf, pr: mm_core::Probe, art: Option<PathBuf>) {
    let ui_ = st::ui();
    let g = ui_.global::<Md>();
    let md = std::fs::metadata(&p).ok();
    let mut info: Vec<(String, String)> = vec![("File name".into(), st::fname(&p)), ("Location".into(), p.parent().map(st::disp).unwrap_or_default()), ("File size".into(), md.as_ref().map(|m| format!("{} ({} bytes)", size::bytes(m.len()), m.len())).unwrap_or_default())];
    if !pr.still() {
        info.push(("Duration".into(), size::hms(pr.dur())));
    }
    info.push(("Created".into(), ts(md.as_ref().map(|m| m.created()).unwrap_or(Err(std::io::Error::other("")))).to_string()));
    info.push(("Modified".into(), ts(md.as_ref().map(|m| m.modified()).unwrap_or(Err(std::io::Error::other(""))))));
    info.push(("Container".into(), pr.format.format_long_name.clone()));
    if let Some(v) = pr.video() {
        info.push(("Video codec".into(), format!("{} {}", files::codec_name(&v.codec_name), v.profile.clone().unwrap_or_default()).trim().into()));
        info.push(("Resolution".into(), format!("{}×{}", v.width.unwrap_or(0), v.height.unwrap_or(0))));
        if !pr.still() {
            info.push(("Frame rate".into(), v.fps().map(|f| format!("{:.3} fps", f)).unwrap_or_default()));
        }
        info.push(("Pixel format".into(), v.pix_fmt.clone().unwrap_or_default()));
        info.push(("Color space".into(), [v.color_space.clone(), v.color_primaries.clone(), v.color_transfer.clone()].into_iter().flatten().collect::<Vec<_>>().join(" / ")));
        info.push(("HDR".into(), v.hdr().unwrap_or("No (SDR)").into()));
    }
    if let Some(k) = pr.kbps() {
        info.push(("Bitrate".into(), format!("{k:.0} kbps")));
    }
    if let Some(a) = pr.audio() {
        info.push(("Audio codec".into(), files::codec_name(&a.codec_name)));
        info.push(("Audio channels".into(), format!("{} {}", a.channels.unwrap_or(0), a.channel_layout.clone().unwrap_or_default())));
        info.push(("Sample rate".into(), a.rate().map(|r| format!("{r} Hz")).unwrap_or_default()));
        info.push(("Bit depth".into(), a.depth().map(|d| format!("{d}-bit")).unwrap_or_else(|| "—".into())));
    }
    info.push(("GPS".into(), pr.gps().unwrap_or_else(|| "None".into())));
    info.push(("Camera".into(), pr.camera().unwrap_or_else(|| "—".into())));
    info.push(("Embedded artwork".into(), if pr.art().is_some() { "Yes".into() } else { "No".into() }));
    info.push(("Subtitle streams".into(), pr.subs().len().to_string()));
    info.push(("Audio streams".into(), pr.audios().len().to_string()));
    for (k, v) in &pr.format.tags {
        info.push((format!("Tag · {k}"), v.chars().take(300).collect()));
    }
    g.set_info(st::model(info.into_iter().map(|(k, v)| KV { k: ss(k), v: ss(v) }).collect()));
    let streams: Vec<KV> = pr
        .streams
        .iter()
        .map(|s| {
            let kind = if s.is_art() { "Cover art" } else { match s.codec_type.as_str() { "video" => "Video", "audio" => "Audio", "subtitle" => "Subtitle", "data" => "Data", "attachment" => "Attachment", o => o } };
            let mut d = vec![files::codec_name(&s.codec_name)];
            if let (Some(w), Some(h)) = (s.width, s.height) {
                d.push(format!("{w}×{h}"));
            }
            if let Some(r) = s.rate() {
                d.push(format!("{r} Hz"));
            }
            if let Some(c) = s.channels {
                d.push(format!("{c} ch"));
            }
            if let Some(k) = s.kbps() {
                d.push(format!("{k:.0} kbps"));
            }
            if !s.lang().is_empty() {
                d.push(s.lang());
            }
            if !s.title().is_empty() {
                d.push(format!("\"{}\"", s.title()));
            }
            KV { k: ss(format!("#{} {kind}", s.index)), v: ss(d.join(" · ")) }
        })
        .collect();
    g.set_streams(st::model(streams));
    let chaps: Vec<KV> = pr.chapters.iter().map(|c| KV { k: ss(size::hms(c.start_time.parse().unwrap_or(0.0))), v: ss(c.tags.get("title").cloned().unwrap_or_default()) }).collect();
    g.set_chapters(st::model(chaps));
    let tag = |k: &[&str]| k.iter().find_map(|k| pr.tag(k).cloned()).unwrap_or_default();
    g.set_title(ss(tag(&["title"])));
    g.set_artist(ss(tag(&["artist"])));
    g.set_album(ss(tag(&["album"])));
    g.set_album_artist(ss(tag(&["album_artist", "album artist"])));
    g.set_year(ss(tag(&["date", "year"])));
    g.set_genre(ss(tag(&["genre"])));
    g.set_composer(ss(tag(&["composer"])));
    g.set_copyright(ss(tag(&["copyright"])));
    g.set_comment(ss(tag(&["comment"])));
    g.set_track(ss(tag(&["track"])));
    g.set_disc(ss(tag(&["disc"])));
    g.set_desc(ss(tag(&["description", "synopsis"])));
    g.set_new_art(ss(""));
    g.set_drop_art(false);
    g.set_privacy(false);
    g.set_replace(false);
    let ext = fmt::ext_of(&p);
    g.set_taggable(!pr.still() && matches!(ext.as_str(), "mp3" | "m4a" | "mp4" | "m4v" | "mov" | "mkv" | "mka" | "webm" | "flac" | "ogg" | "opus" | "wma" | "wmv" | "aiff"));
    match art.and_then(|a| files::image(&a)) {
        Some(i) => {
            g.set_art(i);
            g.set_has_art(true);
        }
        None => g.set_has_art(false),
    }
    g.set_name(ss(st::fname(&p)));
    g.set_has_file(true);
    with(|s| s.md = Some((p, pr)));
}

fn meta_save() {
    let Some((p, pr)) = with(|s| s.md.clone()) else { return };
    let ui_ = st::ui();
    let g = ui_.global::<Md>();
    let replace = g.get_replace();
    let ext = fmt::ext_of(&p);
    let go = move || {
        let ui_ = st::ui();
    let g = ui_.global::<Md>();
        let e = st::Entry { path: p.clone(), probe: Some(pr.clone()), kind: files::kind_str(&p).into(), ..Default::default() };
        let job = if pr.still() {
            // Images: lossless metadata removal; tags aren't edited.
            let f = fmt::get(&ext).map(|f| f.ext).unwrap_or("jpg");
            let out = match conv::out_path("metadata", &p, f, true, "", "", f) {
                Ok(o) => name::free(o.parent().unwrap(), &format!("{}_clean", name::stem(&p)), f, &|_| false),
                Err(e) => return st::toast(e, "err"),
            };
            let tmp = out.with_file_name(format!(".~{}.mmpart", name::stem(&out)));
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                return st::toast("Lossless metadata removal works on JPEG and PNG. Convert other images in the Images tool with EXIF turned off.", "warn");
            }
            // FFmpeg can't copy a JPEG byte-exact, so copy the file and strip segments directly.
            if let Err(er) = std::fs::copy(&p, &tmp) {
                return st::toast(er.to_string(), "err");
            }
            Job {
                tool: "metadata".into(),
                title: format!("Clean {}", st::fname(&p)),
                inp: st::disp(&p),
                out: st::disp(&out),
                tmp: st::disp(&tmp),
                task: Some(Task::Ff { steps: vec![], cpu: vec![], dur: 0.0, pre: vec![], post: vec![Post::Strip], check: Check::Image }),
                preset: if replace { "replace-original".into() } else { String::new() },
                ..Default::default()
            }
        } else {
            let key = fmt::get(&ext).filter(|f| f.kind != Kind::Image).map(|f| f.key).unwrap_or("mkv");
            let mut c = Conv::new(key);
            c.mode = Mode::Auto;
            c.a.all_tracks = true;
            c.meta.strip = g.get_privacy();
            c.v.faststart = true;
            let mut set = std::collections::BTreeMap::new();
            let pairs = [("title", g.get_title()), ("artist", g.get_artist()), ("album", g.get_album()), ("album_artist", g.get_album_artist()), ("date", g.get_year()), ("genre", g.get_genre()), ("composer", g.get_composer()), ("copyright", g.get_copyright()), ("comment", g.get_comment()), ("track", g.get_track()), ("disc", g.get_disc()), ("description", g.get_desc())];
            for (k, v) in pairs {
                let old = pr.tag(k).cloned().unwrap_or_default();
                if v.as_str() != old || (c.meta.strip && !v.is_empty()) {
                    set.insert(k.to_string(), v.to_string());
                }
            }
            c.meta.set = set;
            c.meta.art = g.get_new_art().to_string();
            c.meta.drop_art = g.get_drop_art();
            let mut j = match conv::ff_job("metadata", &e, &c, "", true) {
                Ok(j) => j,
                Err(er) => return st::toast(er, "err"),
            };
            if let Ok(out) = conv::out_path("metadata", &p, fmt::get(key).unwrap().ext, true, "", "", key) {
                j.out = st::disp(&name::free(out.parent().unwrap(), &format!("{}_tagged", name::stem(&p)), fmt::get(key).unwrap().ext, &|_| false));
            }
            j.title = format!("Tags for {}", st::fname(&p));
            if replace {
                j.preset = "replace-original".into();
            }
            j
        };
        queue(vec![job], vec![]);
    };
    if replace {
        st::confirm(&format!("Replace \"{}\" with the edited version? The original will be overwritten after the new file is checked.", st::fname(with(|s| s.md.as_ref().map(|m| m.0.clone())).unwrap_or_default().as_path())), "Replace original", move |ok| {
            if ok {
                go();
            }
        });
    } else {
        go();
    }
}

/// After a "replace original" job: swap the files, keeping a backup until the swap succeeds.
pub fn finish_replace(j: &Job) {
    let orig = PathBuf::from(&j.inp);
    let new = PathBuf::from(&j.out);
    if !new.is_file() {
        return;
    }
    let bak = orig.with_file_name(format!(".~{}.mmbak", st::fname(&orig)));
    let r = std::fs::rename(&orig, &bak).and_then(|_| std::fs::rename(&new, &orig).or_else(|e| {
        let _ = std::fs::rename(&bak, &orig);
        Err(e)
    }));
    match r {
        Ok(_) => {
            let _ = std::fs::remove_file(&bak);
            st::toast(format!("Updated {}.", st::fname(&orig)), "ok");
            meta_open(orig);
        }
        Err(e) => st::toast(format!("Couldn't replace the original ({e}). The edited copy was kept as {}.", st::fname(&new)), "err"),
    }
}

pub fn setup() {
    let u = st::ui();
    let d = u.global::<Dl>();
    d.set_langs(ss(setting("dl_langs", "en")));
    d.on_analyze(dl_analyze);
    generic_qualities();
    d.on_download(dl_go);
    d.on_paste(|| {
        if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            st::ui().global::<Dl>().set_url(ss(t.trim()));
            dl_analyze();
        }
    });
    d.on_import_list(|| {
        if let Some(p) = rfd::FileDialog::new().add_filter("Text", &["txt", "csv"]).pick_file() {
            match std::fs::read_to_string(&p) {
                Ok(t) => {
                    let lines: Vec<&str> = t.lines().map(|l| l.trim()).filter(|l| l.starts_with("http")).collect();
                    st::ui().global::<Dl>().set_url(ss(lines.join("\n")));
                    dl_analyze();
                }
                Err(e) => st::toast(e.to_string(), "err"),
            }
        }
    });
    d.on_update_engine(|| dl_update(if setting("ytdlp_channel", "0") == "1" { "nightly".into() } else { "stable".into() }, true));
    d.on_act(|a, id| crate::manage::job_act(&a, id as i64));
    let mut thens = vec!["Nothing".to_string()];
    thens.extend(conv::presets_for("video").iter().map(|p| format!("{} (video)", p.name)));
    thens.extend(conv::presets_for("audio").iter().map(|p| format!("{} (audio)", p.name)));
    d.set_then_opts(st::strings(&thens));
    dl_engine_version();
    ed_setup();
    let m = u.global::<Md>();
    m.on_open(|| files::pick("meta"));
    m.on_pick_art(|| {
        if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["jpg", "jpeg", "png"]).pick_file() {
            st::ui().global::<Md>().set_new_art(ss(st::disp(&p)));
        }
    });
    m.on_save(meta_save);
    let _ = flag;
}

