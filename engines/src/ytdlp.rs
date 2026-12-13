//! yt-dlp: URL analysis, downloads with progress, self-update with rollback.
//! Only content the user is authorized to download. No DRM circumvention: yt-dlp refuses DRM
//! streams and we pass no options that bypass access controls.

use crate::ff::{Ctl, Outcome, Prog};
use crate::{bins, proc};
use mm_core::job::DlReq;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Fmt {
    #[serde(default)]
    pub format_id: String,
    #[serde(default)]
    pub ext: String,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub vcodec: Option<String>,
    #[serde(default)]
    pub acodec: Option<String>,
    #[serde(default)]
    pub filesize: Option<f64>,
    #[serde(default)]
    pub filesize_approx: Option<f64>,
    #[serde(default)]
    pub tbr: Option<f64>,
    #[serde(default)]
    pub abr: Option<f64>,
    #[serde(default)]
    pub format_note: Option<String>,
    #[serde(default)]
    pub dynamic_range: Option<String>,
}

impl Fmt {
    pub fn has_v(&self) -> bool {
        self.vcodec.as_deref().map(|v| v != "none").unwrap_or(false)
    }
    pub fn has_a(&self) -> bool {
        self.acodec.as_deref().map(|v| v != "none").unwrap_or(false)
    }
    pub fn size(&self) -> Option<f64> {
        self.filesize.or(self.filesize_approx)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub extractor_key: Option<String>,
    #[serde(default)]
    pub webpage_url: Option<String>,
    #[serde(default)]
    pub formats: Vec<Fmt>,
    #[serde(default)]
    pub subtitles: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub automatic_captions: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub chapters: Option<Vec<serde_json::Value>>,
    #[serde(rename = "_type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub entries: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub playlist_count: Option<u64>,
    #[serde(default)]
    pub is_live: Option<bool>,
}

impl Info {
    pub fn is_playlist(&self) -> bool {
        self.kind.as_deref() == Some("playlist")
    }
    /// Video heights that really exist for this source, highest first.
    pub fn heights(&self) -> Vec<u32> {
        let mut h: Vec<u32> = self.formats.iter().filter(|f| f.has_v()).filter_map(|f| f.height).filter(|h| *h > 0).collect();
        h.sort_unstable_by(|a, b| b.cmp(a));
        h.dedup();
        h
    }
    pub fn author(&self) -> String {
        self.uploader.clone().or_else(|| self.channel.clone()).unwrap_or_default()
    }
    pub fn site(&self) -> String {
        self.extractor_key.clone().unwrap_or_default()
    }
    /// Best size estimate for a given height (video + best audio).
    pub fn size_for(&self, height: u32, audio_only: bool) -> Option<f64> {
        let ba = self.formats.iter().filter(|f| f.has_a() && !f.has_v()).filter_map(|f| f.size()).fold(None, |m: Option<f64>, s| Some(m.map_or(s, |m| m.max(s))));
        if audio_only {
            return ba;
        }
        let v = self.formats.iter().filter(|f| f.has_v() && f.height == Some(height)).filter_map(|f| f.size()).fold(None, |m: Option<f64>, s| Some(m.map_or(s, |m| m.max(s))))?;
        Some(v + ba.unwrap_or(0.0))
    }
}

/// Only http(s) URLs, no credentials embedded, no local files.
pub fn check_url(u: &str) -> Result<String, String> {
    let u = u.trim();
    if u.is_empty() {
        return Err("Paste a link first.".into());
    }
    let lower = u.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Only http and https links are supported.".into());
    }
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("The link contains spaces or control characters.".into());
    }
    let host = u.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
    if host.contains('@') {
        return Err("Links with embedded usernames or passwords aren't accepted.".into());
    }
    if host.is_empty() || !host.contains('.') && !host.starts_with('[') {
        return Err("That doesn't look like a web address.".into());
    }
    Ok(u.to_string())
}

fn base(bin: &Path) -> std::process::Command {
    let mut c = proc::bg(bin);
    // Ignore user config files: they could add --exec or other options we don't allow.
    c.args(["--ignore-config", "--no-warnings", "--no-color"]);
    c.env("PYTHONIOENCODING", "utf-8");
    c
}

