//! Queue jobs. Plain data so the queue can be saved and restored.

use crate::spec::{Conv, ImgOpts};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Waiting,
    Running,
    Paused,
    Done,
    Failed,
    Canceled,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Waiting => "Waiting",
            State::Running => "Running",
            State::Paused => "Paused",
            State::Done => "Done",
            State::Failed => "Failed",
            State::Canceled => "Canceled",
        }
    }
    pub fn open(self) -> bool {
        matches!(self, State::Waiting | State::Running | State::Paused)
    }
    pub fn parse(s: &str) -> State {
        match s {
            "running" => State::Running,
            "paused" => State::Paused,
            "done" => State::Done,
            "failed" => State::Failed,
            "canceled" => State::Canceled,
            _ => State::Waiting,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            State::Waiting => "waiting",
            State::Running => "running",
            State::Paused => "paused",
            State::Done => "done",
            State::Failed => "failed",
            State::Canceled => "canceled",
        }
    }
}

/// Work done before FFmpeg runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Pre {
    /// Rasterize an SVG to a PNG inside the job's temp dir.
    Svg { src: String, png: String, w: u32 },
    /// Write a text file (concat lists) inside the job's temp dir.
    File { name: String, body: String },
}

/// Work done after FFmpeg succeeds, on the temp output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Post {
    Dpi { dpi: u32 },
    Exif { src: String },
    /// Strip metadata from an image without re-encoding.
    Strip,
}

/// How to confirm the output is real before reporting success.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Check {
    /// Probe it and require these streams; duration within tolerance when > 0.
    Media { v: bool, a: bool, dur: f64 },
    /// Probe it as a single image.
    Image,
    /// Any non-empty file.
    #[default]
    File,
    /// A directory holding at least `min` files.
    Dir { min: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum DocOp {
    PdfToImg { src: String, fmt: String, dpi: u32, pages: String },
    ImgsToPdf { srcs: Vec<String>, page: String },
    TextToPdf { src: String, md: bool },
    Office { src: String },
    PdfText { src: String },
    Merge { srcs: Vec<String> },
    Split { src: String, every: u32 },
    Extract { src: String, pages: String },
    Compress { src: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Task {
    /// FFmpeg steps. Each step writes to `tmp` (or into the temp dir for multi-file outputs).
    Ff {
        steps: Vec<Vec<String>>,
        /// CPU-only steps to retry with when a hardware encoder fails.
        #[serde(default)]
        cpu: Vec<Vec<String>>,
        dur: f64,
        #[serde(default)]
        pre: Vec<Pre>,
        #[serde(default)]
        post: Vec<Post>,
        check: Check,
    },
    /// yt-dlp download; arguments are built by the downloader engine at run time.
    Dl { url: String, req: Box<DlReq> },
    Doc { op: DocOp },
}

/// What the user picked in the downloader.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DlReq {
    pub audio: bool,
    /// yt-dlp format id, or empty for best.
    pub fid: String,
    /// Max height for video ("best" when 0).
    pub height: u32,
    /// Output container for video (mp4, mkv, webm) or audio format (mp3, m4a, ...; "best" keeps the original).
    pub fmt: String,
    pub akbps: u32,
    pub subs: bool,
    pub auto_subs: bool,
    pub sub_langs: String,
    pub thumb: bool,
    pub embed_thumb: bool,
    pub meta: bool,
    pub chapters: bool,
    pub split_chapters: bool,
    pub playlist: bool,
    pub tpl: String,
    pub limit: String,
    pub cookies_browser: String,
    /// Optional conversion of the downloaded file.
    pub then: Option<Conv>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: i64,
    /// Which tool made it: video, audio, image, download, compress, edit, doc, metadata.
    pub tool: String,
    pub title: String,
    pub inp: String,
    /// Final output path (file or folder).
    pub out: String,
    /// Temp output path FFmpeg writes to.
    pub tmp: String,
    pub out_dir: bool,
    pub task: Option<Task>,
    pub state: State,
    pub prio: i32,
    pub tries: u32,
    pub err: String,
    pub notes: Vec<String>,
    pub created: i64,
    pub started: i64,
    pub ended: i64,
    pub in_size: u64,
    pub out_size: u64,
    pub hw: bool,
    pub enc: String,
    pub dims: String,
    pub preset: String,
    /// Live, not persisted meaningfully.
    pub pct: f32,
    pub stage: String,
    pub speed: String,
    pub eta: String,
    pub fps: f32,
    pub log: String,
}

#[allow(dead_code)]
fn _unused(_: ImgOpts) {}
