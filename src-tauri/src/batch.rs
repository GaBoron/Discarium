//! Read-only bridge. No worker has access to a save or backup operation.
use crate::{catalogs, library::Library, lyrics, online, tags};
use anyhow::{Context, Result, anyhow, ensure};
use discarium_batch::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

type Shared = Arc<Mutex<Library>>;
#[derive(Default, Clone)]
pub struct Service(Arc<Mutex<Option<Arc<Pool>>>>);

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Create {
        paths: Option<BTreeSet<PathBuf>>,
        options: Options,
    },
    Control {
        job: i64,
        action: Action,
    },
    Jobs,
    Page {
        job: i64,
        after: i64,
        limit: i64,
    },
    Inspect {
        job: i64,
        item: i64,
    },
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Reply {
    Id(i64),
    Done,
    Jobs(Vec<Job>),
    Page(Vec<Item>),
    Item(Item),
}

fn lock(library: &Shared) -> Result<MutexGuard<'_, Library>> {
    library.lock().map_err(|_| anyhow!("曲库不可用"))
}

fn validate(o: &Options) -> Result<()> {
    ensure!(
        !o.sources.is_empty() && !o.fields.is_empty(),
        "请选择字段和来源"
    );
    ensure!(
        o.fields
            .iter()
            .chain(&o.missing_any)
            .all(|k| tags::batch_field(k)),
        "未知字段"
    );
    ensure!(
        o.sources.len() <= 5
            && o.sources.iter().collect::<BTreeSet<_>>().len() == o.sources.len()
            && o.sources.iter().all(|s| matches!(
                s.as_str(),
                "网易云音乐"
                    | "酷我音乐"
                    | "LRCLIB"
                    | "MusicBrainz"
                    | "Apple Music · 香港"
                    | "Apple Music · 美国"
                    | "Apple Music · 日本"
            )),
        "来源不支持或重复"
    );
    ensure!(
        matches!(
            o.format.as_deref(),
            None | Some("LRC" | "TXT" | "TTML" | "Enhanced LRC")
        ),
        "不支持的歌词格式"
    );
    ensure!(
        !o.word_timing || !matches!(o.format.as_deref(), Some("TXT" | "LRC")),
        "所选格式无法保存逐字时间"
    );
    ensure!(
        !(o.translation || o.roman) || o.format.as_deref() != Some("Enhanced LRC"),
        "所选格式无法保存附加歌词"
    );
    Ok(())
}

fn snapshot(library: &Shared, path: &Path, o: &Options) -> Result<Song> {
    lock(library)?.check(path)?;
    tags::batch_snapshot(path, o)
}

impl Service {
    fn pool(&self, library: &Shared) -> Result<Arc<Pool>> {
        let mut slot = self.0.lock().map_err(|_| anyhow!("任务服务不可用"))?;
        if let Some(pool) = slot.as_ref() {
            return Ok(pool.clone());
        }
        let lib = lock(library)?;
        let home = lib.home()?;
        ensure!(
            !lib.roots()?.iter().any(|root| home.starts_with(root)),
            "应用数据目录位于曲库内"
        );
        let pool = Arc::new(Pool::new(
            Store::open(home)?,
            Matcher(Catalog(library.clone())),
        )?);
        *slot = Some(pool.clone());
        Ok(pool)
    }

    pub fn handle(&self, library: Shared, request: Request) -> Result<Reply> {
        let pool = self.pool(&library)?;
        match request {
            Request::Create { paths, options } => {
                validate(&options)?;
                let paths = match paths {
                    Some(paths) => paths,
                    None => lock(&library)?.allowed.iter().cloned().collect(),
                };
                let mut items = Vec::new();
                let mut bytes = 0;
                for path in paths {
                    lock(&library)?.check(&path)?;
                    let (item, size) = match tags::batch_snapshot(&path, &options) {
                        Ok(song) => {
                            if !song.eligible(&options) {
                                continue;
                            }
                            let size = serde_json::to_vec(&song)?.len();
                            (NewItem::Ready(song), size)
                        }
                        Err(err) => {
                            let path_str = path.to_string_lossy().into_owned();
                            let stub = Song {
                                path: path_str.clone(),
                                ..Default::default()
                            };
                            let size = serde_json::to_vec(&stub)?.len();
                            (
                                NewItem::Failed {
                                    path: path_str,
                                    detail: format!("无法读取：{err:#}"),
                                },
                                size,
                            )
                        }
                    };
                    bytes += size;
                    ensure!(
                        items.len() < 10000 && bytes <= 16 * 1024 * 1024,
                        "任务过大，请分批选择"
                    );
                    items.push(item);
                }
                Ok(Reply::Id(pool.store()?.create_items(options, items)?))
            }
            Request::Control { job, action } => {
                if matches!(action, Action::Start | Action::Resume | Action::Retry(_)) {
                    ensure!(!lock(&library)?.allowed.is_empty(), "请先扫描曲库");
                }
                pool.control(job, action)?;
                Ok(Reply::Done)
            }
            Request::Jobs => Ok(Reply::Jobs(pool.store()?.jobs()?)),
            Request::Page { job, after, limit } => {
                Ok(Reply::Page(pool.store()?.page(job, after, limit)?))
            }
            Request::Inspect { job, item } => {
                ensure!(item > 0, "无效曲目");
                let mut db = pool.store()?;
                let mut row = db
                    .page(job, item - 1, 1)?
                    .pop()
                    .filter(|v| v.id == item)
                    .context("曲目不存在")?;
                if matches!(row.state.as_str(), "review" | "ambiguous") {
                    ensure!(!lock(&library)?.allowed.is_empty(), "请先扫描曲库");
                    let options = db.job(job)?.options;
                    let current = snapshot(&library, Path::new(&row.song.path), &options);
                    if !current.is_ok_and(|s| {
                        s.stamp == row.song.stamp
                            && s.occupied == row.song.occupied
                            && s.fields == row.song.fields
                    }) {
                        db.expire(job, item)?;
                        row.state = "expired".into();
                        row.result = None;
                    }
                }
                Ok(Reply::Item(row))
            }
        }
    }
}

