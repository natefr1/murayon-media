//! Output file naming: templates, folder organization and collision-free paths.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Vars {
    pub name: String,
    pub ext: String,
    pub fmt: String,
    pub res: String,
    pub preset: String,
    pub date: String,
    pub time: String,
}

/// Expand `{name}`, `{fmt}`, `{res}`, `{preset}`, `{date}`, `{time}` and sanitize the result.
pub fn expand(tpl: &str, v: &Vars) -> String {
    let t = if tpl.trim().is_empty() { "{name}" } else { tpl };
    let s = t
        .replace("{name}", &v.name)
        .replace("{fmt}", &v.fmt)
        .replace("{res}", &v.res)
        .replace("{preset}", &v.preset)
        .replace("{date}", &v.date)
        .replace("{time}", &v.time);
    clean(&s)
}

/// Remove characters Windows forbids and names it reserves.
pub fn clean(s: &str) -> String {
    let mut o: String = s
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32 { '_' } else { c })
        .collect();
    o = o.trim().trim_end_matches(['.', ' ']).to_string();
    if o.is_empty() {
        o = "output".into();
    }
    let stem = o.split('.').next().unwrap_or("").to_ascii_uppercase();
    const RES: &[&str] = &["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if RES.contains(&stem.as_str()) {
        o = format!("_{o}");
    }
    if o.chars().count() > 180 {
        o = o.chars().take(180).collect();
    }
    o
}

/// First path in `dir` for `stem.ext` that doesn't exist yet and isn't reserved by another job.
pub fn free(dir: &Path, stem: &str, ext: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let mk = |s: &str| if ext.is_empty() { dir.join(s) } else { dir.join(format!("{s}.{ext}")) };
    let first = mk(stem);
    if !first.exists() && !taken(&first) {
        return first;
    }
    for i in 1..100_000 {
        let p = mk(&format!("{stem} ({i})"));
        if !p.exists() && !taken(&p) {
            return p;
        }
    }
    mk(&format!("{stem} ({})", std::process::id()))
}

/// Subfolder for date- or format-based organization.
pub fn org_dir(base: &Path, mode: &str, date: &str, fmt: &str) -> PathBuf {
    match mode {
        "date" => base.join(date),
        "format" => base.join(fmt.to_ascii_uppercase()),
        _ => base.to_path_buf(),
    }
}

pub fn stem(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("output").to_string()
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn names() {
        assert_eq!(clean("a:b?c"), "a_b_c");
        assert_eq!(clean("CON"), "_CON");
        let v = Vars { name: "clip".into(), fmt: "mp4".into(), res: "1080p".into(), ..Default::default() };
        assert_eq!(expand("{name}-{res}", &v), "clip-1080p");
        let d = std::env::temp_dir().join(format!("mm-name-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("x.mp4"), b"1").unwrap();
        let p = free(&d, "x", "mp4", &|_| false);
        assert_eq!(p.file_name().unwrap(), "x (1).mp4");
        let p = free(&d, "x", "mp4", &|q| q.ends_with("x (1).mp4"));
        assert_eq!(p.file_name().unwrap(), "x (2).mp4");
        std::fs::remove_dir_all(&d).ok();
    }
}
