//! Runs one queue job end to end: pre-steps, engine, post-steps, validation, atomic rename.

use crate::ff::{self, Ctl, Outcome, Prog};
use crate::{doc, img, ytdlp};
use mm_core::job::{Check, Job, Post, Pre, Task};
use mm_core::name;
use std::path::{Path, PathBuf};

pub enum End {
    Done,
    Canceled,
    Paused,
    Failed(String),
}

/// Free space on the drive holding `p`, in bytes.
pub fn free_space(p: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let abs = std::fs::canonicalize(p).ok().or_else(|| p.parent().and_then(|q| std::fs::canonicalize(q).ok()))?;
    disks.list().iter().filter(|d| abs.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space())
}

fn move_into(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            move_into(&e.path(), &to.join(e.file_name()))?;
        }
        std::fs::remove_dir_all(from)
    } else {
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)
    }
}

fn final_path(out: &Path, reserved: &dyn Fn(&Path) -> bool) -> PathBuf {
    if !out.exists() {
        return out.to_path_buf();
    }
    let dir = out.parent().unwrap_or(Path::new("."));
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("");
    name::free(dir, &name::stem(out), ext, reserved)
}

fn count_files(d: &Path) -> usize {
    std::fs::read_dir(d).map(|r| r.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).count()).unwrap_or(0)
}

fn check(c: &Check, p: &Path) -> Result<(), String> {
    match c {
        Check::Media { v, a, dur } => ff::validate(p, *v, *a, *dur).map(|_| ()),
        Check::Image => {
            let pr = ff::validate(p, false, false, 0.0)?;
            if pr.video().is_none() {
                return Err("The output isn't a readable image.".into());
            }
            Ok(())
        }
        Check::File => match std::fs::metadata(p) {
            Ok(m) if m.len() > 0 => Ok(()),
            _ => Err("The output file is missing or empty.".into()),
        },
        Check::Dir { min } => {
            let n = count_files(p);
            if n >= *min { Ok(()) } else { Err("No output files were produced.".into()) }
        }
    }
}

/// `work` is a private temp folder for this job. `need` is the estimated output size.
pub fn run(job: &mut Job, work: &Path, need: u64, archive: Option<&Path>, ctl: &Ctl, reserved: &dyn Fn(&Path) -> bool, on: &mut dyn FnMut(&Prog)) -> End {
    let _ = std::fs::create_dir_all(work);
    let out = PathBuf::from(&job.out);
    let parent = if job.out_dir { out.parent().map(|p| p.to_path_buf()) } else { out.parent().map(|p| p.to_path_buf()) }.unwrap_or_else(|| PathBuf::from("."));
    if let Err(e) = std::fs::create_dir_all(&parent) {
        return End::Failed(format!("Couldn't create the output folder {}: {e}", parent.display()));
    }
    if need > 0 {
        if let Some(free) = free_space(&parent) {
            if free < need + need / 10 + 64 * 1024 * 1024 {
                return End::Failed(format!("Not enough free space: about {} is needed and {} is available on that drive.", mm_core::size::bytes(need), mm_core::size::bytes(free)));
            }
        }
    }
    let task = match job.task.clone() {
        Some(t) => t,
        None => return End::Failed("This job has nothing to do.".into()),
    };
    match task {
        Task::Ff { steps, cpu, dur, pre, post, check: chk } => {
            for p in &pre {
                let r = match p {
                    Pre::Svg { src, png, w } => img::svg_to_png(Path::new(src), &work.join(png), *w),
                    Pre::File { name, body } => std::fs::write(work.join(name), body).map_err(|e| e.to_string()),
                };
                if let Err(e) = r {
                    return End::Failed(e);
                }
            }
            let tmp = PathBuf::from(&job.tmp);
            if job.out_dir {
                let _ = std::fs::create_dir_all(&tmp);
            }
            let attempt = |steps: &[Vec<String>], ctl: &Ctl, on: &mut dyn FnMut(&Prog)| -> Outcome {
                let n = steps.len();
                for (i, s) in steps.iter().enumerate() {
                    match ff::run(s, work, dur, i, n, ctl, on) {
                        Outcome::Ok => {}
                        o => return o,
                    }
                }
                Outcome::Ok
            };
            let mut res = attempt(&steps, ctl, on);
            if let Outcome::Err(e) = &res {
                if !cpu.is_empty() && !ctl.canceled() {
                    log::warn!("hardware encode failed, retrying on CPU: {e}");
                    cleanup(&tmp, job.out_dir);
                    if job.out_dir {
                        let _ = std::fs::create_dir_all(&tmp);
                    }
                    job.notes.push(format!("The hardware encoder failed ({}), so the CPU was used instead.", e.lines().next().unwrap_or("")));
                    job.hw = false;
                    res = attempt(&cpu, ctl, on);
                }
            }
            match res {
                Outcome::Ok => {}
                Outcome::Canceled => {
                    cleanup(&tmp, job.out_dir);
                    return End::Canceled;
                }
                Outcome::Err(e) => {
                    cleanup(&tmp, job.out_dir);
                    return End::Failed(e);
                }
            }
            for p in &post {
                let r = match p {
                    Post::Dpi { dpi } => img::set_dpi(&tmp, *dpi),
                    Post::Strip => img::strip_meta(&tmp).map(|_| ()),
                    Post::Exif { src } => img::copy_exif(Path::new(src), &tmp).map(|ok| {
                        if !ok {
                            job.notes.push("The source had no EXIF data to keep.".into());
                        }
                    }),
                };
                if let Err(e) = r {
                    job.notes.push(format!("Post-processing warning: {e}"));
                }
            }
            if let Err(e) = check(&chk, &tmp) {
                cleanup(&tmp, job.out_dir);
                return End::Failed(e);
            }
            finish(job, &tmp, reserved)
        }
        Task::Dl { url, req } => {
            let dir = out.clone();
            let (o, files) = ytdlp::download(&url, &req, &dir, archive, ctl, on);
            match o {
                Outcome::Canceled => return if ctl.paused() { End::Paused } else { End::Canceled },
                Outcome::Err(e) => return End::Failed(e),
                Outcome::Ok => {}
            }
            let files: Vec<PathBuf> = files.into_iter().filter(|f| f.is_file()).collect();
            if files.is_empty() {
                return End::Failed("yt-dlp finished but no file was saved, so the download isn't reported as successful.".into());
            }
            for f in &files {
                let ext = mm_core::fmt::ext_of(f);
                if mm_core::fmt::kind_of(f).is_some() && !matches!(ext.as_str(), "jpg" | "png" | "webp") {
                    if let Err(e) = ff::validate(f, false, false, 0.0) {
                        return End::Failed(format!("{} failed validation: {e}", f.display()));
                    }
                }
            }
            let mut finals = files.clone();
            if let Some(conv) = &req.then {
                let mut converted = vec![];
                for f in &files {
                    on(&Prog { stage: "Converting".into(), ..Default::default() });
                    match convert_after(f, conv, work, ctl, on) {
                        Ok(p) => {
                            let _ = std::fs::remove_file(f);
                            converted.push(p);
                        }
                        Err(e) if e == "canceled" => return End::Canceled,
                        Err(e) => {
                            job.notes.push(format!("Post-download conversion failed, kept the original: {e}"));
                            converted.push(f.clone());
                        }
                    }
                }
                finals = converted;
            }
            job.out = finals[0].to_string_lossy().into_owned();
            job.out_size = finals.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
            if finals.len() > 1 {
                job.notes.push(format!("{} files saved.", finals.len()));
            }
            End::Done
        }
        Task::Doc { op } => {
            let tmp = PathBuf::from(&job.tmp);
            let mut cb = |pct: f32, stage: &str| on(&Prog { pct, stage: stage.into(), ..Default::default() });
            match doc::run(&op, &tmp, &mut cb) {
                Ok(n) => job.notes.extend(n),
                Err(e) => {
                    cleanup(&tmp, job.out_dir);
                    return End::Failed(e);
                }
            }
            let chk = if job.out_dir { Check::Dir { min: 1 } } else { Check::File };
            if let Err(e) = check(&chk, &tmp) {
                cleanup(&tmp, job.out_dir);
                return End::Failed(e);
            }
            finish(job, &tmp, reserved)
        }
    }
}

