//! Platform integration: Windows taskbar progress, notifications, tray, drag-out,
//! Explorer context menu, file associations, title bar theme and Mica.
//! Everything degrades to a no-op on other platforms.

use crate::Main;
#[allow(unused_imports)]
use slint::ComponentHandle;

#[allow(dead_code)]
pub const AUMID: &str = "MURAYON.Media";

#[cfg(windows)]
fn hwnd(ui: &Main) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _)),
        _ => None,
    })?
}

pub fn init_process() {
    #[cfg(windows)]
    unsafe {
        use windows::core::HSTRING;
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID));
    }
}

/// Taskbar button progress. `None` clears it.
pub fn taskbar(ui: &Main, pct: Option<f64>, error: bool) {
    #[cfg(windows)]
    {
        use std::cell::RefCell;
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL};
        thread_local! {
            static TB: RefCell<Option<ITaskbarList3>> = const { RefCell::new(None) };
            static LAST: RefCell<(i32, bool)> = const { RefCell::new((-2, false)) };
        }
        if !crate::prefs::on("taskbar", true) {
            return;
        }
        let key = (pct.map(|p| (p * 100.0) as i32).unwrap_or(-1), error);
        if LAST.with(|l| *l.borrow() == key) {
            return;
        }
        LAST.with(|l| *l.borrow_mut() = key);
        let Some(h) = hwnd(ui) else { return };
        TB.with(|tb| unsafe {
            if tb.borrow().is_none() {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                if let Ok(t) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None::<&windows::core::IUnknown>, CLSCTX_INPROC_SERVER) {
                    let _ = t.HrInit();
                    *tb.borrow_mut() = Some(t);
                }
            }
            if let Some(t) = tb.borrow().as_ref() {
                match pct {
                    Some(p) => {
                        let _ = t.SetProgressState(h, if error { TBPF_ERROR } else { TBPF_NORMAL });
                        let _ = t.SetProgressValue(h, (p.clamp(0.0, 1.0) * 1000.0) as u64, 1000);
                    }
                    None => {
                        let _ = t.SetProgressState(h, TBPF_NOPROGRESS);
                    }
                }
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (ui, pct, error);
}

pub fn notify(title: &str, body: &str) {
    let (t, b) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&t).body(&b).appname("MURAYON Media");
        #[cfg(windows)]
        n.app_id(AUMID);
        let _ = n.show();
    });
}

pub fn system_dark(ui: &Main) -> bool {
    use slint::winit_030::{winit, WinitWindowAccessor};
    ui.window().with_winit_window(|w| w.theme().map(|t| t == winit::window::Theme::Dark)).flatten().unwrap_or(true)
}

pub fn title_theme(ui: &Main, dark: bool) {
    use slint::winit_030::{winit, WinitWindowAccessor};
    ui.window().with_winit_window(|w| w.set_theme(Some(if dark { winit::window::Theme::Dark } else { winit::window::Theme::Light })));
}

/// Window attributes hook: Mica backdrop on Windows 11 when enabled.
pub fn attrs(glass: bool) -> impl Fn(slint::winit_030::winit::window::WindowAttributes) -> slint::winit_030::winit::window::WindowAttributes {
    move |a| {
        #[cfg(windows)]
        {
            use slint::winit_030::winit::platform::windows::{BackdropType, WindowAttributesExtWindows};
            if glass {
                return a.with_transparent(true).with_system_backdrop(BackdropType::MainWindow);
            }
            a
        }
        #[cfg(not(windows))]
        {
            let _ = glass;
            a
        }
    }
}

// ---------------------------------------------------------------- Drag out

pub fn drag_out(ui: &Main, path: &str) {
    #[cfg(windows)]
    {
        use slint::winit_030::WinitWindowAccessor;
        let p = std::path::PathBuf::from(path);
        if !p.exists() {
            return;
        }
        let icon = include_bytes!("../../../assets/brand/icon_64.png").to_vec();
        ui.window().with_winit_window(|w| {
            let _ = drag::start_drag(w, drag::DragItem::Files(vec![p]), drag::Image::Raw(icon), |_, _| {}, drag::Options::default());
        });
    }
    #[cfg(not(windows))]
    let _ = (ui, path);
}

// ---------------------------------------------------------------- Tray

#[cfg(windows)]
mod tray_impl {
    use std::cell::RefCell;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct T {
        _icon: TrayIcon,
        open: MenuItem,
        hold: MenuItem,
        quit: MenuItem,
    }

    thread_local! {
        pub static TRAY: RefCell<Option<T>> = const { RefCell::new(None) };
    }

    pub fn make() -> Option<T> {
        let img = image::load_from_memory(include_bytes!("../../../assets/brand/icon_32.png")).ok()?.into_rgba8();
        let (w, h) = img.dimensions();
        let icon = tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?;
        let open = MenuItem::new("Open MURAYON Media", true, None);
        let hold = MenuItem::new("Pause queue", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append(&open).ok()?;
        menu.append(&hold).ok()?;
        menu.append(&quit).ok()?;
        let i = TrayIconBuilder::new().with_tooltip("MURAYON Media").with_icon(icon).with_menu(Box::new(menu)).build().ok()?;
        Some(T { _icon: i, open, hold, quit })
    }

    pub fn poll() -> Option<&'static str> {
        let mut out = None;
        while let Ok(e) = MenuEvent::receiver().try_recv() {
            TRAY.with(|t| {
                if let Some(t) = t.borrow().as_ref() {
                    if e.id == *t.open.id() {
                        out = Some("open");
                    } else if e.id == *t.hold.id() {
                        out = Some("hold");
                    } else if e.id == *t.quit.id() {
                        out = Some("quit");
                    }
                }
            });
        }
        while let Ok(e) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick { .. } = e {
                out = Some("open");
            }
        }
        out
    }

    pub fn label(held: bool) {
        TRAY.with(|t| {
            if let Some(t) = t.borrow().as_ref() {
                t.hold.set_text(if held { "Resume queue" } else { "Pause queue" });
            }
        });
    }
}

