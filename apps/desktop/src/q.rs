//! The persistent job queue. Jobs run on worker threads; the UI polls snapshots.

use mm_core::job::{Job, State, Task};
use mm_engines::ff::{Ctl, Prog};
use mm_engines::run::{self, End};
use mm_store::Db;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Inner {
    pub jobs: Vec<Job>,
    ctl: HashMap<i64, Ctl>,
    pub conc: usize,
    pub dl_conc: usize,
    pub held: bool,
    pub ver: u64,
    pub archive: Option<PathBuf>,
    pub history: bool,
    /// Bytes written by running jobs at the last sample, for disk throughput.
    pub written: u64,
}

pub struct Queue {
    pub m: Mutex<Inner>,
    pub db: Arc<Mutex<Db>>,
    work: PathBuf,
    /// Called on the worker thread when a job ends.
    pub on_end: Mutex<Option<Box<dyn Fn(Job) + Send + Sync>>>,
}

fn now() -> i64 {
    mm_store::now()
}

fn is_dl(j: &Job) -> bool {
    matches!(j.task, Some(Task::Dl { .. }))
}

fn fmt_eta(s: f64) -> String {
    if s <= 0.0 || !s.is_finite() {
        return String::new();
    }
    mm_core::size::hms(s) + " left"
}

impl Queue {
    pub fn new(db: Arc<Mutex<Db>>, work: PathBuf) -> Arc<Queue> {
        let q = Arc::new(Queue {
            m: Mutex::new(Inner { jobs: vec![], ctl: HashMap::new(), conc: 2, dl_conc: 2, held: false, ver: 1, archive: None, history: true, written: 0 }),
            db,
            work,
            on_end: Mutex::new(None),
        });
        let restored = q.db.lock().unwrap().open_jobs().unwrap_or_default();
        {
            let mut m = q.m.lock().unwrap();
            for mut j in restored {
                if j.state == State::Paused && !is_dl(&j) {
                    j.state = State::Waiting;
                }
                m.jobs.push(j);
            }
        }
        let q2 = q.clone();
        std::thread::Builder::new().name("queue".into()).spawn(move || q2.sched()).ok();
        q
    }

    /// Paths of outputs that queued or running jobs will write, so new jobs don't collide.
    pub fn reserved(&self) -> HashSet<PathBuf> {
        self.m.lock().unwrap().jobs.iter().filter(|j| j.state.open()).map(|j| PathBuf::from(&j.out)).collect()
    }

    pub fn add(&self, mut j: Job) -> i64 {
        j.state = State::Waiting;
        j.created = now();
        let _ = self.db.lock().unwrap().add_job(&mut j);
        let id = j.id;
        let mut m = self.m.lock().unwrap();
        m.jobs.push(j);
        m.ver += 1;
        id
    }

    pub fn snapshot(&self) -> (u64, Vec<Job>, bool) {
        let m = self.m.lock().unwrap();
        (m.ver, m.jobs.clone(), m.held)
    }

    pub fn ver(&self) -> u64 {
        self.m.lock().unwrap().ver
    }

    fn save(&self, j: &Job) {
        let _ = self.db.lock().unwrap().save_job(j);
    }

