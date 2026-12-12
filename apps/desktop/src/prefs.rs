//! Settings screen and applying settings.

use crate::st::{self, flag, put, put_flag, setting, ss, with};
use crate::*;
use mm_engines::{bins, ff, hw, upd, ytdlp};
use slint::{ComponentHandle, Model};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn on(k: &str, d: bool) -> bool {
    flag(k, d)
}

const TOOL_DIRS: [(&str, &str); 8] = [("video", "Video"), ("audio", "Audio"), ("download", "Downloads"), ("image", "Images"), ("doc", "Documents"), ("compress", "Compression"), ("editor", "Editor"), ("batch", "Batch")];

pub const NAV: [(&str, &str); 14] = [
    ("home", "Home"),
    ("video", "Video"),
    ("audio", "Audio"),
    ("download", "Downloader"),
    ("images", "Images"),
    ("docs", "Documents"),
    ("compress", "Compression"),
    ("editor", "Media Editor"),
    ("metadata", "Metadata"),
    ("batch", "Batch Processing"),
    ("queue", "Queue"),
    ("history", "History"),
    ("presets", "Presets"),
    ("settings", "Settings"),
];

pub fn hidden() -> Vec<String> {
    setting("nav_hidden", "").split(',').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
}

/// Resolve the theme setting (0 system, 1 dark, 2 light) against the OS theme.
pub fn apply_theme() {
    let u = st::ui();
    let t = setting("theme", "0");
    let dark = match t.as_str() {
        "1" => true,
        "2" => false,
        _ => crate::win::system_dark(&u),
    };
    u.global::<Theme>().set_dark(dark);
    u.global::<Theme>().set_calm(flag("calm", false));
    crate::win::title_theme(&u, dark);
}

pub fn apply_queue() {
    let conc: usize = setting("conc", "2").parse().unwrap_or(2);
    let dl: usize = setting("dl_conc", "2").parse().unwrap_or(2);
    let data = with(|s| s.data.clone());
    let archive = flag("dl_archive", false).then(|| data.join("download-archive.txt"));
    let history = flag("history", true);
    let q = with(|s| s.q.clone());
    q.set_conc(conc, dl);
    let mut m = q.m.lock().unwrap();
    m.archive = archive;
    m.history = history;
}

fn tool_dirs() -> Vec<KV> {
    TOOL_DIRS.iter().map(|(k, l)| KV { k: ss(*l), v: ss(st::disp(&st::out_dir(k))) }).collect()
}

fn dir_size(p: &std::path::Path) -> u64 {
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                n += dir_size(&path);
            } else if let Ok(m) = e.metadata() {
                n += m.len();
            }
        }
    }
    n
}

pub fn refresh_storage() {
    let (cache, work) = with(|s| (s.cache.clone(), s.work.clone()));
    let ui_ = st::ui();
    let g = ui_.global::<Set>();
    g.set_temp(ss(st::disp(&work)));
    g.set_temp_size(ss(mm_core::size::bytes(dir_size(&cache) + dir_size(&work))));
    let out = st::out_dir("video");
    let _ = std::fs::create_dir_all(&out);
    g.set_free(ss(mm_engines::run::free_space(&out).map(mm_core::size::bytes).unwrap_or_else(|| "Unknown".into())));
}

pub fn refresh_deps() {
    std::thread::spawn(|| {
        let b = bins::get();
        let v = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| format!("{} — {}", ff::version(p), p.display())).unwrap_or_else(|| "Not found".into());
        let ff_v = v(&b.ffmpeg);
        let fp_v = v(&b.ffprobe);
        let yt = b.ytdlp.as_ref().map(|p| format!("{} — {}", ytdlp::version(), p.display())).unwrap_or_else(|| "Not found".into());
        let pdfium = b.pdfium.as_ref().map(|p| format!("Installed — {}", p.display())).unwrap_or_else(|| "Not found (PDF rendering unavailable)".into());
        let office = b.soffice.as_ref().map(|p| format!("Installed — {}", p.display())).unwrap_or_else(|| "Not installed (optional, for DOCX/HTML → PDF)".into());
        let rows = vec![("FFmpeg", ff_v), ("FFprobe", fp_v), ("yt-dlp", yt), ("PDFium", pdfium), ("LibreOffice", office)];
        st::post(move || {
            let items: Vec<KV> = rows.into_iter().map(|(k, v)| KV { k: ss(k), v: ss(v) }).collect();
            st::ui().global::<Set>().set_deps(st::model(items));
        });
    });
}