pub fn version() -> String {
    bins::ytdlp().ok().and_then(|b| proc::output(proc::cmd(&b).arg("--version")).ok()).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn analyze(url: &str, playlist: bool) -> Result<Info, String> {
    let url = check_url(url)?;
    let bin = bins::ytdlp()?;
    let mut c = base(&bin);
    c.arg("-J");
    if playlist {
        c.arg("--flat-playlist");
    } else {
        c.arg("--no-playlist");
    }
    c.arg("--").arg(&url);
    let out = proc::output(&mut c).map_err(|e| friendly(&e))?;
    serde_json::from_str::<Info>(&out).map_err(|e| format!("Unexpected response from yt-dlp: {e}"))
}

/// Fetch the thumbnail as PNG into `dir`, returns the path.
pub fn thumb(url: &str, dir: &Path) -> Option<PathBuf> {
    let bin = bins::ytdlp().ok()?;
    let ff = bins::ffmpeg().ok()?;
    let _ = std::fs::create_dir_all(dir);
    let mut c = base(&bin);
    c.args(["--skip-download", "--no-playlist", "--write-thumbnail", "--convert-thumbnails", "png", "--ffmpeg-location"]).arg(ff.parent().unwrap_or(Path::new("."))).arg("-P").arg(dir).args(["-o", "thumb.%(ext)s", "--"]).arg(url);
    proc::output(&mut c).ok()?;
    let p = dir.join("thumb.png");
    p.is_file().then_some(p)
}

fn friendly(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("winerror 448") || l.contains("untrusted mount point") {
        "Windows blocked yt-dlp from reading a folder on your PATH (an untrusted link). Restart MURAYON Media; if it continues, remove that folder from PATH.".into()
    } else if l.contains("drm") {
        "This media is DRM-protected and can't be downloaded.".into()
    } else if l.contains("sign in") || l.contains("login") || l.contains("private") || l.contains("members-only") {
        "This media needs an account that has access to it. If it's yours, enable browser cookies for this download in Settings › Downloads.".into()
    } else if l.contains("unsupported url") {
        "This site isn't supported by the downloader.".into()
    } else if l.contains("unable to download webpage") || l.contains("getaddrinfo") || l.contains("timed out") || l.contains("network") {
        "Couldn't reach the site. Check your connection and try again.".into()
    } else if l.contains("not available") || l.contains("removed") || l.contains("404") {
        "This media isn't available. It may have been removed or restricted in your region.".into()
    } else {
        let line = e.lines().rev().find(|l| l.contains("ERROR")).unwrap_or(e).replace("ERROR: ", "");
        if line.trim().is_empty() { "yt-dlp failed without an error message.".into() } else { line }
    }
}

fn args(r: &DlReq, url: &str, dir: &Path, ffdir: &Path, archive: Option<&Path>) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    let s = |v: &str| v.to_string();
    a.extend([s("--newline"), s("--progress"), s("--progress-template"), s("download:MMP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s %(progress.fragment_index)s %(progress.fragment_count)s")]);
    a.extend([s("--print"), s("after_move:MMFILE %(filepath)s")]);
    a.extend([s("--retries"), s("10"), s("--fragment-retries"), s("10"), s("--continue"), s("--no-overwrites")]);
    a.extend([s("--ffmpeg-location"), ffdir.to_string_lossy().into_owned()]);
    a.extend([s("-P"), dir.to_string_lossy().into_owned()]);
    if cfg!(windows) {
        a.push(s("--windows-filenames"));
    }
    let tpl = if r.tpl.trim().is_empty() { "%(title).150B [%(id)s].%(ext)s".to_string() } else { r.tpl.clone() };
    a.extend([s("-o"), if r.playlist && !tpl.contains('/') { format!("%(playlist_title,playlist_id|Downloads).80B/{tpl}") } else { tpl }]);
    a.push(if r.playlist { s("--yes-playlist") } else { s("--no-playlist") });
    if !r.limit.trim().is_empty() {
        a.extend([s("-r"), r.limit.trim().to_string()]);
    }
    if r.audio {
        a.extend([s("-f"), if r.fid.is_empty() { s("ba/b") } else { r.fid.clone() }, s("-x")]);
        let f = r.fmt.as_str();
        if !f.is_empty() && f != "best" {
            a.extend([s("--audio-format"), f.to_string()]);
            if !matches!(f, "wav" | "flac" | "alac") {
                a.extend([s("--audio-quality"), if r.akbps > 0 { format!("{}K", r.akbps) } else { s("0") }]);
            }
        }
    } else {
        let h = r.height;
        let sel = if !r.fid.is_empty() {
            format!("{}+ba/{}", r.fid, r.fid)
        } else if h > 0 {
            format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
        } else {
            s("bv*+ba/b")
        };
        a.extend([s("-f"), sel]);
        let fmt = if r.fmt.is_empty() { "mp4" } else { r.fmt.as_str() };
        let sort = match fmt {
            "mp4" => "vcodec:h264,acodec:aac",
            "webm" => "vcodec:vp9,acodec:opus",
            _ => "",
        };
        let mut srt = String::new();
        if h > 0 {
            srt.push_str(&format!("res:{h}"));
        }
        if !sort.is_empty() {
            if !srt.is_empty() {
                srt.push(',');
            }
            srt.push_str(sort);
        }
        if !srt.is_empty() {
            a.extend([s("-S"), srt]);
        }
        a.extend([s("--merge-output-format"), fmt.to_string()]);
        if fmt == "mp4" {
            a.extend([s("--remux-video"), s("mp4")]);
        }
    }
    if r.subs || r.auto_subs {
        if r.subs {
            a.push(s("--write-subs"));
        }
        if r.auto_subs {
            a.push(s("--write-auto-subs"));
        }
        a.extend([s("--sub-langs"), if r.sub_langs.trim().is_empty() { s("en.*,en") } else { r.sub_langs.trim().to_string() }, s("--convert-subs"), s("srt")]);
        if !r.audio {
            a.push(s("--embed-subs"));
        }
    }
    if r.thumb {
        a.extend([s("--write-thumbnail"), s("--convert-thumbnails"), s("jpg")]);
    }
    if r.embed_thumb {
        a.push(s("--embed-thumbnail"));
    }
    if r.meta {
        a.push(s("--embed-metadata"));
    }
    if r.chapters {
        a.push(s("--embed-chapters"));
    }
    if r.split_chapters {
        a.extend([s("--split-chapters"), s("-o"), s("chapter:%(title).100B/%(section_number)03d %(section_title).100B.%(ext)s")]);
    }
    if !r.cookies_browser.is_empty() {
        a.extend([s("--cookies-from-browser"), r.cookies_browser.clone()]);
    }
    if let Some(ar) = archive {
        a.extend([s("--download-archive"), ar.to_string_lossy().into_owned()]);
    }
    a.push(s("--"));
    a.push(url.to_string());
    a
}