struct Catalog(Shared);
fn classify(error: anyhow::Error) -> Failure {
    if let Some(e) = error.downcast_ref::<reqwest::Error>() {
        return match e.status().map(|s| s.as_u16()) {
            Some(429) => Failure::RateLimited,
            Some(408 | 500..=599) => Failure::Network,
            Some(_) => Failure::Invalid,
            None if e.is_timeout() => Failure::Timeout,
            None => Failure::Network,
        };
    }
    if error.is::<std::io::Error>() {
        Failure::Network
    } else {
        Failure::Invalid
    }
}

impl Provider for Catalog {
    fn current(&self, s: &Song) -> bool {
        let path = Path::new(&s.path);
        lock(&self.0)
            .and_then(|lib| lib.check(path))
            .and_then(|_| tags::stamp(path))
            .is_ok_and(|v| v == s.stamp)
    }
    fn rate_group<'a>(&self, source: &'a str) -> &'a str {
        if source.starts_with("Apple Music") {
            "Apple Music"
        } else {
            source
        }
    }
    fn interval(&self, source: &str) -> Duration {
        Duration::from_millis(if source.starts_with("Apple Music") {
            3500
        } else {
            1100
        })
    }
    fn search(&self, source: &str, q: &str) -> Response<Vec<Candidate>> {
        online::search(q, source).map_err(classify).map(|list| {
            list.into_iter()
                .map(|c| Candidate {
                    fields: c.fields,
                    id: c.id,
                    seconds: c.seconds,
                    image: c.image,
                    source: source.into(),
                })
                .collect()
        })
    }
    fn cover(&self, c: &Candidate) -> Response<String> {
        online::cover(&c.image).map_err(classify)
    }
    fn lyrics(&self, c: &Candidate) -> Response<String> {
        catalogs::lyrics(c.id.as_deref().ok_or(Failure::Unavailable)?, &c.source).map_err(classify)
    }
    fn render(&self, raw: &str, o: &Options) -> Response<String> {
        render(raw, o)
    }
}

fn render(raw: &str, o: &Options) -> Response<String> {
    let mut doc = lyrics::parse(raw).map_err(|_| Failure::Invalid)?;
    if !doc
        .lines
        .iter()
        .any(|l| l.words.iter().any(|w| !w.text.trim().is_empty()))
    {
        return Err(Failure::Invalid);
    }
    let timed = doc.lines.iter().any(|l| {
        l.words
            .windows(2)
            .any(|w| matches!((w[0].start,w[1].start),(Some(a),Some(b)) if b>a))
    });
    let target = o
        .format
        .as_deref()
        .unwrap_or(if o.word_timing || o.translation || o.roman {
            "TTML"
        } else {
            doc.format
        });
    if ((o.word_timing || target == "Enhanced LRC") && !timed)
        || (o.translation && !doc.lines.iter().any(|l| !l.translation.trim().is_empty()))
        || (o.roman && !doc.lines.iter().any(|l| !l.roman.trim().is_empty()))
    {
        return Err(Failure::Unavailable);
    }
    for line in &mut doc.lines {
        if !o.translation {
            line.translation.clear()
        }
        if !o.roman {
            line.roman.clear()
        }
    }
    lyrics::render(&doc.lines, target).map_err(|_| Failure::Invalid)
}

#[cfg(test)]
#[path = "../../test/batch_host.rs"]
mod tests;
