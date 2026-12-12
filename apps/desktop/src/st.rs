//! UI-thread state and helpers shared by every screen.

use crate::q::Queue;
use crate::Main;
use mm_core::preset::Preset;
use mm_core::probe::Probe;
use mm_engines::hw::Caps;
use mm_store::Db;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub path: PathBuf,
    pub probe: Option<Probe>,
    pub err: String,
    pub thumb: Option<PathBuf>,
    pub preset: i32,
    pub kind: String,
    pub loading: bool,
    pub pages: usize,
}

#[derive(Default)]
pub struct EdSt {
    pub path: Option<PathBuf>,
    pub probe: Option<Probe>,
    pub chaps: Vec<(f64, String)>,
    pub seq: u64,
}

pub struct St {
    pub db: Arc<Mutex<Db>>,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub work: PathBuf,
    pub logs: PathBuf,
    pub files: HashMap<String, Vec<Entry>>,
    pub cur: HashMap<String, usize>,
    pub caps: Caps,
    pub presets: Vec<Preset>,
    pub favs: Vec<String>,
    pub q: Arc<Queue>,
    pub dl_info: Option<mm_engines::ytdlp::Info>,
    pub dl_seq: u64,
    pub ed: EdSt,
    pub md: Option<(PathBuf, Probe)>,
    pub est_key: HashMap<String, String>,
    pub upd: Option<mm_engines::upd::Release>,
    pub player: Option<std::process::Child>,
    pub q_ver: u64,
    pub hist_q: String,
    pub watch_seen: HashMap<PathBuf, (u64, u32)>,
    pub last_out: Option<(PathBuf, PathBuf)>,
    pub confirm_cb: Option<Box<dyn FnOnce(bool)>>,
    pub toast_until: Option<std::time::Instant>,
    pub clip_last: String,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
    static UI: RefCell<Option<slint::Weak<Main>>> = const { RefCell::new(None) };
}

pub fn init(st: St, ui: &Main) {
    ST.with(|s| *s.borrow_mut() = Some(st));
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
}

/// Borrow the state. Never call UI code that re-enters `with` from inside.
pub fn with<R>(f: impl FnOnce(&mut St) -> R) -> R {
    ST.with(|s| f(s.borrow_mut().as_mut().expect("state")))
}

pub fn ui() -> Main {
    UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade()).expect("ui"))
}

/// Run on the UI thread from any thread.
pub fn post(f: impl FnOnce() + Send + 'static) {
    let _ = slint::invoke_from_event_loop(f);
}

pub fn db<R>(f: impl FnOnce(&Db) -> R) -> R {
    let d = with(|s| s.db.clone());
    let g = d.lock().unwrap();
    f(&g)
}

pub fn setting(k: &str, d: &str) -> String {
    db(|d2| d2.get_or(k, d))
}
pub fn flag(k: &str, d: bool) -> bool {
    db(|d2| d2.get_bool(k, d))
}
pub fn put(k: &str, v: &str) {
    db(|d| {
        let _ = d.set(k, v);
    })
}
pub fn put_flag(k: &str, v: bool) {
    db(|d| {
        let _ = d.set_bool(k, v);
    })
}

pub fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

pub fn strings(v: &[impl AsRef<str>]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.iter().map(|s| ss(s)).collect::<Vec<_>>()))
}

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn toast(msg: impl AsRef<str>, kind: &str) {
    let u = ui();
    let a = u.global::<crate::App>();
    a.set_toast(ss(msg));
    a.set_toast_kind(ss(kind));
    let secs = if kind == "err" { 9 } else { 5 };
    with(|s| s.toast_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(secs)));
}

pub fn confirm(text: &str, ok: &str, cb: impl FnOnce(bool) + 'static) {
    with(|s| s.confirm_cb = Some(Box::new(cb)));
    let u_ = ui();
    let a = u_.global::<crate::App>();
    a.set_confirm_ok(ss(ok));
    a.set_confirm_tag(ss("x"));
    a.set_confirm_text(ss(text));
}

pub fn now_str(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let ago = mm_store::now() - ts;
    if ago < 60 {
        "just now".into()
    } else if ago < 3600 {
        format!("{} min ago", ago / 60)
    } else if ago < 86400 {
        format!("{} h ago", ago / 3600)
    } else {
        format!("{} d ago", ago / 86400)
    }
}

/// Today's date and time for naming templates (local time isn't available without a tz crate; UTC is used).
pub fn stamp() -> (String, String) {
    let t = mm_store::now();
    let days = t / 86400;
    let (y, m, d) = civil(days);
    let s = t % 86400;
    (format!("{y:04}-{m:02}-{d:02}"), format!("{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60))
}

fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn default_out() -> PathBuf {
    let base = directories::UserDirs::new().and_then(|u| u.video_dir().map(|p| p.to_path_buf()).or_else(|| Some(u.home_dir().to_path_buf()))).unwrap_or_else(|| PathBuf::from("."));
    base.join("MURAYON Media")
}

/// Output folder for a tool: its own setting, else the default.
pub fn out_dir(tool: &str) -> PathBuf {
    let t = setting(&format!("dir_{tool}"), "");
    if !t.is_empty() {
        return PathBuf::from(t);
    }
    let d = setting("out_dir", "");
    if d.is_empty() {
        default_out()
    } else {
        PathBuf::from(d)
    }
}

pub fn disp(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn fname(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