    pub fn act(&self, what: &str, id: i64) {
        let mut m = self.m.lock().unwrap();
        let Some(i) = m.jobs.iter().position(|j| j.id == id) else { return };
        match what {
            "cancel" => match m.jobs[i].state {
                State::Running | State::Paused => {
                    if let Some(c) = m.ctl.get(&id) {
                        c.set_pause(false);
                        c.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    if m.jobs[i].state == State::Paused && !m.ctl.contains_key(&id) {
                        m.jobs[i].state = State::Canceled;
                        m.jobs[i].ended = now();
                        let j = m.jobs[i].clone();
                        drop(m);
                        self.save(&j);
                        return self.bump();
                    }
                }
                State::Waiting => {
                    m.jobs[i].state = State::Canceled;
                    m.jobs[i].ended = now();
                    let j = m.jobs[i].clone();
                    drop(m);
                    self.save(&j);
                    return self.bump();
                }
                _ => {}
            },
            "pause" => {
                if m.jobs[i].state == State::Running {
                    if let Some(c) = m.ctl.get(&id) {
                        c.set_pause(true);
                    }
                    m.jobs[i].state = State::Paused;
                    m.jobs[i].stage = "Paused".into();
                }
            }
            "resume" => {
                if m.jobs[i].state == State::Paused {
                    if let Some(c) = m.ctl.get(&id) {
                        c.set_pause(false);
                        m.jobs[i].state = State::Running;
                        m.jobs[i].stage.clear();
                    } else {
                        m.jobs[i].state = State::Waiting;
                    }
                }
            }
            "retry" => {
                if matches!(m.jobs[i].state, State::Failed | State::Canceled) {
                    let j = &mut m.jobs[i];
                    j.state = State::Waiting;
                    j.err.clear();
                    j.pct = 0.0;
                    j.tries += 1;
                    j.ended = 0;
                    let j = j.clone();
                    drop(m);
                    self.save(&j);
                    return self.bump();
                }
            }
            "up" | "down" => {
                let dir: isize = if what == "up" { -1 } else { 1 };
                let mut k = i as isize + dir;
                while k >= 0 && (k as usize) < m.jobs.len() && m.jobs[k as usize].state != State::Waiting {
                    k += dir;
                }
                if k >= 0 && (k as usize) < m.jobs.len() {
                    m.jobs.swap(i, k as usize);
                }
            }
            "top" => {
                let max = m.jobs.iter().map(|j| j.prio).max().unwrap_or(0);
                m.jobs[i].prio = max + 1;
                let j = m.jobs[i].clone();
                drop(m);
                self.save(&j);
                return self.bump();
            }
            "remove" => {
                if !m.jobs[i].state.open() {
                    m.jobs.remove(i);
                }
            }
            _ => {}
        }
        m.ver += 1;
    }

    fn bump(&self) {
        self.m.lock().unwrap().ver += 1;
    }

    pub fn hold(&self, on: bool) {
        let mut m = self.m.lock().unwrap();
        m.held = on;
        m.ver += 1;
    }

    pub fn clear_done(&self) {
        let mut m = self.m.lock().unwrap();
        m.jobs.retain(|j| j.state.open());
        m.ver += 1;
    }

    pub fn set_conc(&self, n: usize, dl: usize) {
        let mut m = self.m.lock().unwrap();
        m.conc = n.clamp(1, 16);
        m.dl_conc = dl.clamp(1, 8);
    }

    pub fn running(&self) -> usize {
        self.m.lock().unwrap().jobs.iter().filter(|j| j.state == State::Running).count()
    }

    /// Cancel everything on exit. Unfinished jobs stay saved and resume next launch.
    pub fn shutdown(&self) {
        let m = self.m.lock().unwrap();
        for c in m.ctl.values() {
            c.set_pause(false);
            c.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn sched(self: Arc<Self>) {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let next = {
                let mut m = self.m.lock().unwrap();
                if m.held {
                    continue;
                }
                let run_ff = m.jobs.iter().filter(|j| matches!(j.state, State::Running) && !is_dl(j)).count();
                let run_dl = m.jobs.iter().filter(|j| matches!(j.state, State::Running) && is_dl(j)).count();
                let (conc, dl_conc) = (m.conc, m.dl_conc);
                let best = m
                    .jobs
                    .iter()
                    .enumerate()
                    .filter(|(_, j)| j.state == State::Waiting && if is_dl(j) { run_dl < dl_conc } else { run_ff < conc })
                    .max_by_key(|(i, j)| (j.prio, -(*i as i64)))
                    .map(|(i, _)| i);
                match best {
                    Some(i) => {
                        let ctl = Ctl::default();
                        let j = &mut m.jobs[i];
                        j.state = State::Running;
                        j.started = now();
                        j.pct = 0.0;
                        j.err.clear();
                        let job = j.clone();
                        m.ctl.insert(job.id, ctl.clone());
                        m.ver += 1;
                        Some((job, ctl))
                    }
                    None => None,
                }
            };
            if let Some((job, ctl)) = next {
                self.save(&job);
                let q = self.clone();
                std::thread::Builder::new().name(format!("job-{}", job.id)).spawn(move || q.work(job, ctl)).ok();
            }
        }
    }

    fn work(self: Arc<Self>, mut job: Job, ctl: Ctl) {
        let id = job.id;
        let dir = self.work.join(format!("job{id}"));
        // The estimate is stored in out_size until the job finishes.
        let need = if matches!(job.task, Some(Task::Dl { .. })) { 0 } else { job.out_size };
        let archive = self.m.lock().unwrap().archive.clone();
        let me = self.clone();
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut last_bytes = 0u64;
        let started = Instant::now();
        let mut on = |p: &Prog| {
            if last.elapsed() < Duration::from_millis(200) && p.pct < 99.9 {
                return;
            }
            last = Instant::now();
            let mut m = me.m.lock().unwrap();
            if p.bytes > last_bytes {
                m.written += p.bytes - last_bytes;
                last_bytes = p.bytes;
            }
            if let Some(j) = m.jobs.iter_mut().find(|j| j.id == id) {
                j.pct = p.pct;
                j.stage = p.stage.clone();
                j.fps = p.fps;
                let dl = matches!(j.task, Some(Task::Dl { .. }));
                j.speed = if dl {
                    if p.speed > 0.0 { format!("{}/s", mm_core::size::bytes(p.speed as u64)) } else { String::new() }
                } else if p.speed > 0.0 {
                    format!("{:.1}× · {:.0} fps", p.speed, p.fps)
                } else {
                    String::new()
                };
                j.eta = fmt_eta(p.eta);
            }
            m.ver += 1;
        };
        let reserved = {
            let r: HashSet<PathBuf> = self.m.lock().unwrap().jobs.iter().filter(|j| j.state.open() && j.id != id).map(|j| PathBuf::from(&j.out)).collect();
            r
        };
        let taken = |p: &Path| reserved.contains(p);
        let end = run::run(&mut job, &dir, need, archive.as_deref(), &ctl, &taken, &mut on);
        let _ = std::fs::remove_dir_all(&dir);
        let elapsed = started.elapsed().as_secs_f64();
        let mut m = self.m.lock().unwrap();
        m.ctl.remove(&id);
        let Some(j) = m.jobs.iter_mut().find(|j| j.id == id) else { return };
        j.out = job.out.clone();
        j.out_size = job.out_size;
        j.notes = job.notes.clone();
        j.hw = job.hw;
        j.speed.clear();
        j.eta.clear();
        j.ended = now();
        match end {
            End::Done => {
                j.state = State::Done;
                j.pct = 100.0;
                j.stage.clear();
            }
            End::Canceled => {
                j.state = State::Canceled;
                j.stage.clear();
            }
            End::Paused => {
                j.state = State::Paused;
                j.stage = "Paused".into();
                j.ended = 0;
            }
            End::Failed(e) => {
                j.state = State::Failed;
                j.err = e.lines().next().unwrap_or("").to_string();
                j.log = e.clone();
                if !e.lines().skip(1).collect::<Vec<_>>().is_empty() {
                    j.notes.push(e.lines().skip(1).collect::<Vec<_>>().join(" "));
                }
                j.stage.clear();
                // One automatic retry for downloads that failed on the network.
                let transient = e.contains("Couldn't reach") || e.contains("timed out") || e.contains("Connection");
                if matches!(j.task, Some(Task::Dl { .. })) && transient && j.tries == 0 {
                    j.tries = 1;
                    j.state = State::Waiting;
                    j.ended = 0;
                    j.notes.push("Retrying after a network error.".into());
                }
            }
        }
        let snapshot = j.clone();
        m.ver += 1;
        let hist = m.history;
        drop(m);
        if hist || snapshot.state.open() {
            self.save(&snapshot);
        } else {
            let db = self.db.lock().unwrap();
            let _ = db.save_job(&snapshot);
            let _ = db.hide_job(snapshot.id);
        }
        if snapshot.state == State::Done && !snapshot.enc.is_empty() && elapsed > 1.0 {
            if let Some(Task::Ff { dur, steps, .. }) = &snapshot.task {
                if *dur > 0.0 {
                    let px = snapshot.dims.split('×').filter_map(|v| v.parse::<u64>().ok()).product::<u64>();
                    let _ = self.db.lock().unwrap().record_speed(&snapshot.enc, px, dur * steps.len() as f64 / elapsed / steps.len() as f64);
                }
            }
        }
        if let Some(f) = self.on_end.lock().unwrap().as_ref() {
            f(snapshot);
        }
    }

    pub fn take_written(&self) -> u64 {
        let mut m = self.m.lock().unwrap();
        std::mem::take(&mut m.written)
    }
}