pub fn detect_hw(announce: bool) {
    std::thread::spawn(move || {
        let caps = hw::detect();
        st::post(move || {
            let txt = if caps.enc.is_empty() { "None. Encoding uses the CPU.".to_string() } else { caps.enc.join(", ") };
            let ui_ = st::ui();
    let g = ui_.global::<Set>();
            g.set_caps(ss(&txt));
            g.set_gpu(ss(&caps.gpu));
            put("caps", &serde_json::to_string(&caps).unwrap_or_default());
            with(|s| s.caps = caps);
            crate::manage::refresh_queue(true);
            if announce {
                st::toast(format!("Hardware encoders: {txt}"), "ok");
            }
        });
    });
}

pub fn load() {
    let u = st::ui();
    let g = u.global::<Set>();
    g.set_start_page(setting("start_page", "0").parse().unwrap_or(0));
    g.set_def_mode(setting("mode", "1").parse().unwrap_or(1));
    g.set_tray(flag("tray", false));
    g.set_close_tray(flag("close_tray", false));
    g.set_theme(setting("theme", "0").parse().unwrap_or(0));
    g.set_calm(flag("calm", false));
    g.set_glass(flag("glass", false));
    g.set_dl_tpl(ss(setting("dl_tpl", "")));
    g.set_dl_archive(flag("dl_archive", false));
    g.set_dl_cookies(setting("dl_cookies", "0").parse().unwrap_or(0));
    g.set_dl_limit(ss(setting("dl_limit", "")));
    g.set_dl_langs(ss(setting("dl_langs", "en")));
    g.set_dl_conc(ss(setting("dl_conc", "2")));
    g.set_clip(flag("clip", false));
    g.set_out_dir(ss(st::disp(&st::out_dir(""))));
    g.set_tool_dirs(st::model(tool_dirs()));
    g.set_name_tpl(ss(setting("name_tpl", "{name}")));
    g.set_organize(setting("organize", "0").parse().unwrap_or(0));
    g.set_make_dirs(flag("make_dirs", true));
    g.set_hw(setting("hw", "0").parse().unwrap_or(0));
    g.set_hw_decode(flag("hw_decode", true));
    g.set_conc(ss(setting("conc", "2")));
    g.set_low_prio(flag("low_prio", true));
    g.set_history(flag("history", true));
    g.set_auto_del(setting("auto_del", "0").parse().unwrap_or(0));
    g.set_strip_default(flag("strip_default", false));
    g.set_notify_done(flag("notify_done", true));
    g.set_notify_fail(flag("notify_fail", true));
    g.set_taskbar(flag("taskbar", true));
    g.set_ytdlp_channel(setting("ytdlp_channel", "0").parse().unwrap_or(0));
    g.set_ytdlp_auto(flag("ytdlp_auto", false));
    g.set_upd_auto(flag("upd_auto", false));
    g.set_show_args(flag("show_args", false));
    g.set_version(ss(format!("v{VERSION}")));
    g.set_data_dir(ss(st::disp(&with(|s| s.data.clone()))));
    g.set_notices(ss(include_str!("../../../THIRD_PARTY_NOTICES.md")));
    let caps: mm_engines::hw::Caps = serde_json::from_str(&setting("caps", "{}")).unwrap_or_default();
    g.set_caps(ss(if caps.enc.is_empty() { "Detecting…".to_string() } else { caps.enc.join(", ") }));
    g.set_gpu(ss(&caps.gpu));
    with(|s| s.caps = caps);
    nav_items();
    shell_items();
    refresh_storage();
    refresh_deps();
    u.global::<App>().set_mode(setting("mode", "1").parse().unwrap_or(1));
    u.global::<App>().set_collapsed(flag("collapsed", false));
    u.global::<App>().set_version(ss(format!("v{VERSION}")));
    apply_theme();
    apply_queue();
}

fn nav_items() {
    let h = hidden();
    let items: Vec<Opt> = NAV.iter().map(|(id, l)| Opt { label: ss(*l), sub: ss(""), size: ss(""), val: ss(*id), on: !h.iter().any(|x| x == id) }).collect();
    st::ui().global::<Set>().set_nav_items(st::model(items));
}

fn shell_items() {
    let rows: Vec<KV> = crate::win::shell_state().into_iter().map(|(k, on)| KV { k: ss(k), v: ss(if on { "On" } else { "Off" }) }).collect();
    st::ui().global::<Set>().set_shell(st::model(rows));
}