fn finish(job: &mut Job, tmp: &Path, reserved: &dyn Fn(&Path) -> bool) -> End {
    let out = final_path(Path::new(&job.out), reserved);
    if let Err(e) = move_into(tmp, &out) {
        cleanup(tmp, job.out_dir);
        return End::Failed(format!("Couldn't save the output: {e}"));
    }
    job.out = out.to_string_lossy().into_owned();
    job.out_size = if job.out_dir { dir_size(&out) } else { std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0) };
    End::Done
}

fn dir_size(d: &Path) -> u64 {
    std::fs::read_dir(d).map(|r| r.filter_map(|e| e.ok()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

fn cleanup(tmp: &Path, dir: bool) {
    if dir {
        let _ = std::fs::remove_dir_all(tmp);
    } else {
        let _ = std::fs::remove_file(tmp);
    }
}

fn convert_after(f: &Path, conv: &mm_core::Conv, work: &Path, ctl: &Ctl, on: &mut dyn FnMut(&Prog)) -> Result<PathBuf, String> {
    let p = ff::probe(f)?;
    let fm = mm_core::fmt::get(&conv.fmt).ok_or("Unknown format")?;
    let dir = f.parent().unwrap_or(Path::new("."));
    let out = name::free(dir, &name::stem(f), fm.ext, &|_| false);
    let tmp = dir.join(format!(".~{}.mmpart", name::stem(f)));
    let ctx = mm_core::Ctx { font: crate::bins::font(), log: "dlpass".into(), ..Default::default() };
    let pl = mm_core::plan(conv, &p, &f.to_string_lossy(), &tmp.to_string_lossy(), &ctx).map_err(|e| e.to_string())?;
    let n = pl.steps.len();
    for (i, s) in pl.steps.iter().enumerate() {
        match ff::run(s, work, pl.dur, i, n, ctl, on) {
            Outcome::Ok => {}
            Outcome::Canceled => {
                let _ = std::fs::remove_file(&tmp);
                return Err("canceled".into());
            }
            Outcome::Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
    ff::validate(&tmp, pl.dims.is_some() && !pl.venc.is_empty(), !pl.aenc.is_empty(), pl.dur).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e
    })?;
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out)
}