/// Download. Returns the final file paths yt-dlp reported.
pub fn download(url: &str, r: &DlReq, dir: &Path, archive: Option<&Path>, ctl: &Ctl, on: &mut dyn FnMut(&Prog)) -> (Outcome, Vec<PathBuf>) {
    let url = match check_url(url) {
        Ok(u) => u,
        Err(e) => return (Outcome::Err(e), vec![]),
    };
    let (bin, ff) = match (bins::ytdlp(), bins::ffmpeg()) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return (Outcome::Err(e), vec![]),
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return (Outcome::Err(format!("Couldn't create the destination folder: {e}")), vec![]);
    }
    let ffdir = ff.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut c = base(&bin);
    c.args(args(r, &url, dir, &ffdir, archive)).current_dir(dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => return (Outcome::Err(format!("Couldn't start yt-dlp: {e}")), vec![]),
    };
    let err = Arc::new(Mutex::new(String::new()));
    let eb = err.clone();
    let mut se = child.stderr.take().unwrap();
    let et = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        *eb.lock().unwrap() = s;
    });
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let so = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for l in BufReader::new(so).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let mut files = vec![];
    let mut p = Prog { stage: "Starting".into(), ..Default::default() };
    on(&p);
    let mut part = 0u32;
    let mut last_done = 0u64;
    loop {
        if ctl.canceled() || ctl.paused() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = et.join();
            return (Outcome::Canceled, files);
        }
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(l) => {
                if let Some(rest) = l.strip_prefix("MMP ") {
                    let f: Vec<&str> = rest.split(' ').collect();
                    let n = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
                    let done = n(0).unwrap_or(0.0);
                    if (done as u64) < last_done / 2 {
                        part += 1;
                    }
                    last_done = done as u64;
                    let total = n(1).or(n(2));
                    if let Some(t) = total.filter(|t| *t > 0.0) {
                        p.pct = ((done / t) * 100.0).clamp(0.0, 100.0) as f32;
                    } else if let (Some(i), Some(cnt)) = (n(5), n(6)) {
                        p.pct = (i / cnt.max(1.0) * 100.0) as f32;
                    }
                    p.speed = n(3).unwrap_or(0.0) as f32;
                    p.eta = n(4).unwrap_or(0.0);
                    p.bytes = done as u64;
                    p.stage = if r.audio || part == 0 { "Downloading".into() } else { format!("Downloading part {}", part + 1) };
                    on(&p);
                } else if let Some(fp) = l.strip_prefix("MMFILE ") {
                    files.push(PathBuf::from(fp.trim()));
                    p.stage = "Saved".into();
                    on(&p);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if p.pct >= 99.9 && p.stage.starts_with("Downloading") {
                    p.stage = "Processing".into();
                    on(&p);
                }
                if let Ok(Some(_)) = child.try_wait() {
                    // Drain anything left.
                    while let Ok(l) = rx.recv_timeout(Duration::from_millis(100)) {
                        if let Some(fp) = l.strip_prefix("MMFILE ") {
                            files.push(PathBuf::from(fp.trim()));
                        }
                    }
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let st = child.wait();
    let _ = et.join();
    let e = err.lock().unwrap().clone();
    match st {
        Ok(s) if s.success() => {
            if files.is_empty() && e.contains("has already been recorded in the archive") {
                return (Outcome::Err("Already downloaded (found in the download archive).".into()), files);
            }
            (Outcome::Ok, files)
        }
        _ => (Outcome::Err(friendly(&e)), files),
    }
}

/// Self-update with a copy kept for rollback. yt-dlp verifies the release checksums itself.
pub fn update(channel: &str) -> Result<String, String> {
    let bin = bins::ytdlp()?;
    let data = bins::get().data.join("engines");
    if !bin.starts_with(&data) {
        return Err("The active yt-dlp isn't in MURAYON Media's engine folder, so it can't be updated here.".into());
    }
    let prev = data.join(bins::exe("yt-dlp.prev"));
    std::fs::copy(&bin, &prev).map_err(|e| format!("Couldn't back up yt-dlp: {e}"))?;
    let before = version();
    let mut c = proc::cmd(&bin);
    c.args(["--ignore-config", "--update-to", if channel == "nightly" { "nightly" } else { "stable" }]);
    match proc::output(&mut c) {
        Ok(o) => {
            let after = version();
            if after.is_empty() {
                let _ = std::fs::copy(&prev, &bin);
                return Err("The updated yt-dlp didn't start, so the previous version was restored.".into());
            }
            if after == before {
                Ok(format!("yt-dlp {after} is up to date."))
            } else {
                let _ = o;
                Ok(format!("Updated yt-dlp from {before} to {after}."))
            }
        }
        Err(e) => {
            let _ = std::fs::copy(&prev, &bin);
            Err(format!("Update failed; kept {before}. {e}"))
        }
    }
}

pub fn rollback() -> Result<String, String> {
    let bin = bins::ytdlp()?;
    let prev = bins::get().data.join("engines").join(bins::exe("yt-dlp.prev"));
    if !prev.is_file() {
        return Err("There's no previous yt-dlp version to roll back to.".into());
    }
    std::fs::copy(&prev, &bin).map_err(|e| e.to_string())?;
    Ok(format!("Rolled back to yt-dlp {}.", version()))
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn urls() {
        assert!(check_url("https://www.youtube.com/watch?v=x").is_ok());
        assert!(check_url("file:///C:/x").is_err());
        assert!(check_url("https://user:pw@host.com/x").is_err());
        assert!(check_url("https://a b.com").is_err());
    }
    #[test]
    fn builds_args() {
        let r = DlReq { height: 1080, fmt: "mp4".into(), meta: true, ..Default::default() };
        let a = args(&r, "https://x.com/v", Path::new("/tmp"), Path::new("/usr/bin"), None);
        let j = a.join(" ");
        assert!(j.contains("bv*[height<=1080]+ba"));
        assert!(j.contains("--merge-output-format mp4"));
        assert!(j.ends_with("-- https://x.com/v"));
        let r = DlReq { audio: true, fmt: "mp3".into(), akbps: 192, ..Default::default() };
        let j = args(&r, "https://x.com/v", Path::new("/tmp"), Path::new("/usr/bin"), None).join(" ");
        assert!(j.contains("-x --audio-format mp3 --audio-quality 192K"));
    }
}
