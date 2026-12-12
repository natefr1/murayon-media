//! Locating engine binaries: user-updated copies first, then the ones shipped with the app, then PATH.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

#[derive(Clone, Debug, Default)]
pub struct Bins {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub ytdlp: Option<PathBuf>,
    /// Folder holding the pdfium library.
    pub pdfium: Option<PathBuf>,
    /// LibreOffice `soffice`, optional, for DOCX/HTML to PDF.
    pub soffice: Option<PathBuf>,
    /// Writable folder for updated engines.
    pub data: PathBuf,
}

static BINS: RwLock<Option<Bins>> = RwLock::new(None);

pub fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn app_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default()
}

fn find(name: &str, data: &Path) -> Option<PathBuf> {
    let file = exe(name);
    let cands = [data.join("engines").join(&file), data.join("engines").join("ffmpeg").join("bin").join(&file), app_dir().join("bin").join(&file), app_dir().join(&file)];
    cands.into_iter().find(|p| p.is_file()).or_else(|| which::which(name).ok())
}

fn find_soffice() -> Option<PathBuf> {
    if let Ok(p) = which::which("soffice") {
        return Some(p);
    }
    #[cfg(windows)]
    for base in [std::env::var("ProgramFiles").ok(), std::env::var("ProgramFiles(x86)").ok()].into_iter().flatten() {
        let p = Path::new(&base).join("LibreOffice").join("program").join("soffice.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let p = Path::new("/Applications/LibreOffice.app/Contents/MacOS/soffice");
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

fn pdfium_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

pub fn scan(data: &Path) -> Bins {
    let lib = pdfium_name();
    let pdfium = [data.join("engines"), app_dir().join("bin"), app_dir()].into_iter().find(|d| d.join(lib).is_file());
    let b = Bins { ffmpeg: find("ffmpeg", data), ffprobe: find("ffprobe", data), ytdlp: find("yt-dlp", data), pdfium, soffice: find_soffice(), data: data.to_path_buf() };
    *BINS.write().unwrap() = Some(b.clone());
    b
}

pub fn get() -> Bins {
    BINS.read().unwrap().clone().unwrap_or_default()
}

pub fn ffmpeg() -> Result<PathBuf, String> {
    get().ffmpeg.ok_or_else(|| "FFmpeg wasn't found. Reinstall MURAYON Media or set it up in Settings › Dependencies.".into())
}

pub fn ffprobe() -> Result<PathBuf, String> {
    get().ffprobe.ok_or_else(|| "FFprobe wasn't found. Reinstall MURAYON Media or set it up in Settings › Dependencies.".into())
}

pub fn ytdlp() -> Result<PathBuf, String> {
    get().ytdlp.ok_or_else(|| "yt-dlp wasn't found. Install it from Settings › Dependencies.".into())
}

/// Copy the bundled yt-dlp into the writable data folder so it can update itself without admin rights.
pub fn seed_ytdlp(data: &Path) {
    let dst = data.join("engines").join(exe("yt-dlp"));
    if dst.is_file() {
        return;
    }
    let src = app_dir().join("bin").join(exe("yt-dlp"));
    if src.is_file() {
        let _ = std::fs::create_dir_all(dst.parent().unwrap());
        let _ = std::fs::copy(&src, &dst);
    }
}

/// A system font FFmpeg's drawtext can use.
pub fn font() -> String {
    let cands: &[&str] = if cfg!(windows) {
        &["C:/Windows/Fonts/segoeuib.ttf", "C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/Supplemental/Arial.ttf", "/Library/Fonts/Arial.ttf"]
    } else {
        &["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf"]
    };
    cands.iter().find(|p| Path::new(p).is_file()).map(|s| s.to_string()).unwrap_or_default()
}