fn save() {
    let ui_ = st::ui();
    let g = ui_.global::<Set>();
    put("start_page", &g.get_start_page().to_string());
    put("mode", &g.get_def_mode().to_string());
    put_flag("tray", g.get_tray());
    put_flag("close_tray", g.get_close_tray() && g.get_tray());
    put("theme", &g.get_theme().to_string());
    put_flag("calm", g.get_calm());
    put_flag("glass", g.get_glass());
    put("dl_tpl", g.get_dl_tpl().trim());
    put_flag("dl_archive", g.get_dl_archive());
    put("dl_cookies", &g.get_dl_cookies().to_string());
    put("dl_limit", g.get_dl_limit().trim());
    put("dl_langs", g.get_dl_langs().trim());
    put("dl_conc", &g.get_dl_conc());
    put_flag("clip", g.get_clip());
    put("name_tpl", g.get_name_tpl().trim());
    put("organize", &g.get_organize().to_string());
    put_flag("make_dirs", g.get_make_dirs());
    put("hw", &g.get_hw().to_string());
    put_flag("hw_decode", g.get_hw_decode());
    put("conc", &g.get_conc());
    put_flag("low_prio", g.get_low_prio());
    put_flag("history", g.get_history());
    put("auto_del", &g.get_auto_del().to_string());
    put_flag("strip_default", g.get_strip_default());
    put_flag("notify_done", g.get_notify_done());
    put_flag("notify_fail", g.get_notify_fail());
    put_flag("taskbar", g.get_taskbar());
    put("ytdlp_channel", &g.get_ytdlp_channel().to_string());
    put_flag("ytdlp_auto", g.get_ytdlp_auto());
    put_flag("upd_auto", g.get_upd_auto());
    put_flag("show_args", g.get_show_args());
    apply_theme();
    apply_queue();
    crate::win::tray(g.get_tray());
    st::ui().global::<Q>().set_conc(g.get_conc());
    if !g.get_clip() {
        st::ui().global::<App>().set_clip_url(ss(""));
    }
}

pub fn auto_delete() {
    let days = match setting("auto_del", "0").as_str() {
        "1" => Some(1),
        "2" => Some(7),
        "3" => Some(30),
        "4" => Some(90),
        _ => None,
    };
    if let Some(d) = days {
        st::db(|db| {
            let _ = db.clear_history(Some(d));
        });
    }
}

fn read_log() -> String {
    let p = with(|s| s.logs.join("app.log"));
    let t = std::fs::read_to_string(&p).unwrap_or_default();
    let lines: Vec<&str> = t.lines().collect();
    lines[lines.len().saturating_sub(400)..].join("\n")
}

fn diagnostics() -> String {
    let b = bins::get();
    let caps = with(|s| s.caps.clone());
    format!(
        "MURAYON Media v{VERSION}\nOS: {} {}\nFFmpeg: {}\nyt-dlp: {}\nPDFium: {}\nLibreOffice: {}\nHardware encoders: {}\nGPU: {}\nData: {}\n\n--- recent log ---\n{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        b.ffmpeg.as_ref().map(|p| ff::version(p)).unwrap_or_default(),
        ytdlp::version(),
        b.pdfium.is_some(),
        b.soffice.is_some(),
        caps.enc.join(", "),
        caps.gpu,
        b.data.display(),
        read_log().lines().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
    )
}

pub fn check_updates(quiet: bool) {
    let ui_ = st::ui();
    let g = ui_.global::<Set>();
    if !quiet {
        g.set_upd_msg(ss("Checking…"));
    }
    std::thread::spawn(move || {
        let r = upd::check_app(VERSION);
        st::post(move || {
            let ui_ = st::ui();
    let g = ui_.global::<Set>();
            match r {
                Ok(Some(rel)) => {
                    g.set_upd_msg(ss(format!("{} is available.", rel.name.clone().unwrap_or(rel.tag_name.clone()))));
                    g.set_upd_notes(ss(rel.body.clone().unwrap_or_default()));
                    g.set_upd_ready(true);
                    if quiet {
                        st::toast(format!("MURAYON Media {} is available. Install it from Settings › Updates.", rel.tag_name), "acc");
                    }
                    with(|s| s.upd = Some(rel));
                }
                Ok(None) => {
                    g.set_upd_msg(ss(format!("You're on the latest version (v{VERSION}).")));
                    g.set_upd_ready(false);
                }
                Err(e) => {
                    if !quiet {
                        g.set_upd_msg(ss(e));
                    }
                }
            }
        });
    });
}

