//! Typed view of `ffprobe -print_format json -show_format -show_streams -show_chapters`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Probe {
    #[serde(default)]
    pub streams: Vec<Stream>,
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub chapters: Vec<Chapter>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Format {
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub format_name: String,
    #[serde(default)]
    pub format_long_name: String,
    #[serde(default)]
    pub duration: Option<String>,
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub bit_rate: Option<String>,
    #[serde(default)]
    pub nb_streams: u32,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stream {
    pub index: u32,
    #[serde(default)]
    pub codec_name: String,
    #[serde(default)]
    pub codec_long_name: String,
    #[serde(default)]
    pub codec_type: String,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub pix_fmt: Option<String>,
    #[serde(default)]
    pub color_space: Option<String>,
    #[serde(default)]
    pub color_transfer: Option<String>,
    #[serde(default)]
    pub color_primaries: Option<String>,
    #[serde(default)]
    pub field_order: Option<String>,
    #[serde(default)]
    pub r_frame_rate: Option<String>,
    #[serde(default)]
    pub avg_frame_rate: Option<String>,
    #[serde(default)]
    pub bit_rate: Option<String>,
    #[serde(default)]
    pub sample_rate: Option<String>,
    #[serde(default)]
    pub channels: Option<u32>,
    #[serde(default)]
    pub channel_layout: Option<String>,
    #[serde(default)]
    pub bits_per_raw_sample: Option<String>,
    #[serde(default)]
    pub sample_fmt: Option<String>,
    #[serde(default)]
    pub duration: Option<String>,
    #[serde(default)]
    pub nb_frames: Option<String>,
    #[serde(default)]
    pub disposition: BTreeMap<String, i32>,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
    #[serde(default)]
    pub side_data_list: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Chapter {
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub end_time: String,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
}

fn num(s: &Option<String>) -> Option<f64> {
    s.as_deref().and_then(|v| v.parse::<f64>().ok())
}

pub fn ratio(s: &str) -> Option<f64> {
    let mut it = s.split('/');
    let a: f64 = it.next()?.parse().ok()?;
    match it.next() {
        Some(b) => {
            let b: f64 = b.parse().ok()?;
            if b == 0.0 { None } else { Some(a / b) }
        }
        None => Some(a),
    }
}

impl Stream {
    pub fn is_video(&self) -> bool {
        // Cover art shows up as a video stream with the attached_pic disposition.
        self.codec_type == "video" && self.disposition.get("attached_pic").copied().unwrap_or(0) == 0
    }
    pub fn is_art(&self) -> bool {
        self.codec_type == "video" && self.disposition.get("attached_pic").copied().unwrap_or(0) == 1
    }
    pub fn is_audio(&self) -> bool {
        self.codec_type == "audio"
    }
    pub fn is_sub(&self) -> bool {
        self.codec_type == "subtitle"
    }
    pub fn fps(&self) -> Option<f64> {
        self.avg_frame_rate.as_deref().and_then(ratio).filter(|f| *f > 0.0).or_else(|| self.r_frame_rate.as_deref().and_then(ratio))
    }
    pub fn kbps(&self) -> Option<f64> {
        num(&self.bit_rate).map(|b| b / 1000.0)
    }
    pub fn rate(&self) -> Option<u32> {
        self.sample_rate.as_deref().and_then(|s| s.parse().ok())
    }
    pub fn depth(&self) -> Option<u32> {
        self.bits_per_raw_sample.as_deref().and_then(|s| s.parse().ok()).filter(|d| *d > 0).or_else(|| match self.sample_fmt.as_deref() {
            Some("s16") | Some("s16p") => Some(16),
            Some("s32") | Some("s32p") | Some("flt") | Some("fltp") => Some(32),
            Some("dbl") | Some("dblp") => Some(64),
            Some("u8") | Some("u8p") => Some(8),
            _ => None,
        })
    }
    pub fn hdr(&self) -> Option<&'static str> {
        match self.color_transfer.as_deref() {
            Some("smpte2084") => Some(if self.side_data_list.iter().any(|v| v.to_string().contains("DOVI")) { "Dolby Vision / PQ" } else { "HDR10 (PQ)" }),
            Some("arib-std-b67") => Some("HLG"),
            _ => None,
        }
    }
    pub fn ten_bit(&self) -> bool {
        self.pix_fmt.as_deref().map(|p| p.contains("10") || p.contains("12")).unwrap_or(false)
    }
    pub fn lang(&self) -> String {
        self.tags.get("language").cloned().unwrap_or_default()
    }
    pub fn title(&self) -> String {
        self.tags.get("title").cloned().unwrap_or_default()
    }
}

impl Probe {
    pub fn dur(&self) -> f64 {
        num(&self.format.duration)
            .or_else(|| self.streams.iter().filter_map(|s| num(&s.duration)).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b)))))
            .unwrap_or(0.0)
    }
    pub fn size(&self) -> u64 {
        self.format.size.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0)
    }
    pub fn kbps(&self) -> Option<f64> {
        num(&self.format.bit_rate).map(|b| b / 1000.0)
    }
    pub fn video(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.is_video())
    }
    pub fn audio(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.is_audio())
    }
    pub fn audios(&self) -> Vec<&Stream> {
        self.streams.iter().filter(|s| s.is_audio()).collect()
    }
    pub fn subs(&self) -> Vec<&Stream> {
        self.streams.iter().filter(|s| s.is_sub()).collect()
    }
    pub fn art(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.is_art())
    }
    pub fn tag(&self, k: &str) -> Option<&String> {
        self.format.tags.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).map(|(_, v)| v)
    }
    /// True when the source is a still image rather than a timed stream.
    pub fn still(&self) -> bool {
        let v = match self.video() {
            Some(v) => v,
            None => return false,
        };
        let one = v.nb_frames.as_deref().map(|n| n == "1").unwrap_or(false);
        let img_fmt = self.format.format_name.contains("pipe") || self.format.format_name.contains("image2");
        one || (img_fmt && self.dur() <= 0.05)
    }
    /// GPS coordinates when the container carries them (QuickTime / MP4 tags).
    pub fn gps(&self) -> Option<String> {
        self.tag("location").or_else(|| self.tag("com.apple.quicktime.location.ISO6709")).cloned()
    }
    pub fn camera(&self) -> Option<String> {
        let make = self.tag("com.apple.quicktime.make").or_else(|| self.tag("make"));
        let model = self.tag("com.apple.quicktime.model").or_else(|| self.tag("model"));
        match (make, model) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (Some(a), None) | (None, Some(a)) => Some(a.clone()),
            _ => None,
        }
    }
}

pub fn parse(json: &str) -> Result<Probe, serde_json::Error> {
    serde_json::from_str(json)
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn parses() {
        let j = r#"{"streams":[{"index":0,"codec_name":"h264","codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001","pix_fmt":"yuv420p10le","color_transfer":"smpte2084","disposition":{"attached_pic":0}},
            {"index":1,"codec_name":"aac","codec_type":"audio","sample_rate":"48000","channels":2,"sample_fmt":"fltp"}],
            "format":{"filename":"a.mp4","format_name":"mov,mp4","duration":"12.5","size":"1000","tags":{"title":"x"}}}"#;
        let p = parse(j).unwrap();
        assert_eq!(p.dur(), 12.5);
        let v = p.video().unwrap();
        assert!((v.fps().unwrap() - 29.97).abs() < 0.01);
        assert!(v.ten_bit());
        assert_eq!(v.hdr(), Some("HDR10 (PQ)"));
        assert_eq!(p.audio().unwrap().rate(), Some(48000));
        assert_eq!(p.tag("TITLE").unwrap(), "x");
    }
}
