//! Child process helpers: no console windows, background priority, suspend/resume.

use std::path::Path;
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL: u32 = 0x0000_4000;

/// PATH without folders a child process may be refused entry to.
///
/// On Windows, folders reached through junctions or symlinks (for example app installers that
/// link their `bin` folder into place) can fail with "untrusted mount point" (error 448) when a
/// program such as yt-dlp scans PATH, which aborts it. Those entries, and missing folders, are left out.
pub fn safe_path() -> Option<&'static std::ffi::OsString> {
    static P: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let path = std::env::var_os("PATH")?;
        let keep: Vec<std::path::PathBuf> = std::env::split_paths(&path).filter(|d| usable(d)).collect();
        std::env::join_paths(keep).ok()
    })
    .as_ref()
}

fn usable(d: &Path) -> bool {
    if d.as_os_str().is_empty() || !d.is_dir() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE: u32 = 0x400;
        // Any linked folder on the way down makes the entry suspect.
        let mut cur = Some(d);
        while let Some(p) = cur {
            if p.parent().is_none() {
                break;
            }
            match std::fs::symlink_metadata(p) {
                Ok(m) if m.file_attributes() & REPARSE != 0 => return false,
                Err(_) => return false,
                _ => {}
            }
            cur = p.parent();
        }
    }
    std::fs::read_dir(d).is_ok()
}

fn base(bin: &Path, flags: u32) -> Command {
    let mut c = Command::new(bin);
    #[cfg(windows)]
    c.creation_flags(flags);
    #[cfg(not(windows))]
    let _ = flags;
    if let Some(p) = safe_path() {
        c.env("PATH", p);
    }
    c.stdin(Stdio::null());
    c
}

/// A command that never opens a console window and never goes through a shell.
pub fn cmd(bin: &Path) -> Command {
    #[cfg(windows)]
    return base(bin, CREATE_NO_WINDOW);
    #[cfg(not(windows))]
    base(bin, 0)
}

/// Same, at below-normal priority so the desktop stays responsive.
pub fn bg(bin: &Path) -> Command {
    #[cfg(windows)]
    return base(bin, CREATE_NO_WINDOW | BELOW_NORMAL);
    #[cfg(not(windows))]
    base(bin, 0)
}

/// Run to completion and capture stdout (and stderr on failure).
pub fn output(c: &mut Command) -> Result<String, String> {
    let o = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&o.stderr);
        Err(last_lines(&err, 6))
    }
}

pub fn last_lines(s: &str, n: usize) -> String {
    let v: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    v[v.len().saturating_sub(n)..].join("\n")
}

pub fn suspend(child: &Child) {
    #[cfg(windows)]
    win::threads(child.id(), true);
    #[cfg(unix)]
    {
        let _ = Command::new("kill").args(["-STOP", &child.id().to_string()]).status();
    }
}

pub fn resume(child: &Child) {
    #[cfg(windows)]
    win::threads(child.id(), false);
    #[cfg(unix)]
    {
        let _ = Command::new("kill").args(["-CONT", &child.id().to_string()]).status();
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME};

    pub fn threads(pid: u32, stop: bool) {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap == INVALID_HANDLE_VALUE {
                return;
            }
            let mut te: THREADENTRY32 = std::mem::zeroed();
            te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            if Thread32First(snap, &mut te) != 0 {
                loop {
                    if te.th32OwnerProcessID == pid {
                        let h = OpenThread(THREAD_SUSPEND_RESUME, 0, te.th32ThreadID);
                        if !h.is_null() {
                            if stop {
                                SuspendThread(h);
                            } else {
                                ResumeThread(h);
                            }
                            CloseHandle(h);
                        }
                    }
                    if Thread32Next(snap, &mut te) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
    }
}
