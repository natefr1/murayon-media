//! File lists per tool: adding, probing, thumbnails and models.

use crate::st::{self, post, ss, with, Entry};
use crate::*;
use mm_core::fmt::{self, Kind};
use mm_core::probe::Probe;
use mm_engines::ff;
use slint::{ComponentHandle, Image};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};

thread_local! {
    static IMGS: RefCell<HashMap<PathBuf, Image>> = RefCell::new(HashMap::new());
}

type Work = Box<dyn FnOnce() + Send>;
static POOL: OnceLock<Mutex<mpsc::Sender<Work>>> = OnceLock::new();

/// Small background pool for probes and thumbnails.
pub fn bg(f: impl FnOnce() + Send + 'static) {
    let tx = POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Work>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..3 {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("bg{i}"))
                .spawn(move || loop {
                    let job = rx.lock().unwrap().recv();
                    match job {
                        Ok(j) => j(),
                        Err(_) => break,
                    }
                })
                .ok();
        }
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send(Box::new(f));
}

pub fn image(p: &Path) -> Option<Image> {
    IMGS.with(|m| {
        if let Some(i) = m.borrow().get(p) {
            return Some(i.clone());
        }
        let i = Image::load_from_path(p).ok()?;
        m.borrow_mut().insert(p.to_path_buf(), i.clone());
        Some(i)
    })
}

pub fn forget_image(p: &Path) {
    IMGS.with(|m| {
        m.borrow_mut().remove(p);
    });
}

fn hash(p: &Path) -> String {
    let md = std::fs::metadata(p).ok();
    let key = format!("{}|{}|{:?}", p.display(), md.as_ref().map(|m| m.len()).unwrap_or(0), md.and_then(|m| m.modified().ok()));
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub fn kind_str(p: &Path) -> &'static str {
    match fmt::kind_of(p) {
        Some(Kind::Video) => "video",
        Some(Kind::Audio) => "audio",
        Some(Kind::Image) => "image",
        None => {
            if fmt::DOC_IN.contains(&fmt::ext_of(p).as_str()) {
                "doc"
            } else if fmt::ext_of(p) == "gif" {
                "image"
            } else {
                ""
            }
        }
    }
}

fn accepts(tool: &str, p: &Path) -> bool {
    let k = kind_str(p);
    let e = fmt::ext_of(p);
    match tool {
        "video" => k == "video" || e == "gif",
        "audio" | "merge" => k == "video" || k == "audio",
        "image" => k == "image" || k == "video",
        "doc" => k == "doc" || k == "image",
        "compress" | "home" | "batch" => matches!(k, "video" | "audio" | "image"),
        "edit" => k == "video" || k == "audio",
        "meta" => matches!(k, "video" | "audio" | "image"),
        _ => !k.is_empty(),
    }
}

pub fn walk(dir: &Path, deep: bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    items.sort();
    for p in items {
        let name = st::fname(&p);
        if name.starts_with('.') || name.starts_with(".~") {
            continue;
        }
        if p.is_dir() {
            if deep {
                walk(&p, deep, out);
            }
        } else {
            out.push(p);
        }
    }
}

pub fn info(e: &Entry) -> String {
    if e.loading {
        return "Reading…".into();
    }
    let Some(p) = &e.probe else {
        if e.kind == "doc" {
            let x = fmt::ext_of(&e.path).to_uppercase();
            return if e.pages > 0 { format!("{x} · {} page{}", e.pages, if e.pages == 1 { "" } else { "s" }) } else { x };
        }
        return String::new();
    };
    let mut parts: Vec<String> = vec![];
    if let Some(v) = p.video() {
        if let (Some(w), Some(h)) = (v.width, v.height) {
            parts.push(format!("{w}×{h}"));
        }
        parts.push(codec_name(&v.codec_name));
        if !p.still() {
            if let Some(f) = v.fps() {
                parts.push(format!("{} fps", (f * 100.0).round() / 100.0));
            }
        }
        if let Some(h) = v.hdr() {
            parts.push(h.into());
        }
    }
    if let Some(a) = p.audio() {
        if p.video().is_none() {
            parts.push(codec_name(&a.codec_name));
            if let Some(r) = a.rate() {
                parts.push(format!("{} kHz", r as f64 / 1000.0));
            }
            parts.push(match a.channels.unwrap_or(0) {
                1 => "mono".into(),
                2 => "stereo".into(),
                6 => "5.1".into(),
                8 => "7.1".into(),
                n => format!("{n} ch"),
            });
        } else if p.audios().len() > 1 {
            parts.push(format!("{} audio tracks", p.audios().len()));
        }
    }
    if !p.subs().is_empty() {
        parts.push(format!("{} subs", p.subs().len()));
    }
    let d = p.dur();
    if d > 0.05 && !p.still() {
        parts.push(mm_core::size::hms(d));
    }
    parts.join(" · ")
}

