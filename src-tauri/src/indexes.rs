use super::{Candidate, candidate, client, get, text};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};

const AMLL: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main";
const HUB: &str = "https://2755337087.github.io/ttml-hub";
struct Entry {
    track: Candidate,
    keywords: String,
    path: String,
    checksum: Option<String>,
}
struct Index {
    loaded: Instant,
    entries: Vec<Entry>,
}
type Cache = Mutex<Option<Index>>;
static AMLL_CACHE: Cache = Mutex::new(None);
static HUB_CACHE: Cache = Mutex::new(None);

fn cache(source: &str) -> &'static Cache {
    if source == "AMLL" {
        &AMLL_CACHE
    } else {
        &HUB_CACHE
    }
}
fn path_ok(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains("..")
        && !path.contains(['?', '#', '\\', ':'])
}
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .filter(|s| !s.is_empty())
        .collect()
}
fn entry(row: &Value, amll: bool) -> Option<Entry> {
    let (titles, artists, albums, path, checksum) = if amll {
        let values = |key: &str| {
            row["metadata"]
                .as_array()?
                .iter()
                .find(|v| v[0] == key)
                .map(|v| strings(&v[1]))
        };
        let path = match row["rawLyricFile"].as_str() {
            Some(name) => format!("raw-lyrics/{name}"),
            None => format!("am-lyrics/{}.ttml", row["id"].as_str()?),
        };
        (
            values("musicName")?,
            values("artists").unwrap_or_default(),
            values("album").unwrap_or_default(),
            path,
            None,
        )
    } else {
        let mut albums = strings(&row["albums"]);
        if let Some(album) = row["album"].as_str() {
            albums.insert(0, album.to_owned());
        }
        (
            vec![text(&row["title"])],
            strings(&row["artists"]),
            albums,
            text(&row["path"]),
            row["sha256"].as_str().map(str::to_owned),
        )
    };
    if !path_ok(&path) || titles.first()?.is_empty() {
        return None;
    }
    let mut track = candidate(
        None,
        titles[0].clone(),
        artists.join(" / "),
        albums.first().cloned().unwrap_or_default(),
        0,
    );
    track.id = Some(path.clone());
    let keywords = [titles, artists, albums].concat().join(" ").to_lowercase();
    Some(Entry {
        track,
        keywords,
        path,
        checksum,
    })
}
fn verify(data: &str, sha: Option<&str>) -> Result<()> {
    if let Some(expected) = sha {
        let digest = Sha256::digest(data.as_bytes());
        let hex = digest
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>();
        ensure!(hex.eq_ignore_ascii_case(expected), "LunaBeat 校验失败");
    }
    Ok(())
}
fn load(amll: bool) -> Result<Vec<Entry>> {
    let http = client()?;
    let mut manifest = Value::Null;
    let url = if amll {
        format!("{AMLL}/metadata/raw-lyrics-index.jsonl")
    } else {
        manifest = serde_json::from_str(&get(http.get(format!("{HUB}/api/v1/manifest.json")))?)?;
        let name = manifest["index"].as_str().unwrap_or("songs.json");
        ensure!(path_ok(name), "索引路径无效");
        format!("{HUB}/api/v1/{name}")
    };
    let mut raw = String::new();
    let limit = 64 * 1024 * 1024;
    http.get(url)
        .timeout(Duration::from_secs(40))
        .send()?
        .error_for_status()?
        .take(limit + 1)
        .read_to_string(&mut raw)?;
    ensure!(raw.len() <= limit as usize, "索引过大");
    let entries: Vec<_> = if amll {
        raw.lines()
            .filter_map(|line| entry(&serde_json::from_str(line).ok()?, true))
            .collect()
    } else {
        verify(&raw, manifest["indexSha256"].as_str())?;
        let data: Value = serde_json::from_str(&raw)?;
        data["songs"]
            .as_array()
            .context("索引格式无效")?
            .iter()
            .filter_map(|row| entry(row, false))
            .collect()
    };
    ensure!(!entries.is_empty(), "空索引");
    Ok(entries)
}
pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    let mut guard = cache(source)
        .lock()
        .map_err(|_| anyhow::anyhow!("索引不可用"))?;
    if guard
        .as_ref()
        .is_none_or(|index| index.loaded.elapsed() > Duration::from_secs(21600))
    {
        match load(source == "AMLL") {
            Ok(entries) => {
                *guard = Some(Index {
                    loaded: Instant::now(),
                    entries,
                })
            }
            Err(e) if guard.is_none() => return Err(e),
            Err(_) => {}
        }
    }
    let q = query.to_lowercase();
    Ok(guard
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .filter(|entry| {
            q.split_whitespace()
                .all(|word| entry.keywords.contains(word))
        })
        .take(25)
        .map(|e| e.track.clone())
        .collect())
}

pub fn fetch(id: &str, source: &str) -> Result<String> {
    // Only paths actually issued by the current catalog may be downloaded.
    let checksum = cache(source)
        .lock()
        .map_err(|_| anyhow::anyhow!("索引不可用"))?
        .as_ref()
        .and_then(|index| index.entries.iter().find(|e| e.path == id))
        .context("请重新搜索")?
        .checksum
        .clone();
    let base = if source == "AMLL" { AMLL } else { HUB };
    let raw = get(client()?.get(format!("{base}/{id}")))?;
    verify(&raw, checksum.as_deref())?;
    super::providers::ttml(raw)
}
