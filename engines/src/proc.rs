//! Child process helpers: no console windows, background priority, suspend/resume.

use std::path::Path;
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const BELOW_NORMAL: u32 = 0x0000_4000;

/// A command that never opens a console window and never goes through a shell.
pub fn cmd(bin: &Path) -> Command {
    let mut c = Command::new(bin);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c.stdin(Stdio::null());
    c
}

/// Same, at below-normal priority so the desktop stays responsive.
pub fn bg(bin: &Path) -> Command {
    let mut c = Command::new(bin);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
    c.stdin(Stdio::null());
    c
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