pub fn setup() {
    let ui_ = st::ui();
    let g = ui_.global::<Set>();
    g.on_save(save);
    g.on_choose_out(|| {
        if let Some(d) = rfd::FileDialog::new().set_title("Default output folder").pick_folder() {
            put("out_dir", &st::disp(&d));
            load_dirs();
        }
    });
    g.on_choose_tool_dir(|k| {
        let key = TOOL_DIRS.iter().find(|(key, l)| *l == k.as_str() || *key == k.as_str()).map(|(key, _)| *key).unwrap_or("video");
        if let Some(d) = rfd::FileDialog::new().set_title("Output folder").pick_folder() {
            put(&format!("dir_{key}"), &st::disp(&d));
            load_dirs();
        }
    });
    g.on_clear_temp(|| {
        let (cache, work) = with(|s| (s.cache.clone(), s.work.clone()));
        if with(|s| s.q.running()) > 0 {
            st::toast("Wait for running jobs to finish before cleaning up.", "warn");
            return;
        }
        let _ = std::fs::remove_dir_all(&cache);
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::create_dir_all(&cache);
        let _ = std::fs::create_dir_all(&work);
        refresh_storage();
        st::toast("Temporary files removed.", "ok");
    });
    g.on_detect(|| detect_hw(true));
    g.on_nav_toggle(|i, on| {
        let Some((id, _)) = NAV.get(i as usize) else { return };
        let mut h = hidden();
        h.retain(|x| x != id);
        if !on {
            h.push(id.to_string());
        }
        put("nav_hidden", &h.join(","));
        nav_items();
        crate::build_nav();
    });
    g.on_dep(|what| {
        let ui_ = st::ui();
    let g = ui_.global::<Set>();
        g.set_dep_busy(true);
        g.set_dep_msg(ss("Working…"));
        let ch = if setting("ytdlp_channel", "0") == "1" { "nightly" } else { "stable" }.to_string();
        std::thread::spawn(move || {
            let r = match what.as_str() {
                "ytdlp-update" => ytdlp::update(&ch),
                "ytdlp-rollback" => ytdlp::rollback(),
                "ffmpeg-update" => upd::update_ffmpeg(&mut |_| {}),
                "ffmpeg-rollback" => upd::rollback_ffmpeg(),
                "ffmpeg-reset" => upd::reset_ffmpeg(),
                _ => Ok(String::new()),
            };
            st::post(move || {
                let ui_ = st::ui();
    let g = ui_.global::<Set>();
                g.set_dep_busy(false);
                g.set_dep_msg(ss(match &r {
                    Ok(m) => m.clone(),
                    Err(e) => e.clone(),
                }));
                refresh_deps();
                crate::tools::dl_engine_version();
                if what.starts_with("ffmpeg") {
                    detect_hw(false);
                }
            });
        });
    });
    g.on_check_updates(|| check_updates(false));
    g.on_install_update(|| {
        let Some(rel) = with(|s| s.upd.clone()) else { return };
        let dir = with(|s| s.cache.join("update"));
        st::ui().global::<Set>().set_upd_msg(ss("Downloading and verifying the installer…"));
        std::thread::spawn(move || {
            let r = upd::fetch_app(&rel, &dir);
            st::post(move || match r {
                Ok(p) => {
                    st::confirm("The installer is downloaded and its checksum is verified. Close MURAYON Media and install now? Unfinished jobs resume after the update.", "Install", move |ok| {
                        if ok {
                            if opener::open(&p).is_ok() {
                                crate::quit();
                            }
                        }
                    });
                }
                Err(e) => st::ui().global::<Set>().set_upd_msg(ss(e)),
            });
        });
    });
    g.on_export_settings(|| {
        if let Some(p) = rfd::FileDialog::new().set_file_name("MURAYON Media settings.json").add_filter("JSON", &["json"]).save_file() {
            let r = st::db(|d| d.export_settings()).map_err(|e| e.to_string()).and_then(|t| std::fs::write(&p, t).map_err(|e| e.to_string()));
            match r {
                Ok(_) => st::toast("Settings exported.", "ok"),
                Err(e) => st::toast(e, "err"),
            }
        }
    });
    g.on_import_settings(|| {
        if let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| st::db(|d| d.import_settings(&t)).map_err(|e| e.to_string())) {
                Ok(n) => {
                    load();
                    crate::screens::set_dirs();
                    crate::build_nav();
                    st::toast(format!("Restored {n} settings."), "ok");
                }
                Err(e) => st::toast(format!("Couldn't restore settings: {e}"), "err"),
            }
        }
    });
    g.on_open_logs(|| {
        let p = with(|s| s.logs.clone());
        let _ = opener::open(&p);
    });
    g.on_copy_diag(|| {
        let d = diagnostics();
        if arboard::Clipboard::new().and_then(|mut c| c.set_text(d)).is_ok() {
            st::toast("Diagnostics copied.", "ok");
        }
    });
    g.on_refresh_log(|| st::ui().global::<Set>().set_log(ss(read_log())));
    g.on_set_shell(|k, on| {
        match crate::win::set_shell(&k, on) {
            Ok(_) => st::toast(if on { "Added to Windows." } else { "Removed from Windows." }, "ok"),
            Err(e) => st::toast(e, "err"),
        }
        shell_items();
    });
    g.set_log(ss(read_log()));
    let _ = g.get_nav_items().row_count();
}

pub fn load_dirs() {
    let ui_ = st::ui();
    let g = ui_.global::<Set>();
    g.set_out_dir(ss(st::disp(&st::out_dir(""))));
    g.set_tool_dirs(st::model(tool_dirs()));
    crate::screens::set_dirs();
}
