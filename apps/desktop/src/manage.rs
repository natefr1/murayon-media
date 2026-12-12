//! Queue, history, presets and batch processing screens.

use crate::conv;
use crate::files;
use crate::screens::queue;
use crate::st::{self, setting, ss, with};
use crate::*;
use mm_core::job::{Job, State, Task};
use mm_core::preset::{self, Preset};
use mm_core::size;
use slint::ComponentHandle;
use std::path::PathBuf;

pub fn item(j: &Job) -> JobItem {
    let sizes = if j.state == State::Done && j.out_size > 0 {
        if j.in_size > 0 && j.tool != "download" {
            format!("{} → {}", size::bytes(j.in_size), size::bytes(j.out_size))
        } else {
            size::bytes(j.out_size)
        }
    } else {
        String::new()
    };
    let info = match j.state {
        State::Done => {
            let dur = (j.ended - j.started).max(0) as f64;
            let mut s = st::fname(std::path::Path::new(&j.out));
            if dur > 0.0 {
                s.push_str(&format!(" · {}", size::hms(dur.max(1.0))));
            }
            if j.tool != "download" && j.in_size > 0 && j.out_size > 0 {
                let r = (1.0 - j.out_size as f64 / j.in_size as f64) * 100.0;
                if r > 1.0 {
                    s.push_str(&format!(" · {r:.0}% smaller"));
                }
            }
            s
        }
        State::Waiting => {
            if j.tool == "download" { j.inp.clone() } else { format!("Waiting · {}", st::fname(std::path::Path::new(&j.out))) }
        }
        State::Running | State::Paused => {
            if j.pct > 0.0 { format!("{:.0}%", j.pct) } else { "Starting…".into() }
        }
        State::Canceled => "Canceled".into(),
        State::Failed => String::new(),
    };
    JobItem {
        id: j.id as i32,
        title: ss(&j.title),
        tool: ss(&j.tool),
        state: ss(j.state.key()),
        pct: j.pct,
        stage: ss(&j.stage),
        speed: ss(&j.speed),
        eta: ss(&j.eta),
        out: ss(&j.out),
        info: ss(info),
        err: ss(&j.err),
        notes: ss(j.notes.join(" ")),
        hw: j.hw,
        when: ss(st::now_str(if j.ended > 0 { j.ended } else { j.created })),
        sizes: ss(sizes),
        prio: j.prio,
    }
}

/// Push the queue state to every screen that shows it.
pub fn refresh_queue(force: bool) {
    let q = with(|s| s.q.clone());
    let ver = q.ver();
    if !force && with(|s| s.q_ver) == ver {
        return;
    }
    with(|s| s.q_ver = ver);
    let (_, jobs, held) = q.snapshot();
    let u = st::ui();
    let items: Vec<JobItem> = jobs.iter().rev().map(item).collect();
    let open: Vec<&Job> = jobs.iter().filter(|j| j.state.open()).collect();
    let running = jobs.iter().filter(|j| j.state == State::Running).count();
    let waiting = jobs.iter().filter(|j| matches!(j.state, State::Waiting | State::Paused)).count();
    let pct = if open.is_empty() { 0.0 } else { open.iter().map(|j| j.pct).sum::<f32>() / open.len() as f32 };
    u.global::<Q>().set_jobs(st::model(items));
    u.global::<Q>().set_held(held);
    u.global::<Dl>().set_jobs(st::model(jobs.iter().rev().filter(|j| j.tool == "download").map(item).collect()));
    u.global::<Home>().set_active(st::model(jobs.iter().rev().filter(|j| j.state.open()).take(8).map(item).collect()));
    let a = u.global::<App>();
    a.set_running(running as i32);
    a.set_waiting(waiting as i32);
    a.set_total_pct(pct);
    crate::nav_badges(open.len());
    crate::win::taskbar(&u, if open.is_empty() { None } else { Some(pct as f64 / 100.0) }, jobs.iter().any(|j| j.state == State::Failed && j.ended > mm_store::now() - 5));
    let summary = {
        let caps = with(|s| s.caps.enc.clone());
        let mut s = String::from("Private, on-device conversion");
        if !caps.is_empty() {
            let v: Vec<&str> = caps.iter().map(|c| if c.contains("nvenc") { "NVENC" } else if c.contains("qsv") { "Quick Sync" } else if c.contains("amf") { "AMF" } else { "GPU" }).collect();
            let mut v2 = v.clone();
            v2.dedup();
            s.push_str(&format!(" · {} ready", v2.join(", ")));
        }
        if running > 0 {
            s.push_str(&format!(" · {running} running"));
        }
        if waiting > 0 {
            s.push_str(&format!(" · {waiting} waiting"));
        }
        s
    };
    u.global::<Home>().set_summary(ss(summary));
}