pub fn codec_name(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "hevc" => "HEVC".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "vp8" => "VP8".into(),
        "mpeg2video" => "MPEG-2".into(),
        "mpeg4" => "MPEG-4".into(),
        "prores" => "ProRes".into(),
        "dnxhd" => "DNxHD/HR".into(),
        "mjpeg" => "JPEG".into(),
        "aac" => "AAC".into(),
        "mp3" => "MP3".into(),
        "opus" => "Opus".into(),
        "vorbis" => "Vorbis".into(),
        "flac" => "FLAC".into(),
        "alac" => "ALAC".into(),
        "ac3" => "AC3".into(),
        "eac3" => "E-AC3".into(),
        c if c.starts_with("pcm_") => "PCM".into(),
        c => c.to_uppercase(),
    }
}

fn to_item(e: &Entry) -> FileItem {
    let size = std::fs::metadata(&e.path).map(|m| mm_core::size::bytes(m.len())).unwrap_or_default();
    let thumb = e.thumb.as_ref().and_then(|t| image(t));
    FileItem {
        path: ss(st::disp(&e.path)),
        name: ss(st::fname(&e.path)),
        info: ss(info(e)),
        size: ss(size),
        has_thumb: thumb.is_some(),
        thumb: thumb.unwrap_or_default(),
        kind: ss(&e.kind),
        err: ss(&e.err),
        sel: false,
        preset: e.preset,
    }
}

/// Push a tool's list to its screen.
pub fn refresh(tool: &str) {
    let (items, cur): (Vec<FileItem>, i32) = with(|s| {
        let v = s.files.get(tool).map(|v| v.iter().map(to_item).collect()).unwrap_or_default();
        (v, *s.cur.get(tool).unwrap_or(&0) as i32)
    });
    let u = st::ui();
    let m = st::model(items);
    match tool {
        "home" => u.global::<Home>().set_files(m),
        "video" => {
            u.global::<Vid>().set_files(m);
            u.global::<Vid>().set_cur(cur);
        }
        "audio" => {
            u.global::<Aud>().set_files(m);
            u.global::<Aud>().set_cur(cur);
        }
        "image" => {
            u.global::<Img>().set_files(m);
            u.global::<Img>().set_cur(cur);
        }
        "doc" => {
            u.global::<Docs>().set_files(m);
            u.global::<Docs>().set_cur(cur);
        }
        "compress" => {
            u.global::<Cmp>().set_files(m);
            u.global::<Cmp>().set_cur(cur);
        }
        "batch" => u.global::<Bt>().set_files(m),
        "merge" => u.global::<Ed>().set_clips(m),
        _ => {}
    }
    crate::screens::files_changed(tool);
}

pub fn add(tool: &str, paths: Vec<PathBuf>) {
    let deep = tool != "batch" || st::ui().global::<Bt>().get_recursive();
    let mut list = vec![];
    for p in paths {
        if p.is_dir() {
            walk(&p, deep, &mut list);
        } else {
            list.push(p);
        }
    }
    if tool == "batch" {
        let k = st::ui().global::<Bt>().get_kind();
        list.retain(|p| match k {
            1 => kind_str(p) == "video",
            2 => kind_str(p) == "audio",
            3 => kind_str(p) == "image",
            _ => true,
        });
    }
    let total = list.len();
    list.retain(|p| accepts(tool, p));
    let skipped = total - list.len();
    if tool == "edit" || tool == "meta" {
        if let Some(p) = list.into_iter().next() {
            if tool == "edit" {
                crate::screens::editor_open(p);
            } else {
                crate::screens::meta_open(p);
            }
        } else if total > 0 {
            st::toast("That file type isn't supported here.", "warn");
        }
        return;
    }
    if list.is_empty() {
        if total > 0 {
            st::toast("None of those files are supported here.", "warn");
        }
        return;
    }
    let added: Vec<PathBuf> = with(|s| {
        let v = s.files.entry(tool.to_string()).or_default();
        let mut added = vec![];
        for p in list {
            if v.iter().any(|e| e.path == p) {
                continue;
            }
            let kind = kind_str(&p).to_string();
            v.push(Entry { path: p.clone(), kind: kind.clone(), loading: kind != "doc", ..Default::default() });
            added.push(p);
        }
        added
    });
    if skipped > 0 {
        st::toast(format!("Skipped {skipped} unsupported file{}.", if skipped == 1 { "" } else { "s" }), "warn");
    }
    refresh(tool);
    let cache = with(|s| s.cache.clone());
    for p in added {
        let tool = tool.to_string();
        let cache = cache.clone();
        bg(move || {
            let kind = kind_str(&p);
            let probe = if kind == "doc" { None } else { Some(ff::probe(&p)) };
            let thumb = match &probe {
                Some(Ok(pr)) => make_thumb(&p, pr, &cache),
                _ => None,
            };
            let pages = if fmt::ext_of(&p) == "pdf" { mm_engines::doc::page_count(&p) } else { None };
            post(move || {
                with(|s| {
                    if let Some(v) = s.files.get_mut(&tool) {
                        if let Some(e) = v.iter_mut().find(|e| e.path == p) {
                            e.loading = false;
                            match probe {
                                Some(Ok(pr)) => e.probe = Some(pr),
                                Some(Err(err)) => e.err = err,
                                None => {}
                            }
                            e.thumb = thumb;
                            if let Some(n) = pages {
                                e.err.clear();
                                e.probe = None;
                                e.kind = "doc".into();
                                e.thumb = None;
                                e.pages = n;
                            }
                        }
                    }
                });
                refresh(&tool);
            });
        });
    }
}

