//! What the user asked for. Everything here is plain data so it can be saved in presets and the queue.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Copy streams when nothing needs to change, otherwise encode.
    #[default]
    Auto,
    /// Copy only. Fails planning if a stream can't be copied.
    Copy,
    /// Always re-encode.
    Encode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Rate {
    /// Encoder default quality.
    #[default]
    Auto,
    /// Constant quality (CRF / CQ). Lower is better.
    Crf { q: u32 },
    /// Average bitrate in kbps. `cbr` pins min/max to the same value.
    Kbps { kbps: u32, cbr: bool },
    /// Fit the whole file into this many megabytes (MiB).
    Size { mb: f64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HwPref {
    #[default]
    Auto,
    Speed,
    Quality,
    Cpu,
    Nvenc,
    Qsv,
    Amf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VOpts {
    /// Encoder key from `fmt::VENC`, empty means the container default.
    pub enc: String,
    pub rate: Rate,
    /// 0 keeps the source dimension. One side 0 keeps aspect ratio.
    pub w: u32,
    pub h: u32,
    /// Never upscale when scaling down to a max height.
    pub fit: bool,
    pub scaler: String,
    /// 0 keeps the source frame rate.
    pub fps: f64,
    /// Encoder speed preset (e.g. medium, slow, p5).
    pub preset: String,
    pub profile: String,
    pub level: String,
    pub pix: String,
    pub bit10: bool,
    pub two_pass: bool,
    /// Keyframe interval in frames, 0 for encoder default.
    pub gop: u32,
    pub deint: bool,
    pub rotate: u32,
    pub hflip: bool,
    pub vflip: bool,
    /// HDR to SDR tone mapping.
    pub tonemap: bool,
    /// Display aspect ratio override such as "16:9".
    pub aspect: String,
    /// Target color space: "", "bt709", "bt2020", "bt601".
    pub color: String,
    /// Move the MP4 index to the front for streaming.
    pub faststart: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AOpts {
    pub enc: String,
    pub kbps: u32,
    pub rate: u32,
    pub ch: u32,
    pub depth: u32,
    /// EBU R128 loudness normalization target in LUFS, 0 disables.
    pub lufs: f64,
    /// Gain in dB.
    pub gain: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub cut_silence: bool,
    /// Source audio stream indexes (relative a:N) to keep, empty means the first one.
    pub tracks: Vec<u32>,
    pub all_tracks: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subs {
    pub drop: bool,
    /// Subtitle files to add as soft streams.
    pub add: Vec<String>,
    /// Subtitle file (or "#N" for source subtitle stream N) to burn into the picture.
    pub burn: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    /// Remove identifying metadata (tags, chapters titles, GPS, encoder strings).
    pub strip: bool,
    pub set: BTreeMap<String, String>,
    /// Cover image to embed.
    pub art: String,
    /// Remove existing cover art.
    pub drop_art: bool,
    pub drop_chapters: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    pub text: String,
    /// tl, tr, bl, br, c, top, bottom
    pub pos: String,
    pub size: u32,
    pub color: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub path: String,
    pub pos: String,
    /// Width as a fraction of video width.
    pub scale: f64,
    pub opacity: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub start: f64,
    /// 0 means until the end.
    pub end: f64,
    /// Cut on keyframes without re-encoding.
    pub lossless_trim: bool,
    pub crop: Option<Crop>,
    pub speed: f64,
    pub loops: u32,
    pub text: Option<Text>,
    pub mark: Option<Mark>,
    pub vfade_in: f64,
    pub vfade_out: f64,
    /// Replace the audio with this file.
    pub audio_from: String,
    pub mute: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gif {
    pub fps: f64,
    pub w: u32,
    pub colors: u32,
    pub dither: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conv {
    /// Output format key from `fmt::FMTS`.
    pub fmt: String,
    pub mode: Mode,
    pub v: VOpts,
    pub a: AOpts,
    pub no_video: bool,
    pub no_audio: bool,
    pub subs: Subs,
    pub meta: Meta,
    pub edit: Edit,
    pub gif: Gif,
    pub hw: HwPref,
    /// Extra validated arguments from Advanced mode, inserted before the output.
    pub extra: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImgOpts {
    pub fmt: String,
    /// 1-100, 0 for format default.
    pub quality: u32,
    pub lossless: bool,
    pub w: u32,
    pub h: u32,
    /// Percent scale, 0 to ignore.
    pub pct: u32,
    pub rotate: u32,
    pub hflip: bool,
    pub vflip: bool,
    pub crop: Option<Crop>,
    /// Fill transparency with this color ("#rrggbb"), empty keeps alpha when the format allows it.
    pub bg: String,
    pub keep_exif: bool,
    /// 0 leaves DPI unset.
    pub dpi: u32,
}

impl Conv {
    pub fn new(fmt: &str) -> Self {
        Conv { fmt: fmt.into(), v: VOpts { faststart: true, fit: true, ..Default::default() }, ..Default::default() }
    }
}