pub fn refresh_recent() {
    let list = st::db(|d| d.recent_done(8).unwrap_or_default());
    st::ui().global::<Home>().set_recent(st::model(list.iter().map(item).collect()));
}

pub fn refresh_history() {
    let q = with(|s| s.hist_q.clone());
    let list = st::db(|d| d.history(&q, 500).unwrap_or_default());
    let done = list.iter().filter(|j| j.state == State::Done).count();
    let saved: i64 = list.iter().filter(|j| j.state == State::Done && j.tool != "download").map(|j| j.in_size as i64 - j.out_size as i64).sum();
    let ui_ = st::ui();
    let g = ui_.global::<Hist>();
    g.set_stats(ss(if list.is_empty() { String::new() } else { format!("{} jobs · {} finished{}", list.len(), done, if saved > 0 { format!(" · {} saved by compression", size::bytes(saved as u64)) } else { String::new() }) }));
    g.set_items(st::model(list.iter().map(item).collect()));
}

pub fn job_act(a: &str, id: i64) {
    let q = with(|s| s.q.clone());
    if a == "remove" {
        let in_q = q.snapshot().1.iter().any(|j| j.id == id);
        if in_q {
            q.act("remove", id);
        } else {
            st::db(|d| {
                let _ = d.hide_job(id);
            });
            refresh_history();
        }
    } else if a == "retry" && !q.snapshot().1.iter().any(|j| j.id == id) {
        // Re-run from history.
        if let Some(j) = st::db(|d| d.history("", 1000).unwrap_or_default()).into_iter().find(|j| j.id == id) {
            let mut n = j.clone();
            n.id = 0;
            n.err.clear();
            n.notes.clear();
            n.tries = 0;
            n.ended = 0;
            n.started = 0;
            n.pct = 0.0;
            queue(vec![n], vec![]);
        }
    } else {
        q.act(a, id);
    }
    refresh_queue(true);
}

// ---------------------------------------------------------------- Presets

pub fn load_presets() {
    let mut all = preset::builtins();
    let data = with(|s| s.data.clone());
    // Independently updated built-ins override the shipped ones.
    if let Ok(t) = std::fs::read_to_string(data.join("presets").join("builtin.json")) {
        if let Ok(list) = preset::parse(&t) {
            for p in list {
                if let Some(x) = all.iter_mut().find(|x| x.id == p.id) {
                    if p.rev > x.rev {
                        *x = Preset { builtin: true, ..p };
                    }
                } else {
                    all.push(Preset { builtin: true, ..p });
                }
            }
        }
    }
    all.extend(st::db(|d| d.presets().unwrap_or_default()));
    let favs = st::db(|d| d.favs().unwrap_or_default());
    with(|s| {
        s.presets = all;
        s.favs = favs;
    });
    render_presets();
    crate::screens::refresh_preset_lists();
    crate::manage::batch_presets();
}

fn groups() -> Vec<String> {
    let mut g = vec!["All".to_string(), "Favorites".to_string()];
    with(|s| {
        for p in &s.presets {
            if !g.contains(&p.group) {
                g.push(p.group.clone());
            }
        }
    });
    g
}

fn visible() -> Vec<Preset> {
    let gi = st::ui().global::<Pre>().get_group();
    let gs = groups();
    let name = gs.get(gi as usize).cloned().unwrap_or_else(|| "All".into());
    with(|s| {
        s.presets
            .iter()
            .filter(|p| match name.as_str() {
                "All" => true,
                "Favorites" => s.favs.contains(&p.id),
                g => p.group == g,
            })
            .cloned()
            .collect()
    })
}