pub fn make_thumb(p: &Path, pr: &Probe, cache: &Path) -> Option<PathBuf> {
    let dir = cache.join("thumbs");
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join(format!("{}.jpg", hash(p)));
    if out.is_file() {
        return Some(out);
    }
    let ext = fmt::ext_of(p);
    if ext == "svg" {
        let png = dir.join(format!("{}.png", hash(p)));
        mm_engines::img::svg_to_png(p, &png, 240).ok()?;
        return Some(png);
    }
    if pr.video().is_none() && pr.art().is_none() {
        return None;
    }
    let t = if pr.still() || pr.video().is_none() { 0.0 } else { (pr.dur() * 0.1).min(5.0) };
    let mut a = mm_core::ops::shot(&st::disp(p), &st::disp(&out), t, 240);
    if pr.video().is_none() {
        // Audio with cover art: take the attached picture.
        let i = a.iter().position(|x| x == "0:v:0").unwrap_or(0);
        if let Some(art) = pr.art() {
            a[i] = format!("0:{}", art.index);
        }
    }
    ff::quick(&a, cache).ok()?;
    out.is_file().then_some(out)
}

pub fn remove(tool: &str, i: usize) {
    with(|s| {
        if let Some(v) = s.files.get_mut(tool) {
            if i < v.len() {
                v.remove(i);
            }
            let c = s.cur.entry(tool.to_string()).or_insert(0);
            if *c >= v.len().max(1) {
                *c = v.len().saturating_sub(1);
            }
        }
    });
    refresh(tool);
}

pub fn clear(tool: &str) {
    with(|s| {
        s.files.remove(tool);
        s.cur.insert(tool.to_string(), 0);
    });
    refresh(tool);
}

pub fn entries(tool: &str) -> Vec<Entry> {
    with(|s| s.files.get(tool).cloned().unwrap_or_default())
}

pub fn current(tool: &str) -> Option<Entry> {
    with(|s| {
        let i = *s.cur.get(tool).unwrap_or(&0);
        s.files.get(tool).and_then(|v| v.get(i).or(v.first()).cloned())
    })
}

pub fn select(tool: &str, i: usize) {
    with(|s| {
        s.cur.insert(tool.to_string(), i);
    });
    refresh(tool);
}

/// File-dialog filters for a tool.
pub fn filters(tool: &str) -> Vec<(&'static str, Vec<&'static str>)> {
    let all: Vec<&str> = fmt::VIDEO_IN.iter().chain(fmt::AUDIO_IN).chain(fmt::IMAGE_IN).copied().collect();
    match tool {
        "video" => vec![("Video", fmt::VIDEO_IN.to_vec())],
        "audio" | "merge" | "edit" => vec![("Audio and video", fmt::AUDIO_IN.iter().chain(fmt::VIDEO_IN).copied().collect())],
        "image" => vec![("Images", fmt::IMAGE_IN.to_vec()), ("Video", fmt::VIDEO_IN.to_vec())],
        "doc" => vec![("Documents", fmt::DOC_IN.to_vec()), ("Images", fmt::IMAGE_IN.to_vec())],
        _ => vec![("Media", all)],
    }
}

pub fn pick(tool: &str) {
    let mut d = rfd::FileDialog::new().set_title("Add files");
    for (n, ex) in filters(tool) {
        d = d.add_filter(n, &ex);
    }
    d = d.add_filter("All files", &["*"]);
    let multi = !matches!(tool, "edit" | "meta");
    let picked = if multi { d.pick_files().unwrap_or_default() } else { d.pick_file().into_iter().collect() };
    if !picked.is_empty() {
        add(tool, picked);
    }
}

pub fn pick_folder(tool: &str) {
    if let Some(d) = rfd::FileDialog::new().set_title("Add a folder").pick_folder() {
        add(tool, vec![d]);
    }
}