pub fn tray(on: bool) {
    #[cfg(windows)]
    tray_impl::TRAY.with(|t| {
        let mut t = t.borrow_mut();
        if on && t.is_none() {
            *t = tray_impl::make();
        } else if !on {
            *t = None;
        }
    });
    #[cfg(not(windows))]
    let _ = on;
}

pub fn tray_active() -> bool {
    #[cfg(windows)]
    return tray_impl::TRAY.with(|t| t.borrow().is_some());
    #[cfg(not(windows))]
    false
}

/// Returns a tray menu action if one was chosen.
pub fn tray_poll(held: bool) -> Option<&'static str> {
    #[cfg(windows)]
    {
        tray_impl::label(held);
        return tray_impl::poll();
    }
    #[cfg(not(windows))]
    {
        let _ = held;
        None
    }
}

// ---------------------------------------------------------------- Explorer integration (per-user, HKCU)

#[cfg(windows)]
const VERBS: [(&str, &str, &str); 4] = [("MURAYON.Convert", "Convert with MURAYON Media", "--convert"), ("MURAYON.Compress", "Compress with MURAYON Media", "--compress"), ("MURAYON.ExtractAudio", "Extract audio with MURAYON Media", "--extract-audio"), ("MURAYON.Inspect", "Inspect media information", "--inspect")];

#[cfg(windows)]
fn media_exts() -> Vec<&'static str> {
    let mut v: Vec<&str> = mm_core::fmt::VIDEO_IN.iter().chain(mm_core::fmt::AUDIO_IN).chain(mm_core::fmt::IMAGE_IN).copied().collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(windows)]
fn reg(args: &[&str]) -> Result<String, String> {
    mm_engines::proc::output(mm_engines::proc::cmd(std::path::Path::new("reg")).args(args))
}

pub fn shell_state() -> Vec<(String, bool)> {
    #[cfg(windows)]
    {
        let mut out = vec![];
        for (key, label, _) in VERBS {
            let ok = reg(&["query", &format!("HKCU\\Software\\Classes\\SystemFileAssociations\\.mp4\\shell\\{key}")]).is_ok();
            out.push((label.to_string(), ok));
        }
        let assoc = reg(&["query", "HKCU\\Software\\Classes\\.mp4\\OpenWithProgids", "/v", "MURAYON.Media.File"]).is_ok();
        out.push(("Show in \"Open with\" for media files".to_string(), assoc));
        return out;
    }
    #[cfg(not(windows))]
    vec![]
}

pub fn set_shell(label: &str, on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_string_lossy().to_string();
        if let Some((key, text, flag)) = VERBS.iter().find(|v| v.1 == label) {
            for ext in media_exts() {
                let base = format!("HKCU\\Software\\Classes\\SystemFileAssociations\\.{ext}\\shell\\{key}");
                if on {
                    reg(&["add", &base, "/ve", "/d", text, "/f"])?;
                    reg(&["add", &base, "/v", "Icon", "/d", &format!("\"{exe}\",0"), "/f"])?;
                    reg(&["add", &format!("{base}\\command"), "/ve", "/d", &format!("\"{exe}\" {flag} \"%1\""), "/f"])?;
                } else {
                    let _ = reg(&["delete", &base, "/f"]);
                }
            }
            return Ok(());
        }
        // "Open with" association through a ProgID; it never takes over the default app.
        let prog = "HKCU\\Software\\Classes\\MURAYON.Media.File";
        if on {
            reg(&["add", prog, "/ve", "/d", "Media file", "/f"])?;
            reg(&["add", &format!("{prog}\\DefaultIcon"), "/ve", "/d", &format!("\"{exe}\",0"), "/f"])?;
            reg(&["add", &format!("{prog}\\shell\\open\\command"), "/ve", "/d", &format!("\"{exe}\" \"%1\""), "/f"])?;
            for ext in media_exts() {
                reg(&["add", &format!("HKCU\\Software\\Classes\\.{ext}\\OpenWithProgids"), "/v", "MURAYON.Media.File", "/t", "REG_NONE", "/f"])?;
            }
        } else {
            for ext in media_exts() {
                let _ = reg(&["delete", &format!("HKCU\\Software\\Classes\\.{ext}\\OpenWithProgids"), "/v", "MURAYON.Media.File", "/f"]);
            }
            let _ = reg(&["delete", prog, "/f"]);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (label, on);
        Err("Explorer integration is only available on Windows.".into())
    }
}

/// Bring the window to the front (used when another launch forwards files).
pub fn raise(ui: &Main) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = ui.show();
    ui.window().with_winit_window(|w| {
        w.set_minimized(false);
        w.focus_window();
    });
}

pub fn focused(ui: &Main) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| w.has_focus()).unwrap_or(false)
}