pub fn render_presets() {
    let u = st::ui();
    let g = u.global::<Pre>();
    let gs = groups();
    g.set_groups(st::strings(&gs));
    let favs = with(|s| s.favs.clone());
    let items: Vec<PresetItem> = visible().iter().map(|p| PresetItem { id: ss(&p.id), name: ss(&p.name), group: ss(&p.group), kind: ss(&p.kind), note: ss(&p.note), fav: favs.contains(&p.id), builtin: p.builtin }).collect();
    g.set_items(st::model(items));
    let fav_items: Vec<PresetItem> = with(|s| s.presets.iter().filter(|p| s.favs.contains(&p.id)).map(|p| PresetItem { id: ss(&p.id), name: ss(&p.name), group: ss(&p.group), kind: ss(&p.kind), note: ss(""), fav: true, builtin: p.builtin }).collect());
    u.global::<Home>().set_favs(st::model(fav_items));
}

fn sel() -> Option<Preset> {
    let i = st::ui().global::<Pre>().get_sel();
    if i < 0 {
        return None;
    }
    visible().get(i as usize).cloned()
}

fn preset_setup() {
    let ui_ = st::ui();
    let g = ui_.global::<Pre>();
    g.on_select(|i| {
        let ui_ = st::ui();
    let g = ui_.global::<Pre>();
        g.set_sel(i);
        g.set_err(ss(""));
        if let Some(p) = visible().get(i as usize) {
            g.set_json(ss(serde_json::to_string_pretty(p).unwrap_or_default()));
            g.set_editable(!p.builtin);
        }
    });
    g.on_fav(|i, on| {
        if let Some(p) = visible().get(i as usize) {
            st::db(|d| {
                let _ = d.set_fav(&p.id, on);
            });
            let f = st::db(|d| d.favs().unwrap_or_default());
            with(|s| s.favs = f);
            render_presets();
        }
    });
    g.on_dup(|i| {
        if let Some(mut p) = visible().get(i as usize).cloned() {
            p.id = format!("u{}", mm_store::now());
            p.name = format!("{} copy", p.name);
            p.group = "Yours".into();
            p.builtin = false;
            st::db(|d| {
                let _ = d.save_preset(&p);
            });
            load_presets();
            st::toast(format!("Duplicated as \"{}\". It's in the Yours group.", p.name), "ok");
        }
    });
    g.on_del(|i| {
        if let Some(p) = visible().get(i as usize).cloned() {
            if p.builtin {
                return;
            }
            st::confirm(&format!("Delete the preset \"{}\"?", p.name), "Delete", move |ok| {
                if ok {
                    st::db(|d| {
                        let _ = d.delete_preset(&p.id);
                    });
                    st::ui().global::<Pre>().set_sel(-1);
                    load_presets();
                }
            });
        }
    });
    g.on_save(|| {
        let ui_ = st::ui();
    let g = ui_.global::<Pre>();
        let Some(old) = sel() else { return };
        match serde_json::from_str::<Preset>(&g.get_json()) {
            Ok(mut p) => {
                if let Some(c) = &p.conv {
                    if mm_core::fmt::get(&c.fmt).is_none() {
                        g.set_err(ss(format!("Unknown format \"{}\".", c.fmt)));
                        return;
                    }
                    if let Err(e) = mm_core::plan::check_extra(&c.extra) {
                        g.set_err(ss(e.to_string()));
                        return;
                    }
                }
                p.id = old.id.clone();
                p.v = preset::SCHEMA;
                st::db(|d| {
                    let _ = d.save_preset(&p);
                });
                g.set_err(ss(""));
                load_presets();
                st::toast("Preset saved.", "ok");
            }
            Err(e) => g.set_err(ss(format!("Invalid JSON: {e}"))),
        }
    });
    g.on_use(|i| {
        if let Some(p) = visible().get(i as usize).cloned() {
            crate::screens::apply_preset_to_screen(&p);
        }
    });
    g.on_import(|| {
        let Some(path) = rfd::FileDialog::new().add_filter("Presets", &["json"]).pick_file() else { return };
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| preset::parse(&t).map_err(|e| e.to_string())) {
            Ok(list) => {
                let n = list.len();
                for mut p in list {
                    p.id = format!("u{}{}", mm_store::now(), p.id);
                    if p.group.is_empty() {
                        p.group = "Imported".into();
                    }
                    st::db(|d| {
                        let _ = d.save_preset(&p);
                    });
                }
                load_presets();
                st::toast(format!("Imported {n} preset{}.", if n == 1 { "" } else { "s" }), "ok");
            }
            Err(e) => st::toast(e, "err"),
        }
    });
    g.on_export_all(|| {
        let list = with(|s| s.presets.clone());
        export(&list, "MURAYON Media presets.json");
    });
    g.on_export_one(|i| {
        if let Some(p) = visible().get(i as usize).cloned() {
            export(&[p.clone()], &format!("{}.json", mm_core::name::clean(&p.name)));
        }
    });
    g.on_update(|| {
        let dst = with(|s| s.data.join("presets").join("builtin.json"));
        st::toast("Checking for preset updates…", "acc");
        std::thread::spawn(move || {
            let r = mm_engines::upd::update_presets(&dst);
            st::post(move || {
                match r {
                    Ok(m) => st::toast(m, "ok"),
                    Err(e) => st::toast(e, "err"),
                }
                load_presets();
            });
        });
    });
}

