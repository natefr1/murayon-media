//! Editor and utility operations that don't fit the single-file converter:
//! merging, splitting, frames, contact sheets, waveforms, subtitles and chapters.

use crate::job::{Check, Pre};
use crate::probe::Probe;

pub struct Op {
    pub steps: Vec<Vec<String>>,
    pub pre: Vec<Pre>,
    pub check: Check,
    pub dur: f64,
    /// The output is a folder of files.
    pub dir: bool,
}

fn head() -> Vec<String> {
    ["-hide_banner", "-nostdin", "-loglevel", "error", "-progress", "pipe:1", "-nostats"].iter().map(|s| s.to_string()).collect()
}

fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// Concat list line, escaped for the concat demuxer.
fn list_line(p: &str) -> String {
    format!("file '{}'\n", p.replace('\\', "/").replace('\'', "'\\''"))
}

/// Every frame (or `fps` frames per second) as numbered images into `dir`.
pub fn frames(inp: &str, dir: &str, fps: f64, ext: &str, start: f64, end: f64, dur: f64) -> Op {
    let mut a = head();
    if start > 0.0 {
        a.extend(v(&["-ss", &format!("{start:.3}")]));
    }
    a.extend(v(&["-i", inp]));
    if end > start {
        a.extend(v(&["-t", &format!("{:.3}", end - start)]));
    }
    if fps > 0.0 {
        a.extend(v(&["-vf", &format!("fps={fps}")]));
    }
    if ext == "jpg" {
        a.extend(v(&["-q:v", "2"]));
    }
    a.extend(v(&["-map", "0:v:0", &format!("{dir}/frame_%05d.{ext}")]));
    let len = if end > start { end - start } else { dur - start };
    Op { steps: vec![a], pre: vec![], check: Check::Dir { min: 1 }, dur: len.max(0.0), dir: true }
}

/// One frame at `t` seconds.
pub fn shot(inp: &str, out: &str, t: f64, w: u32) -> Vec<String> {
    let mut a = head();
    a.extend(v(&["-ss", &format!("{t:.3}"), "-i", inp, "-map", "0:v:0", "-frames:v", "1"]));
    if w > 0 {
        a.extend(v(&["-vf", &format!("scale={w}:-2:flags=bicubic")]));
    }
    if out.ends_with(".jpg") {
        a.extend(v(&["-q:v", "3"]));
    }
    a.extend(v(&["-update", "1", "-y", out]));
    a
}

/// Contact sheet of `cols`×`rows` evenly spaced thumbnails.
pub fn sheet(inp: &str, out: &str, dur: f64, cols: u32, rows: u32, w: u32) -> Op {
    let n = (cols * rows).max(1) as f64;
    let rate = if dur > 0.0 { n / dur } else { 1.0 };
    let mut a = head();
    a.extend(v(&["-i", inp, "-map", "0:v:0", "-vf", &format!("fps={rate:.6},scale={w}:-2:flags=bicubic,tile={cols}x{rows}:padding=4:margin=4:color=0x121315"), "-frames:v", "1", "-update", "1", "-f", "image2", "-n", out]));
    Op { steps: vec![a], pre: vec![], check: Check::Image, dur, dir: false }
}

/// Waveform image for previews.
pub fn wave(inp: &str, out: &str, w: u32, h: u32, color: &str) -> Vec<String> {
    let mut a = head();
    a.extend(v(&["-i", inp, "-filter_complex", &format!("[0:a:0]aformat=channel_layouts=mono,showwavespic=s={w}x{h}:colors={color}:scale=sqrt"), "-frames:v", "1", "-update", "1", "-y", out]));
    a
}

