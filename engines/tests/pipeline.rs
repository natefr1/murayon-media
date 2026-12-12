//! End-to-end: generate sources with FFmpeg, run every officially supported conversion
//! through the planner and runner, and validate each output with FFprobe.
//! Pairs whose encoder isn't in the local FFmpeg build are reported as skipped, not passed.

use mm_core::fmt::{self, Kind};
use mm_core::job::{Check, DocOp, Job, Task};
use mm_core::{ops, plan, spec::*, Ctx};
use mm_engines::ff::{self, Ctl};
use mm_engines::{bins, hw, run};
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("mm-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn gen(d: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    bins::scan(d);
    let v = d.join("src video.mp4");
    let a = d.join("src.wav");
    let i = d.join("src.png");
    let s = d.join("subs.srt");
    let q = |args: &[&str]| ff::quick(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), d).unwrap();
    q(&["-y", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=4", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "25", "-c:a", "aac", "-shortest", v.to_str().unwrap()]);
    q(&["-y", "-f", "lavfi", "-i", "sine=f=330:r=44100:d=4", "-ac", "2", a.to_str().unwrap()]);
    q(&["-y", "-f", "lavfi", "-i", "testsrc2=s=640x480", "-frames:v", "1", i.to_str().unwrap()]);
    std::fs::write(&s, "1\n00:00:00,500 --> 00:00:02,000\nHello\n\n2\n00:00:02,500 --> 00:00:03,500\nWorld\n").unwrap();
    (v, a, i, s)
}

fn run_job(steps: Vec<Vec<String>>, out: &Path, tmp: &Path, dur: f64, check: Check, dirout: bool, work: &Path) -> Result<Job, String> {
    let mut j = Job { out: out.to_string_lossy().into(), tmp: tmp.to_string_lossy().into(), out_dir: dirout, task: Some(Task::Ff { steps, cpu: vec![], dur, pre: vec![], post: vec![], check }), ..Default::default() };
    match run::run(&mut j, work, 0, None, &Ctl::default(), &|_| false, &mut |_| {}) {
        run::End::Done => Ok(j),
        run::End::Failed(e) => Err(e),
        _ => Err("canceled".into()),
    }
}

#[test]
fn every_conversion_pair() {
    let d = dir();
    let (v, a, i, s) = gen(&d);
    let work = d.join("work");
    let caps = hw::detect();
    let have = |enc: &str| enc.is_empty() || enc == "copy" || caps.all.iter().any(|e| e == enc);
    let pv = ff::probe(&v).unwrap();
    let pa = ff::probe(&a).unwrap();
    let pi = ff::probe(&i).unwrap();
    let mut ok = vec![];
    let mut skip = vec![];
    let mut fail = vec![];
    let mut skip2: Vec<String> = vec![];
    let mut attempt = |label: String, c: Conv, p: &mm_core::Probe, src: &Path| {
        let f = fmt::get(&c.fmt).unwrap();
        let safe = label.replace(['/', ' ', '>'], "_");
        let out = d.join(format!("out_{safe}.{}", f.ext));
        let tmp = d.join(format!(".~{safe}.part"));
        let pl = match plan::plan(&c, p, src.to_str().unwrap(), tmp.to_str().unwrap(), &Ctx { log: "p".into(), font: bins::font(), ..Default::default() }) {
            Ok(pl) => pl,
            Err(e) => {
                fail.push(format!("{label}: plan: {e}"));
                return;
            }
        };
        if !have(&pl.venc) || !have(&pl.aenc) {
            skip.push(format!("{label} ({}/{} not in this FFmpeg build)", pl.venc, pl.aenc));
            return;
        }
        let check = if f.key == "gif" { Check::File } else { Check::Media { v: f.kind != Kind::Audio && !pl.venc.is_empty(), a: !pl.aenc.is_empty(), dur: pl.dur } };
        match run_job(pl.steps.clone(), &out, &tmp, pl.dur, check, false, &work) {
            Ok(_) => ok.push(format!("{label}{}", if pl.remux { " (remux)" } else { "" })),
            Err(e) => fail.push(format!("{label}: {e}")),
        }
    };
    // Video containers from an H.264/AAC MP4.
    for f in fmt::of_kind(Kind::Video) {
        attempt(format!("mp4>{}", f.key), Conv::new(f.key), &pv, &v);
    }
    // Audio formats from video (extraction) and from WAV.
    for f in fmt::of_kind(Kind::Audio) {
        attempt(format!("mp4>{}", f.key), Conv::new(f.key), &pv, &v);
        attempt(format!("wav>{}", f.key), Conv::new(f.key), &pa, &a);
    }
    // Every selectable video codec in MKV.
    for (key, _, enc, _) in fmt::VENC {
        let mut c = Conv::new("mkv");
        c.v.enc = key.to_string();
        if !have(enc) {
            skip2.push(format!("codec {key} ({enc} not in this FFmpeg build)"));
            continue;
        }
        attempt(format!("codec_{key}"), c, &pv, &v);
    }
    // Feature coverage on a single encode.
    let mut c = Conv::new("mp4");
    c.v.rate = Rate::Size { mb: 0.3 };
    attempt("target_size".into(), c, &pv, &v);
    let mut c = Conv::new("mp4");
    c.edit.start = 1.0;
    c.edit.end = 3.0;
    c.v.h = 120;
    c.v.rotate = 90;
    c.v.fps = 15.0;
    c.edit.text = Some(Text { text: "MURAYON: test's 100%".into(), ..Default::default() });
    c.edit.vfade_in = 0.5;
    c.a.fade_out = 0.5;
    c.a.lufs = -16.0;
    c.subs.add = vec![s.to_string_lossy().into()];
    c.meta.set.insert("title".into(), "Hello = world".into());
    attempt("edits".into(), c, &pv, &v);
    let mut c = Conv::new("mp4");
    c.subs.burn = s.to_string_lossy().into();
    c.edit.speed = 2.0;
    c.edit.mark = Some(Mark { path: i.to_string_lossy().into(), ..Default::default() });
    attempt("burn_speed_mark".into(), c, &pv, &v);
    let mut c = Conv::new("mkv");
    c.edit.start = 1.0;
    c.edit.end = 3.0;
    c.edit.lossless_trim = true;
    attempt("lossless_trim".into(), c, &pv, &v);
    let mut c = Conv::new("mp4");
    c.edit.audio_from = a.to_string_lossy().into();
    c.meta.strip = true;
    attempt("replace_audio_strip".into(), c, &pv, &v);
    let mut c = Conv::new("mp3");
    c.meta.art = i.to_string_lossy().into();
    attempt("mp3_art".into(), c, &pa, &a);
    drop(attempt);
    skip.extend(skip2);
    // Images.
    for f in fmt::of_kind(Kind::Image) {
        let o = ImgOpts { fmt: f.key.into(), w: 300, quality: 80, ..Default::default() };
        let out = d.join(format!("img_{}.{}", f.key, f.ext));
        let tmp = d.join(format!(".~img{}.part", f.key));
        match plan::plan_img(&o, &pi, i.to_str().unwrap(), tmp.to_str().unwrap()) {
            Ok(pl) => {
                let enc = pl.steps[0].iter().position(|x| x == "-c:v").map(|k| pl.steps[0][k + 1].clone()).unwrap_or_default();
                if !have(&enc) {
                    skip.push(format!("png>{} ({enc} not in this FFmpeg build)", f.key));
                    continue;
                }
                match run_job(pl.steps, &out, &tmp, 0.0, Check::Image, false, &work) {
                    Ok(_) => ok.push(format!("png>{}", f.key)),
                    Err(e) => fail.push(format!("png>{}: {e}", f.key)),
                }
            }
            Err(e) => fail.push(format!("png>{}: {e}", f.key)),
        }
    }
    // Operations.
    let vs = v.to_string_lossy().to_string();
    let t = |n: &str| d.join(n);
    let opcases: Vec<(&str, ops::Op, PathBuf)> = vec![
        ("merge_copy", ops::merge(&[vs.clone(), vs.clone()], &[pv.clone(), pv.clone()], "TMPX", "mp4", true, false), t("merge_copy.mp4")),
        ("merge_encode", ops::merge(&[vs.clone(), vs.clone()], &[pv.clone(), pv.clone()], "TMPX", "mp4", false, false), t("merge_enc.mp4")),
        ("split", ops::split(&vs, "TMPX", "clip", "mp4", "mp4", &[1.0, 2.5], true, 4.0), t("split_dir")),
        ("frames", ops::frames(&vs, "TMPX", 2.0, "png", 0.0, 0.0, 4.0), t("frames_dir")),
        ("sheet", ops::sheet(&vs, "TMPX", 4.0, 3, 2, 120), t("sheet.jpg")),
        ("track", ops::track(&vs, "TMPX", 1, "ipod", 4.0), t("track.m4a")),
        ("chapters", ops::chapters(&vs, "TMPX", "mp4", &[(0.0, 2.0, "One".into()), (2.0, 4.0, "Two; =".into())], 4.0), t("chap.mp4")),
        ("sub_convert", ops::sub(s.to_str().unwrap(), "TMPX", None, "vtt"), t("subs.vtt")),
        ("slideshow", ops::slideshow(&[i.to_string_lossy().into(), i.to_string_lossy().into()], "TMPX", 1.0, 320, false), t("slides.mp4")),
    ];
    for (name, mut op, out) in opcases {
        let tmp = if op.dir { d.join(format!(".~{name}.dir")) } else { d.join(format!(".~{name}.part")) };
        let ts = tmp.to_string_lossy().to_string();
        for s in op.steps.iter_mut() {
            for a in s.iter_mut() {
                *a = a.replace("TMPX", &ts);
            }
        }
        for p in &op.pre {
            if let mm_core::job::Pre::File { name, body } = p {
                std::fs::create_dir_all(&work).unwrap();
                std::fs::write(work.join(name), body).unwrap();
            }
        }
        let mut j = Job { out: out.to_string_lossy().into(), tmp: ts, out_dir: op.dir, task: Some(Task::Ff { steps: op.steps, cpu: vec![], dur: op.dur, pre: op.pre, post: vec![], check: op.check }), ..Default::default() };
        match run::run(&mut j, &work, 0, None, &Ctl::default(), &|_| false, &mut |_| {}) {
            run::End::Done => ok.push(format!("op {name}")),
            run::End::Failed(e) => fail.push(format!("op {name}: {e}")),
            _ => fail.push(format!("op {name}: canceled")),
        }
    }
    // Documents.
    let pdf = d.join("doc.pdf");
    let mut j = Job { out: pdf.to_string_lossy().into(), tmp: d.join(".~doc.part").to_string_lossy().into(), task: Some(Task::Doc { op: DocOp::ImgsToPdf { srcs: vec![i.to_string_lossy().into(), i.to_string_lossy().into()], page: "a4".into() } }), ..Default::default() };
    match run::run(&mut j, &work, 0, None, &Ctl::default(), &|_| false, &mut |_| {}) {
        run::End::Done => ok.push("doc images>pdf".into()),
        run::End::Failed(e) => fail.push(format!("doc images>pdf: {e}")),
        _ => {}
    }
    // Never overwrite: running into an existing output yields a numbered name.
    std::fs::write(d.join("exists.mp4"), b"x").unwrap();
    let mut c = Conv::new("mp4");
    c.mode = Mode::Copy;
    let tmp = d.join(".~exists.part");
    let pl = plan::plan(&c, &pv, v.to_str().unwrap(), tmp.to_str().unwrap(), &Ctx::default()).unwrap();
    let j = run_job(pl.steps, &d.join("exists.mp4"), &tmp, pl.dur, Check::Media { v: true, a: true, dur: pl.dur }, false, &work).unwrap();
    assert!(j.out.ends_with("exists (1).mp4"), "{}", j.out);
    assert_eq!(std::fs::read(d.join("exists.mp4")).unwrap(), b"x");
    ok.push("no overwrite".into());

    println!("\nPASSED ({}):\n  {}", ok.len(), ok.join("\n  "));
    println!("\nSKIPPED ({}):\n  {}", skip.len(), skip.join("\n  "));
    println!("\nFAILED ({}):\n  {}", fail.len(), fail.join("\n  "));
    let _ = std::fs::remove_dir_all(&d);
    assert!(fail.is_empty(), "{} conversions failed", fail.len());
}

#[test]
fn corrupt_and_missing_inputs() {
    let d = dir().join("bad");
    std::fs::create_dir_all(&d).unwrap();
    bins::scan(&d);
    let bad = d.join("broken.mp4");
    std::fs::write(&bad, b"this is not a video").unwrap();
    assert!(ff::probe(&bad).is_err());
    assert!(ff::probe(&d.join("missing.mkv")).is_err());
    let uni = d.join("ünïcödé 名前 'quote'.mp4");
    ff::quick(&["-y", "-f", "lavfi", "-i", "testsrc2=s=64x64:d=1", "-c:v", "libx264", uni.to_str().unwrap()].iter().map(|s| s.to_string()).collect::<Vec<_>>(), &d).unwrap();
    assert!(ff::probe(&uni).is_ok());
    let _ = std::fs::remove_dir_all(&d);
}