fn export(list: &[Preset], name: &str) {
    if let Some(p) = rfd::FileDialog::new().set_file_name(name).add_filter("JSON", &["json"]).save_file() {
        match std::fs::write(&p, preset::to_json(list)) {
            Ok(_) => st::toast(format!("Exported to {}.", st::fname(&p)), "ok"),
            Err(e) => st::toast(e.to_string(), "err"),
        }
    }
}

// ---------------------------------------------------------------- Batch & watch folders

fn all_media_presets() -> Vec<Preset> {
    with(|s| s.presets.iter().filter(|p| p.conv.is_some() || p.img.is_some()).cloned().collect())
}

pub fn batch_presets() {
    let mut names = vec!["Auto (keep format, fast copy when possible)".to_string()];
    names.extend(all_media_presets().iter().map(|p| p.name.clone()));
    st::ui().global::<Bt>().set_presets(st::strings(&names));
    render_watches();
}

fn batch_job(e: &st::Entry, idx: i32, beside: bool) -> Result<Job, String> {
    let ps = all_media_presets();
    let p = if idx > 0 { ps.get(idx as usize - 1).cloned() } else { None };
    match p {
        Some(p) => match (&p.conv, &p.img) {
            (_, Some(o)) if e.kind == "image" => conv::img_job(e, o, beside),
            (Some(c), _) if e.kind != "image" => conv::ff_job("batch", e, c, &p.name, beside),
            _ => Err(format!("\"{}\" doesn't apply to {} files", p.name, e.kind)),
        },
        None => {
            if e.kind == "image" {
                let ext = mm_core::fmt::ext_of(&e.path);
                let key = mm_core::fmt::get(&ext).filter(|f| f.kind == mm_core::fmt::Kind::Image).map(|f| f.key).unwrap_or("png");
                conv::img_job(e, &mm_core::ImgOpts { fmt: key.into(), keep_exif: true, ..Default::default() }, beside)
            } else {
                let ext = mm_core::fmt::ext_of(&e.path);
                let key = mm_core::fmt::get(&ext).map(|f| f.key).unwrap_or(if e.kind == "audio" { "m4a" } else { "mp4" });
                let mut c = mm_core::Conv::new(key);
                c.a.all_tracks = true;
                conv::ff_job("batch", e, &c, "", beside)
            }
        }
    }
}

fn render_watches() {
    let list: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
    let items: Vec<Watch> = list.iter().map(|(f, p, o, on)| Watch { folder: ss(f), preset: ss(p), out: ss(o), on: *on }).collect();
    st::ui().global::<Bt>().set_watches(st::model(items));
}

fn save_watches(list: &[(String, String, String, bool)]) {
    st::put("watches", &serde_json::to_string(list).unwrap_or_default());
    render_watches();
}

