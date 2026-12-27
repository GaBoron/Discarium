use crate::{
    owned::{Owned, digest, guard, identity},
    tags::{self, Track},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Seek, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub struct Version {
    pub source: PathBuf,
    pub stamp: String,
    pub copy: Owned,
    pub bytes: i64,
    pub saved: u64,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    version: Version,
    edited: Owned,
}

#[derive(Serialize)]
pub struct Status {
    pub folder: PathBuf,
    pub bytes: i64,
    pub current: Option<Version>,
    pub pending: i64,
}

pub struct Journal {
    db: Connection,
    folder: PathBuf,
    _lock: File,
}

fn key(path: &Path) -> Result<&str> {
    path.to_str().context("文件路径编码无效")
}

impl Journal {
    pub fn open(home: &Path) -> Result<Self> {
        fs::create_dir_all(home)?;
        let lock = File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(home.join("writes.lock"))?;
        lock.try_lock().context("其他写入正在进行，请稍后重试")?;
        let db = Connection::open(home.join("backups.sqlite3"))?;
        db.execute_batch("
            PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY, folder TEXT);
            CREATE TABLE IF NOT EXISTS scratch (path TEXT PRIMARY KEY, file TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS pending (source TEXT PRIMARY KEY, job TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS versions (source TEXT PRIMARY KEY, version TEXT NOT NULL, bytes INTEGER NOT NULL);
        ")?;
        let folder = db
            .query_row("SELECT folder FROM settings WHERE id=1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("backups"));
        let journal = Self {
            db,
            folder,
            _lock: lock,
        };
        journal.recover()?;
        Ok(journal)
    }

    pub fn configure(&mut self, home: &Path, parent: Option<PathBuf>) -> Result<()> {
        let folder = parent
            .map(|p| p.join("Discarium").join("backups"))
            .unwrap_or_else(|| home.join("backups"));
        fs::create_dir_all(&folder)?;
        let (probe, file) = self.create(&folder, "tmp")?;
        drop(file);
        self.cleanup(&probe)?;
        self.db.execute(
            "INSERT OR REPLACE INTO settings VALUES(1,?)",
            [key(&folder)?],
        )?;
        self.folder = folder;
        Ok(())
    }

    fn latest(&self, path: &Path) -> Result<Option<Version>> {
        let value = self
            .db
            .query_row(
                "SELECT version FROM versions WHERE source=?",
                [key(path)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(value.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub fn status(&self, path: Option<&Path>) -> Result<Status> {
        Ok(Status {
            folder: self.folder.clone(),
            bytes: self
                .db
                .query_row("SELECT coalesce(sum(bytes),0) FROM versions", [], |r| {
                    r.get(0)
                })?,
            current: path.map(|p| self.latest(p)).transpose()?.flatten(),
            pending: self.db.query_row(
                "SELECT (SELECT count(*) FROM pending)+(SELECT count(*) FROM scratch)",
                [],
                |r| r.get(0),
            )?,
        })
    }

    fn create(&self, dir: &Path, ext: &str) -> Result<(Owned, File)> {
        let path = dir.join(format!(".discarium-{}.{ext}", Uuid::new_v4()));
        let file = crate::owned::create(&path)?;
        let owned = Owned {
            id: identity(&file)?,
            path,
            hash: None,
        };
        self.db.execute(
            "INSERT INTO scratch VALUES(?,?)",
            params![key(&owned.path)?, serde_json::to_string(&owned)?],
        )?;
        crate::owned::disposition(&file, false)?;
        Ok((owned, file))
    }

    fn cleanup(&self, file: &Owned) -> Result<()> {
        file.remove()?;
        self.db
            .execute("DELETE FROM scratch WHERE path=?", [key(&file.path)?])?;
        Ok(())
    }

    pub fn store(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let dir = path.parent().context("缺少数据目录")?;
        fs::create_dir_all(dir)?;
        let (tmp, mut file) = self.create(dir, "tmp")?;
        let result = (move || -> Result<()> {
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp.path, path)?;
            Ok(())
        })();
        self.recover()?;
        result
    }

    // A prepared backup is no longer disposable. Only a confirmed replacement can
    // retire the prior version. SQLite commits that decision and its cleanup together.
    fn finish(&self, job: &Pending, committed: bool) -> Result<()> {
        let v = &job.version;
        let source = key(&v.source)?;
        let tx = self.db.unchecked_transaction()?;
        let obsolete = if committed {
            let old = self.latest(&v.source)?;
            tx.execute(
                "INSERT OR REPLACE INTO versions VALUES(?,?,?)",
                params![source, serde_json::to_string(v)?, v.bytes],
            )?;
            old.map(|v| v.copy)
        } else {
            Some(v.copy.clone())
        };
        if let Some(file) = obsolete {
            tx.execute(
                "INSERT INTO scratch VALUES(?,?)",
                params![key(&file.path)?, serde_json::to_string(&file)?],
            )?;
        }
        tx.execute("DELETE FROM pending WHERE source=?", [source])?;
        tx.commit()?;
        Ok(())
    }

    fn reconcile(&self, job: &Pending) -> Result<()> {
        let v = &job.version;
        let stamp = tags::stamp(&v.source)?;
        if stamp == v.stamp
            || guard(&job.edited.path)
                .is_ok_and(|f| identity(&f).ok().as_ref() == Some(&job.edited.id))
        {
            return self.finish(job, false);
        }
        let mut installed = job.edited.clone();
        installed.path = v.source.clone();
        let _target = installed.verify()?;
        let _backup = v.copy.verify()?;
        self.finish(job, true)
    }

    fn recover(&self) -> Result<()> {
        let mut query = self.db.prepare("SELECT job FROM pending")?;
        let jobs = query
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut protected = Vec::new();
        for data in jobs {
            let job: Pending = serde_json::from_str(&data)?;
            if self.reconcile(&job).is_err() {
                protected.push(job.edited.path);
            }
        }
        let mut query = self.db.prepare("SELECT file FROM scratch")?;
        let files = query
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for data in files {
            let file: Owned = serde_json::from_str(&data)?;
            if !protected.contains(&file.path) {
                let _ = self.cleanup(&file);
            }
        }
        Ok(())
    }

    pub fn restore(&self, path: &Path, stamp: &str, backup: &Path) -> Result<Track> {
        let version = self.latest(path)?.context("没有可恢复的备份")?;
        ensure!(version.copy.path == backup, "备份已变化，请重新确认");
        let mut verified = version.copy.verify()?;
        verified.rewind()?;
        self.replace(path, stamp, |tmp| {
            let mut file = File::options().write(true).truncate(true).open(tmp)?;
            io::copy(&mut verified, &mut file)?;
            drop(verified);
            drop(file);
            ensure!(
                Some(digest(&guard(tmp)?)?) == version.copy.hash,
                "恢复副本校验失败"
            );
            tags::read(tmp, false)
        })
    }

    pub fn replace(
        &self,
        path: &Path,
        stamp: &str,
        edit: impl FnOnce(&Path) -> Result<Track>,
    ) -> Result<Track> {
        let result = self.write(path, stamp, edit);
        // After a successful rename a database failure leaves a durable pending job.
        // Never report an already installed edit as an unsuccessful file write.
        let _ = self.recover();
        result
    }

    fn write(
        &self,
        path: &Path,
        stamp: &str,
        edit: impl FnOnce(&Path) -> Result<Track>,
    ) -> Result<Track> {
        ensure!(
            !self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending WHERE source=?)",
                [key(path)?],
                |r| r.get::<_, bool>(0)
            )?,
            "上次写入待核对，请检查备份目录"
        );
        let mut source = guard(path)?;
        ensure!(
            tags::stamp(path)? == stamp,
            "文件已在其他地方修改，请重新扫描"
        );
        ensure!(!source.metadata()?.permissions().readonly(), "文件为只读");
        let dir = path.parent().context("没有上级文件夹")?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .context("缺少音频扩展名")?;
        let (mut edited, mut file) = self.create(dir, ext)?;
        io::copy(&mut source, &mut file)?;
        drop(file);
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        let editing = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&edited.path)?;
        ensure!(identity(&editing)? == edited.id, "临时文件已变化");
        let mut track = edit(&edited.path)?;
        File::options().write(true).open(&edited.path)?.sync_all()?;
        let ready = guard(&edited.path)?;
        drop(editing);
        ensure!(identity(&ready)? == edited.id, "临时文件已变化");
        edited.hash = Some(digest(&ready)?);
        fs::create_dir_all(&self.folder).context("无法创建备份目录")?;
        source.rewind()?;
        let (mut copy, mut output) = self.create(&self.folder, "bak")?;
        let bytes = io::copy(&mut source, &mut output).context("备份失败，未写入原文件")?;
        output.sync_all()?;
        drop(output);
        source.rewind()?;
        copy.hash = Some(digest(&source)?);
        let _verified = copy.verify()?;
        let version = Version {
            source: path.to_owned(),
            stamp: stamp.into(),
            copy,
            bytes: bytes.try_into()?,
            saved: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs(),
        };
        let job = Pending { version, edited };
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO pending VALUES(?,?)",
            params![key(path)?, serde_json::to_string(&job)?],
        )?;
        tx.execute(
            "DELETE FROM scratch WHERE path=?",
            [key(&job.version.copy.path)?],
        )?;
        tx.commit()?;
        ensure!(
            tags::stamp(path)? == stamp
                && identity(&source)? == identity(&guard(path)?)?
                && identity(&guard(&job.edited.path)?)? == job.edited.id,
            "原文件已变化，请重新扫描"
        );
        fs::rename(&job.edited.path, path).context("替换失败，请关闭占用歌曲的程序后重试")?;
        track.path = key(path)?.to_owned();
        // Renaming changes the Windows change time even when the data is identical.
        if let Ok(stamp) = tags::stamp(path) {
            track.stamp = stamp;
        }
        let _ = self.finish(&job, true);
        Ok(track)
    }
}
