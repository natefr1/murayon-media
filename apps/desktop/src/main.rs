#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

mod conv;
mod files;
mod manage;
mod prefs;
mod q;
mod screens;
mod st;
mod tools;
mod win;

use slint::{ComponentHandle, Timer, TimerMode};
use st::{flag, setting, ss, with};
use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub static CACHE: OnceLock<PathBuf> = OnceLock::new();

// ---------------------------------------------------------------- Logging

struct FileLog {
    f: Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Info || m.target().starts_with("murayon") || m.target().starts_with("mm_")
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) || r.target().starts_with("winit") || r.target().starts_with("calloop") {
            return;
        }
        let (d, t) = st::stamp();
        if let Some(f) = self.f.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{d} {t} {:5} {}: {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

fn init_log(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let p = dir.join("app.log");
    if std::fs::metadata(&p).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, dir.join("app.1.log"));
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(&p).ok();
    let l = Box::leak(Box::new(FileLog { f: Mutex::new(f) }));
    let _ = log::set_logger(l);
    log::set_max_level(log::LevelFilter::Info);
}

// ---------------------------------------------------------------- Single instance

fn pid_alive(pid: u32) -> bool {
    let mut s = sysinfo::System::new();
    s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
    s.process(sysinfo::Pid::from_u32(pid)).map(|p| p.name().to_string_lossy().to_lowercase().contains("murayon")).unwrap_or(false)
}

/// Returns false when another instance is running (the args were forwarded to it).
fn claim(data: &Path, args: &[String]) -> bool {
    let lock = data.join("instance.lock");
    if let Ok(t) = std::fs::read_to_string(&lock) {
        if let Ok(pid) = t.trim().parse::<u32>() {
            if pid != std::process::id() && pid_alive(pid) {
                let inbox = data.join("inbox");
                let _ = std::fs::create_dir_all(&inbox);
                let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
                let _ = std::fs::write(inbox.join(format!("{n}.json")), serde_json::to_string(args).unwrap_or_default());
                return false;
            }
        }
    }
    let _ = std::fs::write(&lock, std::process::id().to_string());
    true
}

fn inbox(data: &Path) -> Vec<Vec<String>> {
    let dir = data.join("inbox");
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut items: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        items.sort();
        for p in items {
            if let Ok(t) = std::fs::read_to_string(&p) {
                if let Ok(a) = serde_json::from_str::<Vec<String>>(&t) {
                    out.push(a);
                }
            }
            let _ = std::fs::remove_file(&p);
        }
    }
    out
}

// ---------------------------------------------------------------- Navigation

pub fn nav(id: &str) {
    let u = st::ui();
    let a = u.global::<App>();
    if a.get_page().as_str() == "audio" && id != "audio" {
        screens::stop_play();
    }
    a.set_page(ss(id));
    st::put("last_page", id);
    match id {
        "history" => manage::refresh_history(),
        "settings" => prefs::refresh_storage(),
        "queue" => manage::refresh_queue(true),
        _ => {}
    }
}

fn icon(id: &str) -> slint::SharedString {
    let ui_ = st::ui();
    let i = ui_.global::<Ic>();
    match id {
        "home" => i.get_home(),
        "video" => i.get_video(),
        "audio" => i.get_audio(),
        "download" => i.get_download(),
        "images" => i.get_image(),
        "docs" => i.get_doc(),
        "compress" => i.get_compress(),
        "editor" => i.get_edit(),
        "metadata" => i.get_meta(),
        "batch" => i.get_batch(),
        "queue" => i.get_queue(),
        "history" => i.get_history(),
        "presets" => i.get_presets(),
        _ => i.get_settings(),
    }
}

thread_local! {
    static BADGE: RefCell<usize> = const { RefCell::new(0) };
}

pub fn build_nav() {
    let hidden = prefs::hidden();
    let n = BADGE.with(|b| *b.borrow());
    let items: Vec<NavItem> = prefs::NAV
        .iter()
        .filter(|(id, _)| !hidden.iter().any(|h| h == id))
        .map(|(id, l)| NavItem { id: ss(*id), label: ss(*l), icon: icon(id), badge: ss(if *id == "queue" && n > 0 { n.to_string() } else { String::new() }) })
        .collect();
    st::ui().global::<App>().set_nav(st::model(items));
}