/// Called every few seconds: queue new, settled files in watched folders.
pub fn watch_tick() {
    let list: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
    for (folder, preset_id, out, on) in list {
        if !on {
            continue;
        }
        let mut found = vec![];
        files::walk(std::path::Path::new(&folder), false, &mut found);
        for f in found {
            if files::kind_str(&f).is_empty() || files::kind_str(&f) == "doc" {
                continue;
            }
            let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            let ready = with(|s| {
                let e = s.watch_seen.entry(f.clone()).or_insert((u64::MAX, 0));
                if e.1 == u32::MAX {
                    return false;
                }
                if e.0 == size && size > 0 {
                    e.1 += 1;
                } else {
                    e.0 = size;
                    e.1 = 0;
                }
                if e.1 >= 2 {
                    e.1 = u32::MAX;
                    true
                } else {
                    false
                }
            });
            if !ready {
                continue;
            }
            let p = all_media_presets().into_iter().position(|p| p.id == preset_id).map(|i| i as i32 + 1).unwrap_or(0);
            let preset_id = preset_id.clone();
            let out = out.clone();
            files::bg(move || {
                let probe = mm_engines::ff::probe(&f);
                st::post(move || {
                    let Ok(pr) = probe else { return };
                    let e = st::Entry { path: f.clone(), probe: Some(pr), kind: files::kind_str(&f).into(), ..Default::default() };
                    let prev = setting("dir_batch", "");
                    st::put("dir_batch", &out);
                    let r = batch_job(&e, p, false);
                    st::put("dir_batch", &prev);
                    match r {
                        Ok(j) => {
                            with(|s| s.q.add(j));
                            refresh_queue(true);
                        }
                        Err(err) => log::warn!("watch folder {preset_id}: {err}"),
                    }
                });
            });
        }
    }
}

/// Mark files already in watched folders as seen, so only new arrivals are processed.
pub fn watch_prime(folder: &str) {
    let mut found = vec![];
    files::walk(std::path::Path::new(folder), false, &mut found);
    with(|s| {
        for f in found {
            s.watch_seen.insert(f, (0, u32::MAX));
        }
    });
}

fn batch_setup() {
    let ui_ = st::ui();
    let g = ui_.global::<Bt>();
    g.on_import(|| files::pick_folder("batch"));
    g.on_queue_all(|| {
        let beside = st::ui().global::<Bt>().get_beside();
        let mut jobs = vec![];
        let mut errs = vec![];
        for e in files::entries("batch") {
            match batch_job(&e, e.preset, beside) {
                Ok(j) => jobs.push(j),
                Err(err) => errs.push(format!("{}: {err}", st::fname(&e.path))),
            }
        }
        queue(jobs, errs);
    });
    g.on_set_preset(|i, p| {
        with(|s| {
            if let Some(v) = s.files.get_mut("batch") {
                if i < 0 {
                    for e in v.iter_mut() {
                        e.preset = p;
                    }
                } else if let Some(e) = v.get_mut(i as usize) {
                    e.preset = p;
                }
            }
        });
        files::refresh("batch");
    });
    g.on_watch_add(|| {
        let Some(dir) = rfd::FileDialog::new().set_title("Folder to watch").pick_folder() else { return };
        let Some(out) = rfd::FileDialog::new().set_title("Where to save converted files").pick_folder() else { return };
        if out.starts_with(&dir) {
            st::toast("Pick an output folder outside the watched folder, or results would be processed again.", "warn");
            return;
        }
        let idx = st::ui().global::<Bt>().get_watch_preset();
        let pid = if idx > 0 { all_media_presets().get(idx as usize - 1).map(|p| p.id.clone()).unwrap_or_default() } else { String::new() };
        let mut list: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
        watch_prime(&st::disp(&dir));
        list.push((st::disp(&dir), pid, st::disp(&out), true));
        save_watches(&list);
    });
    g.on_watch_remove(|i| {
        let mut list: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
        if (i as usize) < list.len() {
            list.remove(i as usize);
        }
        save_watches(&list);
    });
    g.on_watch_toggle(|i, on| {
        let mut list: Vec<(String, String, String, bool)> = serde_json::from_str(&setting("watches", "[]")).unwrap_or_default();
        if let Some(w) = list.get_mut(i as usize) {
            w.3 = on;
            if on {
                watch_prime(&w.0.clone());
            }
        }
        save_watches(&list);
    });
}