/// Join clips. `copy` uses the concat demuxer (identical codecs); otherwise all clips are
/// normalized to the first clip's size and frame rate and re-encoded.
pub fn merge(files: &[String], probes: &[Probe], out: &str, mux: &str, copy: bool, audio_only: bool) -> Op {
    let dur: f64 = probes.iter().map(|p| p.dur()).sum();
    if copy {
        let body: String = files.iter().map(|f| list_line(f)).collect();
        let mut a = head();
        a.extend(v(&["-f", "concat", "-safe", "0", "-i", "list.txt", "-map", "0", "-c", "copy"]));
        if mux == "mp4" || mux == "mov" {
            a.extend(v(&["-movflags", "+faststart"]));
        }
        a.extend(v(&["-f", mux, "-n", out]));
        return Op { steps: vec![a], pre: vec![Pre::File { name: "list.txt".into(), body }], check: Check::Media { v: !audio_only, a: true, dur }, dur, dir: false };
    }
    let mut a = head();
    for f in files {
        a.extend(v(&["-i", f]));
    }
    let n = files.len();
    let mut g = String::new();
    if audio_only {
        for i in 0..n {
            g.push_str(&format!("[{i}:a:0]aformat=sample_rates=48000:channel_layouts=stereo[a{i}];"));
        }
        for i in 0..n {
            g.push_str(&format!("[a{i}]"));
        }
        g.push_str(&format!("concat=n={n}:v=0:a=1[aout]"));
        a.extend(v(&["-filter_complex", &g, "-map", "[aout]"]));
    } else {
        let f0 = probes.first().and_then(|p| p.video());
        let (w, h) = (f0.and_then(|s| s.width).unwrap_or(1920) & !1, f0.and_then(|s| s.height).unwrap_or(1080) & !1);
        let fps = f0.and_then(|s| s.fps()).unwrap_or(30.0);
        for (i, p) in probes.iter().enumerate() {
            g.push_str(&format!("[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps:.3},format=yuv420p[v{i}];"));
            if p.audio().is_some() {
                g.push_str(&format!("[{i}:a:0]aformat=sample_rates=48000:channel_layouts=stereo[a{i}];"));
            } else {
                g.push_str(&format!("anullsrc=r=48000:cl=stereo,atrim=0:{:.3}[a{i}];", p.dur()));
            }
        }
        for i in 0..n {
            g.push_str(&format!("[v{i}][a{i}]"));
        }
        g.push_str(&format!("concat=n={n}:v=1:a=1[vout][aout]"));
        a.extend(v(&["-filter_complex", &g, "-map", "[vout]", "-map", "[aout]", "-c:v", "libx264", "-crf", "20", "-preset", "medium"]));
    }
    let ac = match mux {
        "mp3" => "libmp3lame",
        "flac" => "flac",
        "wav" => "pcm_s16le",
        "ogg" => "libvorbis",
        "webm" | "opus" => "libopus",
        _ => "aac",
    };
    a.extend(v(&["-c:a", ac]));
    if !matches!(ac, "flac" | "pcm_s16le") {
        a.extend(v(&["-b:a", "192k"]));
    }
    if mux == "mp4" || mux == "mov" {
        a.extend(v(&["-movflags", "+faststart"]));
    }
    a.extend(v(&["-f", mux, "-n", out]));
    Op { steps: vec![a], pre: vec![], check: Check::Media { v: !audio_only, a: true, dur }, dur, dir: false }
}

/// Split at the given times into numbered files inside `dir`.
pub fn split(inp: &str, dir: &str, stem: &str, ext: &str, mux: &str, points: &[f64], copy: bool, dur: f64) -> Op {
    let times = points.iter().filter(|t| **t > 0.0).map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(",");
    let mut a = head();
    a.extend(v(&["-i", inp, "-map", "0:v?", "-map", "0:a?"]));
    if copy {
        a.extend(v(&["-c", "copy"]));
    } else {
        a.extend(v(&["-c:v", "libx264", "-crf", "20", "-preset", "medium", "-force_key_frames", &times, "-c:a", "aac", "-b:a", "192k"]));
    }
    a.extend(v(&["-f", "segment", "-segment_times", &times, "-segment_format", mux, "-reset_timestamps", "1", &format!("{dir}/{stem}_%03d.{ext}")]));
    Op { steps: vec![a], pre: vec![], check: Check::Dir { min: 1 }, dur, dir: true }
}

/// Audio-only split (no video mapping).
pub fn split_audio(inp: &str, dir: &str, stem: &str, ext: &str, mux: &str, points: &[f64], dur: f64) -> Op {
    let times = points.iter().filter(|t| **t > 0.0).map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(",");
    let mut a = head();
    a.extend(v(&["-i", inp, "-map", "0:a:0", "-c", "copy", "-f", "segment", "-segment_times", &times, "-segment_format", mux, "-reset_timestamps", "1", &format!("{dir}/{stem}_%03d.{ext}")]));
    Op { steps: vec![a], pre: vec![], check: Check::Dir { min: 1 }, dur, dir: true }
}

/// Container to put a copied audio track in.
pub fn track_ext(codec: &str) -> (&'static str, &'static str) {
    match codec {
        "aac" => ("m4a", "ipod"),
        "alac" => ("m4a", "ipod"),
        "mp3" => ("mp3", "mp3"),
        "opus" => ("opus", "opus"),
        "vorbis" => ("ogg", "ogg"),
        "flac" => ("flac", "flac"),
        "ac3" => ("ac3", "ac3"),
        "eac3" => ("eac3", "eac3"),
        c if c.starts_with("pcm_") => ("wav", "wav"),
        _ => ("mka", "matroska"),
    }
}

/// Copy one audio track out unchanged.
pub fn track(inp: &str, out: &str, idx: u32, mux: &str, dur: f64) -> Op {
    let mut a = head();
    a.extend(v(&["-i", inp, "-map", &format!("0:{idx}"), "-c", "copy", "-vn", "-sn", "-f", mux, "-n", out]));
    Op { steps: vec![a], pre: vec![], check: Check::Media { v: false, a: true, dur }, dur, dir: false }
}