pub fn nav_badges(n: usize) {
    if BADGE.with(|b| *b.borrow()) != n {
        BADGE.with(|b| *b.borrow_mut() = n);
        build_nav();
    }
}

pub fn quit() {
    with(|s| s.q.shutdown());
    screens::stop_play();
    win::tray(false);
    let _ = slint::quit_event_loop();
}

fn page_tool(page: &str) -> &'static str {
    match page {
        "video" => "video",
        "audio" => "audio",
        "images" => "image",
        "docs" => "doc",
        "compress" => "compress",
        "editor" => {
            if st::ui().global::<Ed>().get_tab() == 3 {
                "merge"
            } else {
                "edit"
            }
        }
        "metadata" => "meta",
        "batch" => "batch",
        _ => "home",
    }
}

/// Command-line and Explorer verbs: --convert, --compress, --extract-audio, --inspect, or plain paths.
fn handle_args(args: &[String]) {
    let mut mode = "";
    let mut paths = vec![];
    for a in args {
        match a.as_str() {
            "--convert" | "--compress" | "--extract-audio" | "--inspect" => mode = a,
            s if !s.starts_with("--") => paths.push(PathBuf::from(s)),
            _ => {}
        }
    }
    if paths.is_empty() {
        return;
    }
    win::raise(&st::ui());
    match mode {
        "--compress" => {
            files::add("compress", paths);
            nav("compress");
        }
        "--extract-audio" => {
            files::add("audio", paths);
            let fm = conv::audio_fmts();
            st::ui().global::<Aud>().set_fmt(fm.iter().position(|f| f.0 == "mp3").unwrap_or(0) as i32);
            st::ui().global::<Aud>().set_tool(0);
            nav("audio");
        }
        "--inspect" => {
            if let Some(p) = paths.into_iter().next() {
                tools::meta_open(p);
            }
        }
        _ => {
            let k = files::kind_str(&paths[0]);
            let (tool, page) = match k {
                "audio" => ("audio", "audio"),
                "image" => ("image", "images"),
                "doc" => ("doc", "docs"),
                _ => ("video", "video"),
            };
            files::add(tool, paths);
            nav(page);
        }
    }
}

thread_local! {
    static DROPS: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
    static SYS: RefCell<Option<sysinfo::System>> = const { RefCell::new(None) };
}

fn perf() {
    let u = st::ui();
    let g = u.global::<Q>();
    SYS.with(|s| {
        let mut s = s.borrow_mut();
        let sys = s.get_or_insert_with(sysinfo::System::new);
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let cpu = sys.global_cpu_usage();
        g.set_cpu(ss(format!("{cpu:.0}%")));
        g.set_cpu_pct(cpu);
        let (used, total) = (sys.used_memory(), sys.total_memory().max(1));
        g.set_ram(ss(format!("{} of {}", mm_core::size::bytes(used), mm_core::size::bytes(total))));
        g.set_ram_pct(used as f32 / total as f32 * 100.0);
    });
    let written = with(|s| s.q.take_written());
    g.set_disk(ss(format!("{}/s", mm_core::size::bytes(written / 2))));
    let (_, jobs, _) = with(|s| s.q.snapshot());
    let running: Vec<_> = jobs.iter().filter(|j| j.state == mm_core::State::Running).collect();
    g.set_speed(ss(running.iter().filter(|j| !j.speed.is_empty()).map(|j| j.speed.clone()).next().unwrap_or_else(|| "Idle".into())));
    let eng: Vec<String> = running
        .iter()
        .map(|j| match &j.task {
            Some(mm_core::Task::Dl { .. }) => "yt-dlp".to_string(),
            Some(mm_core::Task::Doc { .. }) => "Documents".to_string(),
            _ => if j.enc.is_empty() || j.enc == "copy" { "FFmpeg (copy)".to_string() } else { format!("FFmpeg · {}", j.enc) },
        })
        .collect();
    let mut e2 = eng.clone();
    e2.dedup();
    g.set_engine(ss(if e2.is_empty() { "—".into() } else { e2.join(", ") }));
    let w = u.as_weak();
    std::thread::spawn(move || {
        let load = mm_engines::hw::gpu_load();
        st::post(move || {
            if let Some(u) = w.upgrade() {
                let g = u.global::<Q>();
                match load {
                    Some(l) => {
                        g.set_gpu(ss(format!("{l:.0}%")));
                        g.set_gpu_pct(l);
                    }
                    None => {
                        g.set_gpu(ss("Not reported by the driver"));
                        g.set_gpu_pct(-1.0);
                    }
                }
            }
        });
    });
}