pub fn batch_summary() {
    let all = files::entries("batch");
    let v = all.iter().filter(|e| e.kind == "video").count();
    let a = all.iter().filter(|e| e.kind == "audio").count();
    let i = all.iter().filter(|e| e.kind == "image").count();
    let total: u64 = all.iter().filter_map(|e| std::fs::metadata(&e.path).ok()).map(|m| m.len()).sum();
    st::ui().global::<Bt>().set_summary(ss(format!("{} files · {v} video, {a} audio, {i} images · {}", all.len(), size::bytes(total))));
}

// ---------------------------------------------------------------- Setup

pub fn setup() {
    let u = st::ui();
    let q = u.global::<Q>();
    q.set_conc(ss(setting("conc", "2")));
    q.on_act(|a, id| job_act(&a, id as i64));
    q.on_hold(|on| {
        with(|s| s.q.hold(on));
        refresh_queue(true);
    });
    q.on_clear_done(|| {
        with(|s| s.q.clear_done());
        refresh_queue(true);
    });
    q.on_set_conc(|v| {
        st::put("conc", &v);
        st::ui().global::<Q>().set_conc(v.clone());
        st::ui().global::<Set>().set_conc(v);
        crate::prefs::apply_queue();
    });
    let h = u.global::<Hist>();
    h.on_search(|t| {
        with(|s| s.hist_q = t.to_string());
        refresh_history();
    });
    h.on_act(|a, id| job_act(&a, id as i64));
    h.on_clear(|| {
        st::confirm("Clear the entire processing history? Your files aren't affected.", "Clear history", |ok| {
            if ok {
                st::db(|d| {
                    let _ = d.clear_history(None);
                });
                refresh_history();
                refresh_recent();
            }
        });
    });
    h.on_export(|| {
        let list = st::db(|d| d.history("", 100_000).unwrap_or_default());
        if let Some(p) = rfd::FileDialog::new().set_file_name("MURAYON Media history.csv").add_filter("CSV", &["csv"]).save_file() {
            let mut out = String::from("finished,tool,title,state,input,output,input_bytes,output_bytes,error\n");
            let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
            for j in list {
                out.push_str(&format!("{},{},{},{},{},{},{},{},{}\n", j.ended, j.tool, q(&j.title), j.state.key(), q(&j.inp), q(&j.out), j.in_size, j.out_size, q(&j.err)));
            }
            match std::fs::write(&p, out) {
                Ok(_) => st::toast("History exported.", "ok"),
                Err(e) => st::toast(e.to_string(), "err"),
            }
        }
    });
    preset_setup();
    batch_setup();
    load_presets();
    refresh_history();
    refresh_recent();
}

/// Things to do when a job ends (UI thread).
pub fn job_ended(j: Job) {
    refresh_queue(true);
    refresh_recent();
    refresh_history();
    if j.state == State::Done {
        if j.preset == "replace-original" {
            crate::tools::finish_replace(&j);
        }
        if j.tool == "image" {
            crate::screens::image_done(&j);
        }
        if j.tool == "compress" {
            let r = if j.in_size > 0 { (1.0 - j.out_size as f64 / j.in_size as f64) * 100.0 } else { 0.0 };
            st::ui().global::<Cmp>().set_last(ss(format!("{}: {} → {} ({}{:.0}%)", st::fname(std::path::Path::new(&j.out)), size::bytes(j.in_size), size::bytes(j.out_size), if r >= 0.0 { "−" } else { "+" }, r.abs())));
        }
        if crate::prefs::on("notify_done", true) {
            crate::win::notify("Finished", &format!("{}", j.title));
        }
    } else if j.state == State::Failed && crate::prefs::on("notify_fail", true) {
        crate::win::notify("Couldn't finish", &format!("{}: {}", j.title, j.err));
    }
    let _ = (PathBuf::new(), matches!(j.task, Some(Task::Dl { .. })));
}