/// Subtitle extraction or conversion. `fmt` is srt, ass or vtt.
pub fn sub(inp: &str, out: &str, idx: Option<u32>, fmt: &str) -> Op {
    let (enc, mux) = match fmt {
        "ass" => ("ass", "ass"),
        "vtt" => ("webvtt", "webvtt"),
        _ => ("srt", "srt"),
    };
    let mut a = head();
    a.extend(v(&["-i", inp]));
    match idx {
        Some(i) => a.extend(v(&["-map", &format!("0:{i}")])),
        None => a.extend(v(&["-map", "0:s:0"])),
    }
    a.extend(v(&["-c:s", enc, "-f", mux, "-n", out]));
    Op { steps: vec![a], pre: vec![], check: Check::File, dur: 0.0, dir: false }
}

fn meta_esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if matches!(c, '=' | ';' | '#' | '\\' | '\n') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// Replace chapters. `chaps` is (start, end, title) in seconds.
pub fn chapters(inp: &str, out: &str, mux: &str, chaps: &[(f64, f64, String)], dur: f64) -> Op {
    let mut body = String::from(";FFMETADATA1\n");
    for (s, e, t) in chaps {
        body.push_str(&format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n", (s * 1000.0) as i64, (e * 1000.0) as i64, meta_esc(t)));
    }
    let mut a = head();
    a.extend(v(&["-i", inp, "-f", "ffmetadata", "-i", "chapters.txt", "-map", "0", "-map_metadata", "0", "-map_chapters", "1", "-c", "copy"]));
    a.extend(v(&["-f", mux, "-n", out]));
    Op { steps: vec![a], pre: vec![Pre::File { name: "chapters.txt".into(), body }], check: Check::Media { v: false, a: false, dur }, dur, dir: false }
}

/// Video (or GIF) from still images shown for `1/fps` seconds each.
pub fn slideshow(imgs: &[String], out: &str, fps: f64, w: u32, gif: bool) -> Op {
    let per = 1.0 / fps.max(0.01);
    let mut body = String::new();
    for f in imgs {
        body.push_str(&list_line(f));
        body.push_str(&format!("duration {per:.4}\n"));
    }
    if let Some(l) = imgs.last() {
        body.push_str(&list_line(l));
    }
    let dur = per * imgs.len() as f64;
    let mut a = head();
    a.extend(v(&["-f", "concat", "-safe", "0", "-i", "list.txt"]));
    let scale = format!("scale={w}:-2:force_original_aspect_ratio=decrease:flags=lanczos,pad=ceil(iw/2)*2:ceil(ih/2)*2");
    if gif {
        a.extend(v(&["-filter_complex", &format!("[0:v]{scale},split[a][b];[a]palettegen[p];[b][p]paletteuse[vout]"), "-map", "[vout]", "-loop", "0", "-f", "gif", "-n", out]));
    } else {
        let r = if fps < 1.0 { 30.0 } else { fps };
        a.extend(v(&["-vf", &format!("{scale},fps={r},format=yuv420p"), "-c:v", "libx264", "-crf", "18", "-preset", "medium", "-movflags", "+faststart", "-f", "mp4", "-n", out]));
    }
    Op { steps: vec![a], pre: vec![Pre::File { name: "list.txt".into(), body }], check: if gif { Check::File } else { Check::Media { v: true, a: false, dur } }, dur, dir: false }
}

/// Parse "1-3,5,8-" style page lists (1-based) into a sorted, deduplicated list.
pub fn pages(spec: &str, total: u32) -> Vec<u32> {
    let mut out = vec![];
    for part in spec.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse().unwrap_or(1), if b.trim().is_empty() { total } else { b.trim().parse().unwrap_or(total) }),
            None => {
                let n = part.parse().unwrap_or(0);
                (n, n)
            }
        };
        for p in a.max(1)..=b.min(total) {
            out.push(p);
        }
    }
    if spec.trim().is_empty() {
        out = (1..=total).collect();
    }
    out.sort();
    out.dedup();
    out
}

/// Parse "1:30, 2:45.5, 300" into seconds.
pub fn times(s: &str) -> Vec<f64> {
    let mut v: Vec<f64> = s.split([',', ' ', ';']).filter_map(parse_time).collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v.dedup();
    v
}

pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut t = 0.0;
    for part in s.split(':') {
        t = t * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Some(t)
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn parsers() {
        assert_eq!(pages("1-3,5,9-", 10), vec![1, 2, 3, 5, 9, 10]);
        assert_eq!(pages("", 3), vec![1, 2, 3]);
        assert_eq!(times("1:30, 10 ,1:00:00"), vec![10.0, 90.0, 3600.0]);
        assert_eq!(meta_esc("a=b;c"), "a\\=b\\;c");
        assert_eq!(list_line("C:\\it's.mp4"), "file 'C:/it'\\''s.mp4'\n");
    }
}
