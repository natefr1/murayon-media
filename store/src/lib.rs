//! Local SQLite storage: settings, persistent queue and history, presets, performance stats.

use mm_core::job::{Job, State};
use mm_core::preset::Preset;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum DbErr {
    #[error("database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("data: {0}")]
    Json(#[from] serde_json::Error),
}

pub type R<T> = Result<T, DbErr>;

pub struct Db {
    c: Connection,
}

const MIGRATIONS: &[&str] = &[
    // v1
    "CREATE TABLE settings (k TEXT PRIMARY KEY, v TEXT NOT NULL);
     CREATE TABLE jobs (id INTEGER PRIMARY KEY AUTOINCREMENT, state TEXT NOT NULL, prio INTEGER NOT NULL DEFAULT 0,
        tool TEXT NOT NULL DEFAULT '', title TEXT NOT NULL DEFAULT '', created INTEGER NOT NULL, ended INTEGER NOT NULL DEFAULT 0,
        hidden INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL);
     CREATE INDEX jobs_state ON jobs(state);
     CREATE INDEX jobs_ended ON jobs(ended);
     CREATE TABLE presets (id TEXT PRIMARY KEY, data TEXT NOT NULL, fav INTEGER NOT NULL DEFAULT 0, sort INTEGER NOT NULL DEFAULT 0);
     CREATE TABLE stats (enc TEXT NOT NULL, px INTEGER NOT NULL, speed REAL NOT NULL, n INTEGER NOT NULL, PRIMARY KEY(enc, px));",
    // v2: favorites for built-in presets live here too.
    "CREATE TABLE favs (id TEXT PRIMARY KEY);",
];

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> R<Db> {
        let c = Connection::open(path)?;
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=3000;")?;
        let mut db = Db { c };
        db.migrate()?;
        Ok(db)
    }

    pub fn memory() -> R<Db> {
        let mut db = Db { c: Connection::open_in_memory()? };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> R<()> {
        let v: i64 = self.c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(v as usize) {
            let tx = self.c.transaction()?;
            tx.execute_batch(m)?;
            tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
            tx.commit()?;
        }
        Ok(())
    }

    // ---------- settings ----------

    pub fn get(&self, k: &str) -> Option<String> {
        self.c.query_row("SELECT v FROM settings WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn get_or(&self, k: &str, d: &str) -> String {
        self.get(k).unwrap_or_else(|| d.to_string())
    }
    pub fn get_bool(&self, k: &str, d: bool) -> bool {
        self.get(k).map(|v| v == "1" || v == "true").unwrap_or(d)
    }
    pub fn get_num(&self, k: &str, d: f64) -> f64 {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
    pub fn set(&self, k: &str, v: &str) -> R<()> {
        self.c.execute("INSERT INTO settings(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
        Ok(())
    }
    pub fn set_bool(&self, k: &str, v: bool) -> R<()> {
        self.set(k, if v { "1" } else { "0" })
    }
    pub fn all_settings(&self) -> R<Vec<(String, String)>> {
        let mut s = self.c.prepare("SELECT k, v FROM settings ORDER BY k")?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }
    pub fn export_settings(&self) -> R<String> {
        let m: serde_json::Map<String, serde_json::Value> = self.all_settings()?.into_iter().map(|(k, v)| (k, serde_json::Value::String(v))).collect();
        Ok(serde_json::to_string_pretty(&serde_json::json!({ "app": "MURAYON Media", "v": 1, "settings": m }))?)
    }
    pub fn import_settings(&self, json: &str) -> R<usize> {
        let v: serde_json::Value = serde_json::from_str(json)?;
        let mut n = 0;
        if let Some(m) = v.get("settings").and_then(|s| s.as_object()) {
            for (k, v) in m {
                if let Some(s) = v.as_str() {
                    self.set(k, s)?;
                    n += 1;
                }
            }
        }
        Ok(n)
    }

    // ---------- jobs ----------

    pub fn add_job(&self, j: &mut Job) -> R<i64> {
        if j.created == 0 {
            j.created = now();
        }
        self.c.execute(
            "INSERT INTO jobs(state, prio, tool, title, created, ended, data) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![j.state.key(), j.prio, j.tool, j.title, j.created, j.ended, serde_json::to_string(j)?],
        )?;
        j.id = self.c.last_insert_rowid();
        self.save_job(j)?;
        Ok(j.id)
    }

    pub fn save_job(&self, j: &Job) -> R<()> {
        let mut store = j.clone();
        store.log.clear();
        if store.state == State::Running {
            store.pct = 0.0;
        }
        self.c.execute(
            "UPDATE jobs SET state=?2, prio=?3, title=?4, ended=?5, data=?6 WHERE id=?1",
            params![j.id, j.state.key(), j.prio, j.title, j.ended, serde_json::to_string(&store)?],
        )?;
        Ok(())
    }

    /// Unfinished jobs to restore after a restart. Jobs that were running go back to waiting.
    pub fn open_jobs(&self) -> R<Vec<Job>> {
        let mut s = self.c.prepare("SELECT data FROM jobs WHERE state IN ('waiting','running','paused') ORDER BY prio DESC, id ASC")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = vec![];
        for d in rows.flatten() {
            if let Ok(mut j) = serde_json::from_str::<Job>(&d) {
                if j.state == State::Running {
                    j.state = State::Waiting;
                    j.notes.push("Restarted after MURAYON Media was closed.".into());
                }
                j.pct = 0.0;
                out.push(j);
            }
        }
        Ok(out)
    }

    pub fn history(&self, q: &str, limit: usize) -> R<Vec<Job>> {
        let like = format!("%{}%", q.replace('%', "\\%").replace('_', "\\_"));
        let mut s = self.c.prepare(
            "SELECT data FROM jobs WHERE state IN ('done','failed','canceled') AND hidden=0 AND (?1='' OR title LIKE ?2 ESCAPE '\\' OR tool LIKE ?2 ESCAPE '\\')
             ORDER BY ended DESC, id DESC LIMIT ?3",
        )?;
        let rows = s.query_map(params![q, like, limit as i64], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter_map(|d| serde_json::from_str(&d).ok()).collect())
    }

    pub fn recent_done(&self, limit: usize) -> R<Vec<Job>> {
        let mut s = self.c.prepare("SELECT data FROM jobs WHERE state='done' AND hidden=0 ORDER BY ended DESC LIMIT ?1")?;
        let rows = s.query_map([limit as i64], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter_map(|d| serde_json::from_str(&d).ok()).collect())
    }

    pub fn hide_job(&self, id: i64) -> R<()> {
        self.c.execute("UPDATE jobs SET hidden=1 WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn clear_history(&self, older_than_days: Option<u32>) -> R<usize> {
        let n = match older_than_days {
            Some(d) => self.c.execute("DELETE FROM jobs WHERE state IN ('done','failed','canceled') AND ended < ?1", [now() - d as i64 * 86400])?,
            None => self.c.execute("DELETE FROM jobs WHERE state IN ('done','failed','canceled')", [])?,
        };
        let _ = self.c.execute_batch("PRAGMA optimize;");
        Ok(n)
    }

    /// Any finished or open job already producing this output, used to avoid duplicates.
    pub fn has_url(&self, url: &str) -> R<bool> {
        let n: i64 = self.c.query_row("SELECT COUNT(*) FROM jobs WHERE tool='download' AND state IN ('waiting','running','paused') AND data LIKE ?1", [format!("%\"url\":\"{}\"%", url.replace('"', ""))], |r| r.get(0))?;
        Ok(n > 0)
    }

    // ---------- presets ----------

    pub fn presets(&self) -> R<Vec<Preset>> {
        let mut s = self.c.prepare("SELECT data FROM presets ORDER BY sort, id")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter_map(|d| serde_json::from_str(&d).ok()).collect())
    }
    pub fn save_preset(&self, p: &Preset) -> R<()> {
        self.c.execute("INSERT INTO presets(id, data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![p.id, serde_json::to_string(p)?])?;
        Ok(())
    }
    pub fn delete_preset(&self, id: &str) -> R<()> {
        self.c.execute("DELETE FROM presets WHERE id=?1", [id])?;
        self.c.execute("DELETE FROM favs WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn favs(&self) -> R<Vec<String>> {
        let mut s = self.c.prepare("SELECT id FROM favs")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().collect())
    }
    pub fn set_fav(&self, id: &str, on: bool) -> R<()> {
        if on {
            self.c.execute("INSERT OR IGNORE INTO favs(id) VALUES(?1)", [id])?;
        } else {
            self.c.execute("DELETE FROM favs WHERE id=?1", [id])?;
        }
        Ok(())
    }

    // ---------- performance history (for estimates) ----------

    fn px_bucket(px: u64) -> i64 {
        match px {
            0 => 0,
            p if p <= 640 * 360 => 1,
            p if p <= 1280 * 720 => 2,
            p if p <= 1920 * 1080 => 3,
            p if p <= 2560 * 1440 => 4,
            p if p <= 3840 * 2160 => 5,
            _ => 6,
        }
    }

    pub fn record_speed(&self, enc: &str, px: u64, speed: f64) -> R<()> {
        if speed <= 0.0 || !speed.is_finite() {
            return Ok(());
        }
        let b = Self::px_bucket(px);
        self.c.execute(
            "INSERT INTO stats(enc, px, speed, n) VALUES(?1,?2,?3,1)
             ON CONFLICT(enc, px) DO UPDATE SET speed=(speed*MIN(n,19)+excluded.speed)/(MIN(n,19)+1), n=n+1",
            params![enc, b, speed],
        )?;
        Ok(())
    }

    pub fn speed(&self, enc: &str, px: u64) -> f64 {
        self.c.query_row("SELECT speed FROM stats WHERE enc=?1 AND px=?2", params![enc, Self::px_bucket(px)], |r| r.get(0)).unwrap_or(0.0)
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn roundtrip() {
        let db = Db::memory().unwrap();
        db.set("out", "C:/x").unwrap();
        assert_eq!(db.get("out").as_deref(), Some("C:/x"));
        let mut j = Job { tool: "video".into(), title: "a.mp4".into(), state: State::Running, ..Default::default() };
        db.add_job(&mut j).unwrap();
        assert!(j.id > 0);
        let open = db.open_jobs().unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].state, State::Waiting);
        j.state = State::Done;
        j.ended = now();
        db.save_job(&j).unwrap();
        assert_eq!(db.open_jobs().unwrap().len(), 0);
        assert_eq!(db.history("a.mp", 10).unwrap().len(), 1);
        db.record_speed("libx264", 1920 * 1080, 2.0).unwrap();
        db.record_speed("libx264", 1920 * 1080, 4.0).unwrap();
        assert!((db.speed("libx264", 1920 * 1080) - 3.0).abs() < 1e-9);
        let ex = db.export_settings().unwrap();
        let db2 = Db::memory().unwrap();
        assert_eq!(db2.import_settings(&ex).unwrap(), 1);
        assert_eq!(db.clear_history(None).unwrap(), 1);
    }
}
