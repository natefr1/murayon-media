//! Update checks and installs for the app, FFmpeg and presets.
//! Downloads use the system curl over HTTPS, and every executable is checked against a
//! published SHA-256 before it's used. Nothing installs without the user asking.

use crate::{bins, ff, proc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const APP_REPO: &str = "natefr1/murayon-media";
pub const FFMPEG_REPO: &str = "BtbN/FFmpeg-Builds";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

fn curl() -> Result<PathBuf, String> {
    which::which("curl").map_err(|_| "Updates need curl, which ships with Windows 10 and later.".into())
}

pub fn get_text(url: &str) -> Result<String, String> {
    let c = curl()?;
    proc::output(proc::cmd(&c).args(["-fsSL", "--proto", "=https", "--tlsv1.2", "--max-time", "30", "-H", "User-Agent: MURAYON-Media", url])).map_err(|e| format!("Couldn't reach the update server. {e}"))
}

pub fn get_file(url: &str, dst: &Path) -> Result<(), String> {
    let c = curl()?;
    proc::output(proc::bg(&c).args(["-fsSL", "--proto", "=https", "--tlsv1.2", "--retry", "3", "-H", "User-Agent: MURAYON-Media", "-o"]).arg(dst).arg(url)).map(|_| ()).map_err(|e| format!("Download failed. {e}"))
}

pub fn sha256(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn latest(repo: &str) -> Result<Release, String> {
    let t = get_text(&format!("https://api.github.com/repos/{repo}/releases/latest"))?;
    serde_json::from_str(&t).map_err(|e| format!("Unexpected release data: {e}"))
}

fn ver(s: &str) -> Vec<u32> {
    s.trim_start_matches('v').split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(remote: &str, local: &str) -> bool {
    ver(remote) > ver(local)
}

/// Returns the release when it's newer than this build.
pub fn check_app(current: &str) -> Result<Option<Release>, String> {
    let r = latest(APP_REPO)?;
    Ok(newer(&r.tag_name, current).then_some(r))
}

/// Download the installer and verify it against its .sha256 file. Returns the installer path.
pub fn fetch_app(r: &Release, dir: &Path) -> Result<PathBuf, String> {
    let exe = r.assets.iter().find(|a| a.name.ends_with(".exe") && a.name.contains("Setup")).ok_or("This release has no Windows installer.")?;
    let sum = r.assets.iter().find(|a| a.name == format!("{}.sha256", exe.name)).ok_or("This release has no checksum, so it won't be installed.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dst = dir.join(&exe.name);
    get_file(&exe.browser_download_url, &dst)?;
    let want = get_text(&sum.browser_download_url)?.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    let got = sha256(&dst)?;
    if want.len() != 64 || want != got {
        let _ = std::fs::remove_file(&dst);
        return Err("The installer's checksum didn't match, so it was deleted.".into());
    }
    Ok(dst)
}

/// Replace the FFmpeg engine with the latest verified build (Windows). Keeps the previous one for rollback.
pub fn update_ffmpeg(on: &mut dyn FnMut(&str)) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("On this platform, update FFmpeg with your package manager.".into());
    }
    let r = latest(FFMPEG_REPO)?;
    let zip = r
        .assets
        .iter()
        .find(|a| a.name.starts_with("ffmpeg-n") && a.name.contains("-win64-gpl-") && !a.name.contains("shared") && a.name.ends_with(".zip"))
        .ok_or("No suitable FFmpeg build was found in the latest release.")?;
    let sums = r.assets.iter().find(|a| a.name == "checksums.sha256").ok_or("The FFmpeg release has no checksums, so it won't be installed.")?;
    let eng = bins::get().data.join("engines");
    let work = eng.join("ffmpeg-dl");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    on("Downloading FFmpeg");
    let zp = work.join(&zip.name);
    get_file(&zip.browser_download_url, &zp)?;
    on("Verifying");
    let list = get_text(&sums.browser_download_url)?;
    let want = list.lines().find(|l| l.ends_with(&zip.name)).and_then(|l| l.split_whitespace().next()).unwrap_or("").to_ascii_lowercase();
    if want.len() != 64 || want != sha256(&zp)? {
        let _ = std::fs::remove_dir_all(&work);
        return Err("FFmpeg's checksum didn't match, so the download was discarded.".into());
    }
    on("Extracting");
    let tar = which::which("tar").map_err(|_| "Windows tar wasn't found.")?;
    proc::output(proc::cmd(&tar).arg("-xf").arg(&zp).arg("-C").arg(&work))?;
    let inner = std::fs::read_dir(&work).map_err(|e| e.to_string())?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.join("bin").join("ffmpeg.exe").is_file()).ok_or("The FFmpeg archive had an unexpected layout.")?;
    let test = ff::version(&inner.join("bin").join("ffmpeg.exe"));
    if test.is_empty() {
        return Err("The downloaded FFmpeg didn't start.".into());
    }
    let cur = eng.join("ffmpeg");
    let prev = eng.join("ffmpeg.prev");
    let _ = std::fs::remove_dir_all(&prev);
    if cur.exists() {
        std::fs::rename(&cur, &prev).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&inner, &cur).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&work);
    bins::scan(&bins::get().data);
    Ok(format!("FFmpeg updated to {test}."))
}

pub fn rollback_ffmpeg() -> Result<String, String> {
    let eng = bins::get().data.join("engines");
    let (cur, prev) = (eng.join("ffmpeg"), eng.join("ffmpeg.prev"));
    if !prev.is_dir() {
        return Err("There's no previous FFmpeg to roll back to. The version bundled with the app is used when no update is installed.".into());
    }
    let tmp = eng.join("ffmpeg.swap");
    let _ = std::fs::remove_dir_all(&tmp);
    if cur.exists() {
        std::fs::rename(&cur, &tmp).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&prev, &cur).map_err(|e| e.to_string())?;
    if tmp.exists() {
        let _ = std::fs::rename(&tmp, &prev);
    }
    bins::scan(&bins::get().data);
    Ok("Rolled back to the previous FFmpeg.".into())
}

/// Use the bundled FFmpeg again by removing downloaded ones.
pub fn reset_ffmpeg() -> Result<String, String> {
    let eng = bins::get().data.join("engines");
    let _ = std::fs::remove_dir_all(eng.join("ffmpeg"));
    bins::scan(&bins::get().data);
    Ok("Using the FFmpeg bundled with MURAYON Media.".into())
}

/// Fetch the latest preset pack; only accepted if it parses and its revision is higher.
pub fn update_presets(dst: &Path) -> Result<String, String> {
    let t = get_text(&format!("https://raw.githubusercontent.com/{APP_REPO}/main/presets/builtin.json"))?;
    let list = mm_core::preset::parse(&t).map_err(|e| e.to_string())?;
    let rev: u32 = list.iter().map(|p| p.rev).sum();
    let cur: u32 = mm_core::preset::builtins().iter().map(|p| p.rev).sum();
    let existing: u32 = std::fs::read_to_string(dst).ok().and_then(|s| mm_core::preset::parse(&s).ok()).map(|l| l.iter().map(|p| p.rev).sum()).unwrap_or(0);
    if rev <= cur.max(existing) {
        return Ok("Built-in presets are up to date.".into());
    }
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(dst, t).map_err(|e| e.to_string())?;
    Ok(format!("Updated {} built-in presets.", list.len()))
}

#[cfg(test)]
mod t {
    #[test]
    fn versions() {
        assert!(super::newer("v1.2.0", "1.1.9"));
        assert!(!super::newer("v1.0.0", "1.0.0"));
        assert!(super::newer("v0.10.0", "0.9.5"));
    }
}
