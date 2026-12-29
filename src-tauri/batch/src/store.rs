use super::*;
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs::File, path::Path};

const MAX_FAILURE_DETAIL_BYTES: usize = 1024;

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub struct Store {
    db: Connection,
    _owner: File,
}

impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        std::fs::create_dir_all(home)?;
        // Only the owner may recover interrupted work.
        let owner = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(home.join("batch.lock"))?;
        owner.try_lock()?;
        let mut db = Connection::open(home.join("batch-v1.sqlite"))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS jobs(
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 used INTEGER NOT NULL DEFAULT 0,
                 fingerprint BLOB UNIQUE,
                 options TEXT NOT NULL,
                 state TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS items(
                 job INTEGER REFERENCES jobs ON DELETE CASCADE,
                 id INTEGER,
                 song TEXT NOT NULL,
                 state TEXT NOT NULL DEFAULT 'pending',
                 generation INTEGER NOT NULL DEFAULT 0,
                 result TEXT,
                 elapsed INTEGER NOT NULL DEFAULT 0,
                 PRIMARY KEY(job,id)
             );
             CREATE TRIGGER IF NOT EXISTS account AFTER UPDATE OF result ON items BEGIN
                 UPDATE jobs SET used=used+coalesce(length(CAST(new.result AS BLOB)),0)
                    -coalesce(length(CAST(old.result AS BLOB)),0) WHERE id=new.job;
             END;
             CREATE INDEX IF NOT EXISTS queue ON items(job,state,id);",
        )?;
        let tx = db.transaction()?;
        tx.execute("UPDATE jobs SET state='paused' WHERE state='running'", [])?;
        tx.execute(
            "UPDATE items SET state='pending' WHERE state='processing'",
            [],
        )?;
        tx.commit()?;
        Ok(Self { db, _owner: owner })
    }

    pub fn create(&mut self, options: Options, songs: Vec<Song>) -> Result<i64> {
        self.create_items(options, songs.into_iter().map(NewItem::Ready).collect())
    }

    pub fn create_items(&mut self, options: Options, mut items: Vec<NewItem>) -> Result<i64> {
        ensure!(
            !options.fields.is_empty() && !options.sources.is_empty(),
            "未选择字段或来源"
        );
        items.retain(|item| match item {
            NewItem::Ready(song) => song.eligible(&options),
            NewItem::Failed { .. } => true,
        });
        items.sort_by(|a, b| a.path().cmp(b.path()));
        items.dedup_by(|a, b| a.path() == b.path());
        ensure!(
            (1..=10000).contains(&items.len()),
            "符合条件的曲目数量应为 1–10000"
        );
        let mut prepared = Vec::with_capacity(items.len());
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&options)?);
        for item in items {
            match item {
                NewItem::Ready(song) => {
                    let raw_song = serde_json::to_string(&song)?;
                    hash.update(raw_song.as_bytes());
                    prepared.push((raw_song, "pending", None));
                }
                NewItem::Failed { path, detail } => {
                    let song = Song {
                        path,
                        ..Default::default()
                    };
                    let raw_song = serde_json::to_string(&song)?;
                    let detail = truncate_utf8(&detail, MAX_FAILURE_DETAIL_BYTES);
                    let raw_result = json!({"error": "snapshot", "detail": detail}).to_string();
                    hash.update(b"failed\0");
                    hash.update(raw_song.as_bytes());
                    hash.update(raw_result.as_bytes());
                    prepared.push((raw_song, "permanent", Some(raw_result)));
                }
            }
        }
        let key = hash.finalize().to_vec();
        let tx = self.db.transaction()?;
        // An expired snapshot must not prevent a newly authorized job.
        tx.execute(
            "UPDATE jobs SET fingerprint=NULL WHERE fingerprint=? AND EXISTS(
                SELECT 1 FROM items WHERE job=jobs.id AND state='expired')",
            [&key],
        )?;
        if let Some(id) = tx
            .query_row("SELECT id FROM jobs WHERE fingerprint=?", [&key], |r| {
                r.get(0)
            })
            .optional()?
        {
            return Ok(id);
        }
        tx.execute(
            "DELETE FROM jobs WHERE state IN ('completed','cancelled') AND id NOT IN
 (SELECT id FROM jobs ORDER BY id DESC LIMIT 15)",
            [],
        )?;
        ensure!(
            tx.query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, i64>(0))? < 16,
            "请清理历史或取消旧任务"
        );
        tx.execute(
            "INSERT INTO jobs(fingerprint,options,state) VALUES(?,?,'created')",
            params![key, serde_json::to_string(&options)?],
        )?;
        let id = tx.last_insert_rowid();
        let mut bytes = 0;
        let mut used: i64 = 0;
        {
            let mut insert =
                tx.prepare("INSERT INTO items(job,id,song,state,result) VALUES(?,?,?,?,?)")?;
            for (i, (raw_song, state, raw_result)) in prepared.iter().enumerate() {
                bytes += raw_song.len();
                ensure!(
                    raw_song.len() <= 65536 && bytes <= 16 * 1024 * 1024,
                    "曲目快照过大"
                );
                if let Some(result) = raw_result {
                    used += result.len() as i64;
                }
                insert.execute(params![id, i as i64 + 1, raw_song, state, raw_result])?;
            }
        }
        if used > 0 {
            tx.execute("UPDATE jobs SET used=? WHERE id=?", params![used, id])?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn control(&mut self, id: i64, action: Action) -> Result<()> {
        let tx = self.db.transaction()?;
        let state: String =
            tx.query_row("SELECT state FROM jobs WHERE id=?", [id], |r| r.get(0))?;
        let next = match (action, state.as_str()) {
            (Action::Start, "created") | (Action::Resume, "paused") => {
                let has_pending: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM items WHERE job=? AND state='pending')",
                    [id],
                    |r| r.get(0),
                )?;
                if has_pending { "running" } else { "completed" }
            }
            (Action::Pause, "running") => {
                tx.execute(
                    "UPDATE items SET state='pending' WHERE job=? AND state='processing'",
                    [id],
                )?;
                "paused"
            }
            (Action::Cancel, "created" | "running" | "paused") => {
                tx.execute("UPDATE items SET state='cancelled' WHERE job=? AND state IN ('pending','processing')",[id])?;
                tx.execute("UPDATE jobs SET fingerprint=NULL WHERE id=?", [id])?;
                "cancelled"
            }
            (Action::Retry(item), "running" | "completed" | "paused") => {
                ensure!(
                    tx.execute(
                        "UPDATE items SET state='pending',result=NULL,elapsed=0 \
                         WHERE job=? AND id=? \
                         AND state IN ('temporary','permanent','unmatched','ambiguous','review') \
                         AND json_extract(song, '$.stamp') != ''",
                        params![id, item]
                    )? == 1,
                    "不可重试"
                );
                if state == "paused" {
                    "paused"
                } else {
                    "running"
                }
            }
            (Action::Clear, "completed" | "cancelled") => {
                tx.execute("DELETE FROM jobs WHERE id=?", [id])?;
                return Ok(tx.commit()?);
            }
            _ => anyhow::bail!("当前状态不支持该操作"),
        };
        tx.execute("UPDATE jobs SET state=? WHERE id=?", params![next, id])?;
        Ok(tx.commit()?)
    }

    pub fn claim(&mut self) -> Result<Option<Claim>> {
        let tx = self.db.transaction()?;
        let row = tx
            .query_row(
                "SELECT j.id,i.id,i.generation+1,i.song,j.options FROM jobs j CROSS JOIN items i
                 WHERE j.state='running' AND i.job=j.id AND i.state='pending' ORDER BY j.id,i.id LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((job, item, generation, s, o)) = row else {
            return Ok(None);
        };
        let claim = Claim {
            job,
            item,
            generation,
            song: serde_json::from_str(&s)?,
            options: serde_json::from_str(&o)?,
        };
        tx.execute(
            "UPDATE items SET state='processing',generation=? WHERE job=? AND id=?",
            params![generation, job, item],
        )?;
        tx.commit()?;
        Ok(Some(claim))
    }

    pub fn active(&self, c: &Claim) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM items WHERE job=? AND id=? AND generation=? AND state='processing')",params![c.job,c.item,c.generation],|r|r.get(0))?)
    }

    pub fn finish(
        &mut self,
        c: &Claim,
        outcome: Outcome,
        result: serde_json::Value,
        ms: i64,
    ) -> Result<bool> {
        if !self.active(c)? {
            return Ok(false);
        }
        let tx = self.db.transaction()?;
        let mut raw = result.to_string();
        let mut state = serde_json::to_value(outcome)?;
        let used: i64 = tx.query_row("SELECT used FROM jobs WHERE id=?", [c.job], |r| r.get(0))?;
        if raw.len() > 512 * 1024 || used + raw.len() as i64 > 64 * 1024 * 1024 {
            raw = r#"{"error":"result_limit"}"#.into();
            state = serde_json::to_value(Outcome::Permanent)?;
        }
        tx.execute(
            "UPDATE items SET state=?,result=?,elapsed=? WHERE job=? AND id=?",
            params![state.as_str(), raw, ms, c.job, c.item],
        )?;
        tx.execute("UPDATE jobs SET state='completed' WHERE id=? AND NOT EXISTS(SELECT 1 FROM items WHERE job=? AND state IN ('processing','pending'))",params![c.job,c.job])?;
        tx.commit()?;
        Ok(true)
    }

    pub fn job(&self, id: i64) -> Result<Job> {
        let (state, raw) =
            self.db
                .query_row("SELECT state,options FROM jobs WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get::<_, String>(1)?))
                })?;
        let counts = self
            .db
            .prepare("SELECT state,count(*) FROM items WHERE job=? GROUP BY state")?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Job {
            id,
            state,
            options: serde_json::from_str(&raw)?,
            counts,
        })
    }

    pub fn jobs(&self) -> Result<Vec<Job>> {
        self.db
            .prepare("SELECT id FROM jobs ORDER BY id DESC")?
            .query_map([], |r| r.get(0))?
            .map(|id| self.job(id?))
            .collect()
    }

    pub fn expire(&mut self, job: i64, item: i64) -> Result<()> {
        self.db.execute("UPDATE items SET state='expired',result=NULL WHERE job=? AND id=? AND state IN ('review','ambiguous')",params![job,item])?;
        Ok(())
    }

    pub fn page(&self, job: i64, after: i64, limit: i64) -> Result<Vec<Item>> {
        ensure!((1..=50).contains(&limit), "每页 1–50 首");
        let mut stmt=self.db.prepare("SELECT id,state,song,result,elapsed FROM items WHERE job=? AND id>? ORDER BY id LIMIT ?")?;
        let mut rows = stmt.query(params![job, after, limit])?;
        let mut page = Vec::new();
        while let Some(r) = rows.next()? {
            page.push(Item {
                id: r.get(0)?,
                state: r.get(1)?,
                song: serde_json::from_str(&r.get::<_, String>(2)?)?,
                result: r
                    .get::<_, Option<String>>(3)?
                    .map(|v| serde_json::from_str(&v))
                    .transpose()?,
                elapsed_ms: r.get(4)?,
            });
        }
        Ok(page)
    }
}
