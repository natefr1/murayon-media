//! FFprobe inspection and the FFmpeg runner with live progress, pause and cancel.

use crate::bins;
use crate::proc;
use mm_core::probe::{self, Probe};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn probe(path: &Path) -> Result<Probe, String> {
    let bin = bins::ffprobe()?;
    let out = proc::output(proc::cmd(&bin).args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"]).arg(path))
        .map_err(|e| if e.is_empty() { "FFprobe couldn't read this file.".into() } else { clean_err(&e) })?;
    let p = probe::parse(&out).map_err(|e| format!("Unexpected FFprobe output: {e}"))?;
    if p.streams.is_empty() {
        return Err("No audio, video or image streams were found in this file.".into());
    }
    Ok(p)
}

pub fn version(bin: &Path) -> String {
    proc::output(proc::cmd(bin).arg("-version")).ok().and_then(|s| s.lines().next().map(|l| l.split(" Copyright").next().unwrap_or(l).replace("ffmpeg version ", "").replace("ffprobe version ", ""))).unwrap_or_default()
}

/// Controls shared between the queue and a running process.
#[derive(Clone, Default)]
pub struct Ctl {
    pub cancel: Arc<AtomicBool>,
    /// 0 run, 1 pause requested, 2 paused
    pub pause: Arc<AtomicU8>,
    child: Arc<Mutex<Option<u32>>>,
}

impl Ctl {
    pub fn canceled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn set_pause(&self, on: bool) {
        self.pause.store(if on { 1 } else { 0 }, Ordering::Relaxed);
    }
    pub fn paused(&self) -> bool {
        self.pause.load(Ordering::Relaxed) != 0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Prog {
    pub pct: f32,
    pub speed: f32,
    pub fps: f32,
    pub eta: f64,
    pub bytes: u64,
    pub stage: String,
}

pub enum Outcome {
    Ok,
    Canceled,
    Err(String),
}

/// Make FFmpeg error text readable.
pub fn clean_err(s: &str) -> String {
    let mut lines: Vec<String> = vec![];
    for l in s.lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with("Conversion failed") || l.starts_with("Error while") && lines.len() > 2 {
            continue;
        }
        let l = l.trim_start_matches(|c: char| c == '[').to_string();
        if !lines.contains(&l) {
            lines.push(l);
        }
    }
    let joined = lines.join("\n");
    let hint = if joined.contains("Unknown encoder") || joined.contains("Encoder not found") {
        "\nThis FFmpeg build doesn't include that encoder. Pick another codec or update FFmpeg in Settings › Dependencies."
    } else if joined.contains("No space left") {
        "\nThe destination drive is full."
    } else if joined.contains("Permission denied") {
        "\nWindows denied access to the file or folder. Pick another destination."
    } else if joined.contains("Invalid data found") {
        "\nThe file looks damaged or isn't a supported media file."
    } else if joined.contains("already exists") {
        "\nA file with that name already exists."
    } else {
        ""
    };
    let mut out = proc::last_lines(&joined, 5);
    out.push_str(hint);
    if out.trim().is_empty() {
        "FFmpeg stopped without an error message.".into()
    } else {
        out
    }
}

/// Run one FFmpeg invocation in `cwd`, reporting progress against `dur` seconds.
pub fn run(args: &[String], cwd: &Path, dur: f64, step: usize, steps: usize, ctl: &Ctl, on: &mut dyn FnMut(&Prog)) -> Outcome {
    let bin = match bins::ffmpeg() {
        Ok(b) => b,
        Err(e) => return Outcome::Err(e),
    };
    let mut c = proc::bg(&bin);
    c.args(args).current_dir(cwd).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child: Child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => return Outcome::Err(format!("Couldn't start FFmpeg: {e}")),
    };
    *ctl.child.lock().unwrap() = Some(child.id());
    let err_buf = Arc::new(Mutex::new(String::new()));
    let eb = err_buf.clone();
    let mut stderr = child.stderr.take().unwrap();
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            s.push_str(&String::from_utf8_lossy(&buf[..n]));
            if s.len() > 64_000 {
                s.drain(..s.len() - 32_000);
            }
        }
        *eb.lock().unwrap() = s;
    });
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let mut p = Prog { stage: if steps > 1 { format!("Pass {} of {steps}", step + 1) } else { String::new() }, ..Default::default() };
    let started = Instant::now();
    let mut susp = false;
    let mut paused_for = Duration::ZERO;
    let mut paused_at: Option<Instant> = None;
    loop {
        if ctl.canceled() {
            if susp {
                proc::resume(&child);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Outcome::Canceled;
        }
        let want = ctl.paused();
        if want && !susp {
            proc::suspend(&child);
            susp = true;
            paused_at = Some(Instant::now());
            ctl.pause.store(2, Ordering::Relaxed);
            p.stage = "Paused".into();
            on(&p);
        } else if !want && susp {
            proc::resume(&child);
            susp = false;
            if let Some(t) = paused_at.take() {
                paused_for += t.elapsed();
            }
            p.stage.clear();
        }
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(l) => {
                if let Some((k, v)) = l.split_once('=') {
                    match k {
                        "out_time_us" | "out_time_ms" => {
                            if let Ok(us) = v.trim().parse::<f64>() {
                                let t = us / 1_000_000.0;
                                if dur > 0.0 {
                                    let part = (t / dur).clamp(0.0, 1.0);
                                    p.pct = (((step as f64 + part) / steps as f64) * 100.0) as f32;
                                    let el = (started.elapsed() - paused_for).as_secs_f64();
                                    if part > 0.01 {
                                        let total = el / part;
                                        p.eta = (total - el).max(0.0) + total * (steps - step - 1) as f64;
                                    }
                                }
                            }
                        }
                        "fps" => p.fps = v.trim().parse().unwrap_or(0.0),
                        "speed" => p.speed = v.trim().trim_end_matches('x').parse().unwrap_or(0.0),
                        "total_size" => p.bytes = v.trim().parse().unwrap_or(0),
                        "progress" => on(&p),
                        _ => {}
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait();
    let _ = err_t.join();
    *ctl.child.lock().unwrap() = None;
    if ctl.canceled() {
        return Outcome::Canceled;
    }
    match status {
        Ok(s) if s.success() => {
            p.pct = (((step + 1) as f64 / steps as f64) * 100.0) as f32;
            on(&p);
            Outcome::Ok
        }
        _ => Outcome::Err(clean_err(&err_buf.lock().unwrap())),
    }
}

/// Run a short FFmpeg command synchronously (previews, waveforms).
pub fn quick(args: &[String], cwd: &Path) -> Result<(), String> {
    let bin = bins::ffmpeg()?;
    proc::output(proc::bg(&bin).args(args).current_dir(cwd)).map(|_| ()).map_err(|e| clean_err(&e))
}

/// Confirm the output has the streams we expect and roughly the right length.
pub fn validate(path: &Path, v: bool, a: bool, dur: f64) -> Result<Probe, String> {
    let md = std::fs::metadata(path).map_err(|_| "The output file wasn't created.".to_string())?;
    if md.len() == 0 {
        return Err("The output file is empty.".into());
    }
    let p = probe(path).map_err(|e| format!("The output didn't pass validation: {e}"))?;
    if v && p.video().is_none() {
        return Err("The output has no video stream.".into());
    }
    if a && p.audio().is_none() {
        return Err("The output has no audio stream.".into());
    }
    if dur > 2.0 {
        let got = p.dur();
        if got > 0.0 && (got - dur).abs() > (dur * 0.08).max(2.0) {
            return Err(format!("The output is {got:.1}s long but {dur:.1}s was expected, so it may be incomplete."));
        }
    }
    Ok(p)
}