fn wire_app() {
    let u = st::ui();
    let a = u.global::<App>();
    a.on_nav_to(|id| nav(&id));
    a.on_pick(|t| files::pick(&t));
    a.on_pick_folder(|t| files::pick_folder(&t));
    a.on_remove_file(|t, i| files::remove(&t, i as usize));
    a.on_clear_files(|t| files::clear(&t));
    a.on_select_file(|t, i| files::select(&t, i as usize));
    a.on_open_path(|p| {
        if let Err(e) = opener::open(Path::new(p.as_str())) {
            st::toast(format!("Couldn't open it: {e}"), "err");
        }
    });
    a.on_reveal(|p| {
        if opener::reveal(Path::new(p.as_str())).is_err() {
            let _ = opener::open(Path::new(p.as_str()).parent().unwrap_or(Path::new(".")));
        }
    });
    a.on_copy_path(|p| {
        if arboard::Clipboard::new().and_then(|mut c| c.set_text(p.to_string())).is_ok() {
            st::toast("Copied to the clipboard.", "ok");
        }
    });
    a.on_drag_out(|p| win::drag_out(&st::ui(), &p));
    a.on_choose_dir(|k| {
        if let Some(d) = rfd::FileDialog::new().set_title("Choose an output folder").pick_folder() {
            st::put(&format!("dir_{k}"), &st::disp(&d));
            prefs::load_dirs();
        }
    });
    a.on_dismiss_toast(|| st::ui().global::<App>().set_toast(ss("")));
    a.on_set_mode(|i| {
        st::ui().global::<App>().set_mode(i);
        st::put("mode", &i.to_string());
        st::ui().global::<Set>().set_def_mode(i);
    });
    a.on_use_clip(|| {
        let u = st::ui();
        let url = u.global::<App>().get_clip_url();
        u.global::<App>().set_clip_url(ss(""));
        u.global::<Dl>().set_url(url);
        nav("download");
        tools::dl_analyze();
    });
    a.on_confirm(|_, ok| {
        st::ui().global::<App>().set_confirm_text(ss(""));
        if let Some(cb) = with(|s| s.confirm_cb.take()) {
            cb(ok);
        }
    });
    a.on_key(|k| {
        let u = st::ui();
        let page = u.global::<App>().get_page().to_string();
        match k.as_str() {
            "open" => files::pick(page_tool(&page)),
            "paste" => {
                if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                    let t = t.trim().to_string();
                    if t.starts_with("http") {
                        u.global::<Dl>().set_url(ss(&t));
                        nav("download");
                        tools::dl_analyze();
                    } else {
                        let paths: Vec<PathBuf> = t.lines().map(|l| PathBuf::from(l.trim().trim_matches('"'))).filter(|p| p.exists()).collect();
                        if !paths.is_empty() {
                            files::add(page_tool(&page), paths);
                        }
                    }
                }
            }
            "run" => match page.as_str() {
                "home" => u.global::<Home>().invoke_convert(),
                "video" => u.global::<Vid>().invoke_convert(),
                "audio" => u.global::<Aud>().invoke_convert(),
                "images" => u.global::<Img>().invoke_run(),
                "docs" => u.global::<Docs>().invoke_run(),
                "compress" => u.global::<Cmp>().invoke_run(),
                "download" => u.global::<Dl>().invoke_download(),
                "editor" => u.global::<Ed>().invoke_export(),
                "batch" => u.global::<Bt>().invoke_queue_all(),
                _ => {}
            },
            "theme" => {
                let dark = u.global::<Theme>().get_dark();
                st::put("theme", if dark { "2" } else { "1" });
                u.global::<Set>().set_theme(if dark { 2 } else { 1 });
                prefs::apply_theme();
            }
            "sidebar" => st::put_flag("collapsed", u.global::<App>().get_collapsed()),
            "escape" => {
                if !u.global::<App>().get_confirm_text().is_empty() {
                    u.global::<App>().invoke_confirm(ss("x"), false);
                } else {
                    u.global::<App>().set_toast(ss(""));
                }
            }
            n if n.starts_with("nav") => {
                let i: usize = n[3..].parse().unwrap_or(1);
                let nav_list = u.global::<App>().get_nav();
                use slint::Model;
                if let Some(item) = nav_list.row_data(i - 1) {
                    nav(&item.id);
                }
            }
            _ => {}
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dirs = directories::ProjectDirs::from("com", "MURAYON", "MURAYON Media");
    let data = dirs.as_ref().map(|d| d.data_local_dir().to_path_buf()).unwrap_or_else(|| std::env::temp_dir().join("MURAYON Media"));
    let _ = std::fs::create_dir_all(&data);
    if !claim(&data, &args) {
        return;
    }
    let cache = data.join("cache");
    let work = data.join("work");
    let logs = data.join("logs");
    for d in [&cache, &work] {
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::create_dir_all(d);
    }
    let _ = CACHE.set(cache.clone());
    init_log(&logs);
    log::info!("MURAYON Media {} starting", prefs::VERSION);
    win::init_process();

    let db = match mm_store::Db::open(&data.join("murayon-media.db")) {
        Ok(d) => d,
        Err(e) => {
            log::error!("database: {e}");
            let _ = std::fs::rename(data.join("murayon-media.db"), data.join(format!("murayon-media.broken-{}.db", mm_store::now())));
            mm_store::Db::open(&data.join("murayon-media.db")).expect("database")
        }
    };
    let glass = db.get_bool("glass", false);
    let db = Arc::new(Mutex::new(db));
    mm_engines::bins::seed_ytdlp(&data);
    mm_engines::bins::scan(&data);
    let queue = q::Queue::new(db.clone(), work.clone());

    let mut sel = slint::BackendSelector::new().backend_name("winit".into()).with_winit_window_attributes_hook(win::attrs(glass));
    if let Ok(r) = std::env::var("MM_RENDERER") {
        sel = sel.renderer_name(r);
    }
    let _ = sel.select();
    let ui = Main::new().expect("UI");
    ui.global::<Theme>().set_glass(glass && cfg!(windows));
    st::init(
        st::St {
            db,
            data: data.clone(),
            cache: cache.clone(),
            work,
            logs,
            files: Default::default(),
            cur: Default::default(),
            caps: Default::default(),
            presets: vec![],
            favs: vec![],
            q: queue.clone(),
            dl_info: None,
            dl_seq: 0,
            ed: Default::default(),
            md: None,
            est_key: Default::default(),
            upd: None,
            player: None,
            q_ver: 0,
            hist_q: String::new(),
            watch_seen: Default::default(),
            last_out: None,
            confirm_cb: None,
            toast_until: None,
            clip_last: String::new(),
        },
        &ui,
    );
    {
        let w = ui.as_weak();
        *queue.on_end.lock().unwrap() = Some(Box::new(move |j| {
            let w = w.clone();
            st::post(move || {
                if w.upgrade().is_some() {
                    manage::job_ended(j);
                }
            });
        }));
    }

    prefs::load();
    prefs::setup();
    wire_app();
    screens::setup();
    tools::setup();
    manage::setup();
    build_nav();
    prefs::auto_delete();
    let start = match setting("start_page", "0").as_str() {
        "1" => "video".to_string(),
        "2" => "audio".to_string(),
        "3" => "download".to_string(),
        "4" => setting("last_page", "home"),
        _ => "home".to_string(),
    };
    nav(&std::env::var("MM_PAGE").unwrap_or(start));
    manage::refresh_queue(true);
    let watches: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
    for (f, _, _, on) in watches {
        if on {
            manage::watch_prime(&f);
        }
    }

    // Window events: file drops, theme changes, focus.
    {
        use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        ui.window().on_winit_window_event(|_w, ev| {
            match ev {
                WindowEvent::HoveredFile(_) => st::ui().global::<App>().set_dropping(true),
                WindowEvent::HoveredFileCancelled => st::ui().global::<App>().set_dropping(false),
                WindowEvent::DroppedFile(p) => DROPS.with(|d| d.borrow_mut().push(p.clone())),
                WindowEvent::ThemeChanged(_) => {
                    if setting("theme", "0") == "0" {
                        st::post(prefs::apply_theme);
                    }
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }
    ui.window().on_close_requested(|| {
        if flag("close_tray", false) && win::tray_active() {
            return slint::CloseRequestResponse::HideWindow;
        }
        let n = with(|s| s.q.running());
        if n > 0 {
            st::confirm(&format!("{n} job{} still running. Quit anyway? Unfinished jobs restart the next time you open MURAYON Media.", if n == 1 { " is" } else { "s are" }), "Quit", |ok| {
                if ok {
                    quit();
                }
            });
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        quit();
        slint::CloseRequestResponse::HideWindow
    });

    // Fast loop: drops, toasts, queue, tray.
    let fast = Timer::default();
    fast.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let drops: Vec<PathBuf> = DROPS.with(|d| std::mem::take(&mut *d.borrow_mut()));
        if !drops.is_empty() {
            let u = st::ui();
            u.global::<App>().set_dropping(false);
            let page = u.global::<App>().get_page().to_string();
            let tool = page_tool(&page);
            if page == "download" || page == "queue" || page == "history" || page == "presets" || page == "settings" {
                nav("home");
            }
            files::add(tool, drops);
        }
        if with(|s| s.toast_until.map(|t| Instant::now() > t).unwrap_or(false)) {
            st::ui().global::<App>().set_toast(ss(""));
            with(|s| s.toast_until = None);
        }
        manage::refresh_queue(false);
        let held = with(|s| s.q.snapshot().2);
        match win::tray_poll(held) {
            Some("open") => win::raise(&st::ui()),
            Some("hold") => {
                with(|s| s.q.hold(!held));
                manage::refresh_queue(true);
            }
            Some("quit") => quit(),
            _ => {}
        }
    });

    // Medium loop: estimates, link counting, preset groups, forwarded launches, clipboard.
    let data2 = data.clone();
    let mid = Timer::default();
    let group = RefCell::new(-1);
    let clip_tick = RefCell::new(0u32);
    mid.start(TimerMode::Repeated, Duration::from_millis(450), move || {
        screens::tick();
        tools::dl_tick();
        let gi = st::ui().global::<Pre>().get_group();
        if *group.borrow() != gi {
            *group.borrow_mut() = gi;
            st::ui().global::<Pre>().set_sel(-1);
            manage::render_presets();
        }
        for a in inbox(&data2) {
            handle_args(&a);
            if a.is_empty() {
                win::raise(&st::ui());
            }
        }
        *clip_tick.borrow_mut() += 1;
        if *clip_tick.borrow() % 3 == 0 && flag("clip", false) && win::focused(&st::ui()) {
            if let Ok(t) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                let t = t.trim().to_string();
                let last = with(|s| s.clip_last.clone());
                if t != last {
                    with(|s| s.clip_last = t.clone());
                    if mm_engines::ytdlp::check_url(&t).is_ok() && !t.contains('\n') {
                        st::ui().global::<App>().set_clip_url(ss(&t));
                    }
                }
            }
        }
        if st::ui().global::<App>().get_page().as_str() == "batch" {
            manage::batch_summary();
        }
    });

    // Slow loop: performance figures and watch folders.
    let slow = Timer::default();
    let n = RefCell::new(0u32);
    slow.start(TimerMode::Repeated, Duration::from_secs(2), move || {
        if st::ui().global::<App>().get_page().as_str() == "queue" {
            perf();
        }
        *n.borrow_mut() += 1;
        if *n.borrow() % 2 == 0 {
            manage::watch_tick();
        }
    });

    // Deferred startup work.
    Timer::single_shot(Duration::from_millis(300), move || {
        win::tray(flag("tray", false));
        prefs::apply_theme();
        prefs::detect_hw(false);
        if flag("upd_auto", false) {
            prefs::check_updates(true);
        }
        if flag("ytdlp_auto", false) {
            tools::dl_update(if setting("ytdlp_channel", "0") == "1" { "nightly".into() } else { "stable".into() }, false);
        }
        if mm_engines::bins::get().ffmpeg.is_none() {
            st::toast("FFmpeg wasn't found, so conversions can't run. Reinstall MURAYON Media.", "err");
        }
        handle_args(&args);
    });

    ui.show().expect("show window");
    let _ = slint::run_event_loop_until_quit();
    with(|s| s.q.shutdown());
    std::thread::sleep(Duration::from_millis(300));
    let _ = std::fs::remove_file(data.join("instance.lock"));
    log::info!("exit");
}
