//! Hardware encoder detection: an encoder only counts if a short test encode succeeds.

use crate::{bins, proc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Caps {
    /// Hardware encoders that passed a test encode.
    pub enc: Vec<String>,
    /// Hardware decoders FFmpeg reports (`-hwaccels`).
    pub dec: Vec<String>,
    /// All encoders this FFmpeg build has (software included).
    pub all: Vec<String>,
    pub gpu: String,
}

const CANDS: &[&str] = &["h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_qsv", "hevc_qsv", "av1_qsv", "h264_amf", "hevc_amf", "av1_amf", "h264_videotoolbox", "hevc_videotoolbox"];

pub fn detect() -> Caps {
    let mut c = Caps::default();
    let bin = match bins::ffmpeg() {
        Ok(b) => b,
        Err(_) => return c,
    };
    if let Ok(list) = proc::output(proc::cmd(&bin).args(["-hide_banner", "-encoders"])) {
        for l in list.lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() >= 2 && t[0].len() == 6 && (t[0].starts_with('V') || t[0].starts_with('A') || t[0].starts_with('S')) {
                c.all.push(t[1].to_string());
            }
        }
    }
    if let Ok(list) = proc::output(proc::cmd(&bin).args(["-hide_banner", "-hwaccels"])) {
        c.dec = list.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    }
    for e in CANDS.iter().filter(|e| c.all.iter().any(|a| a == *e)) {
        let ok = proc::cmd(&bin)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=640x360:r=30:d=0.4", "-pix_fmt", "nv12", "-c:v", e, "-frames:v", "8", "-f", "null", "-"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            c.enc.push(e.to_string());
        }
    }
    c.gpu = gpu_name();
    c
}

pub fn has(c: &Caps, enc: &str) -> bool {
    c.all.iter().any(|a| a == enc)
}

fn gpu_name() -> String {
    if let Ok(nv) = which::which("nvidia-smi") {
        if let Ok(o) = proc::output(proc::cmd(&nv).args(["--query-gpu=name", "--format=csv,noheader"])) {
            if let Some(l) = o.lines().next() {
                return l.trim().to_string();
            }
        }
    }
    #[cfg(windows)]
    {
        let ps = std::path::Path::new("powershell");
        if let Ok(o) = proc::output(proc::cmd(ps).args(["-NoProfile", "-NonInteractive", "-Command", "(Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join ', '"])) {
            return o.trim().to_string();
        }
    }
    String::new()
}

/// GPU utilization in percent where the driver exposes it (NVIDIA only).
pub fn gpu_load() -> Option<f32> {
    let nv = which::which("nvidia-smi").ok()?;
    let o = proc::output(proc::cmd(&nv).args(["--query-gpu=utilization.gpu,utilization.encoder", "--format=csv,noheader,nounits"])).ok()?;
    let l = o.lines().next()?;
    let mut it = l.split(',').map(|s| s.trim().parse::<f32>().ok());
    let g = it.next()??;
    let e = it.next().flatten().unwrap_or(0.0);
    Some(g.max(e))
}
