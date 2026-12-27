use super::{Candidate, candidate, client, get, text};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::{Duration, Instant},
};

const AMLL: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main";
const HUB: &str = "https://2755337087.github.io/ttml-hub";
const INDEX_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 500_000;

pub const DEFAULT_TTL: Duration = Duration::from_secs(21_600);
pub const DEFAULT_BASE_BACKOFF: Duration = Duration::from_secs(30);
pub const DEFAULT_MAX_BACKOFF: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct Entry {
    pub track: Candidate,
    pub keywords: String,
    pub path: String,
    pub checksum: Option<String>,
}

struct Index {
    generation: u64,
    expires_at: Instant,
    entries: Vec<Entry>,
}

struct CatalogState {
    index: Option<Arc<Index>>,
    refreshing: bool,
    generation: u64,
    consecutive_failures: u32,
    next_retry_at: Option<Instant>,
    last_forced_refresh: Option<Instant>,
    last_error: Option<String>,
}

impl Default for CatalogState {
    fn default() -> Self {
        Self {
            index: None,
            refreshing: false,
            generation: 0,
            consecutive_failures: 0,
            next_retry_at: None,
            last_forced_refresh: None,
            last_error: None,
        }
    }
}

pub struct CatalogCache {
    state: Mutex<CatalogState>,
    ready: Condvar,
    ttl: Duration,
    base_backoff: Duration,
    max_backoff: Duration,
}

struct RefreshGuard<'a> {
    cache: &'a CatalogCache,
    active: bool,
}

impl<'a> RefreshGuard<'a> {
    fn new(cache: &'a CatalogCache) -> Self {
        Self {
            cache,
            active: true,
        }
    }

    fn finish(mut self) {
        self.active = false;
    }
}

impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            if let Ok(mut state) = self.cache.state.lock() {
                state.refreshing = false;
            }
            self.cache.ready.notify_all();
        }
    }
}

impl CatalogCache {
    pub fn new(ttl: Duration, base_backoff: Duration, max_backoff: Duration) -> Self {
        Self {
            state: Mutex::new(CatalogState::default()),
            ready: Condvar::new(),
            ttl,
            base_backoff,
            max_backoff,
        }
    }

    fn backoff_for(&self, failures: u32) -> Duration {
        let shift = failures.saturating_sub(1).min(10);
        let mult = 1u32 << shift;
        self.base_backoff
            .saturating_mul(mult)
            .min(self.max_backoff)
    }

    fn filter_entries(index: &Index, query: &str) -> Vec<Candidate> {
        let q = query.to_lowercase();
        index
            .entries
            .iter()
            .filter(|entry| {
                q.split_whitespace()
                    .all(|word| entry.keywords.contains(word))
            })
            .take(25)
            .map(|e| e.track.clone())
            .collect()
    }

    fn commit_success(
        &self,
        entries: Vec<Entry>,
        now: Instant,
        forced: bool,
        guard: RefreshGuard<'_>,
    ) -> Result<Arc<Index>> {
        let mut state = self.state.lock().map_err(|_| anyhow!("索引不可用"))?;
        state.generation = state.generation.saturating_add(1);
        let index = Arc::new(Index {
            generation: state.generation,
            expires_at: now + self.ttl,
            entries,
        });
        state.index = Some(index.clone());
        state.refreshing = false;
        state.consecutive_failures = 0;
        state.next_retry_at = None;
        if forced {
            state.last_forced_refresh = Some(now);
        }
        state.last_error = None;
        guard.finish();
        self.ready.notify_all();
        Ok(index)
    }

    fn commit_failure(
        &self,
        err: &anyhow::Error,
        now: Instant,
        forced: bool,
        guard: RefreshGuard<'_>,
    ) {
        if let Ok(mut state) = self.state.lock() {
            state.consecutive_failures = state.consecutive_failures.saturating_add(1);
            let wait = self.backoff_for(state.consecutive_failures);
            state.next_retry_at = Some(now + wait);
            if forced {
                state.last_forced_refresh = Some(now);
            }
            state.last_error = Some(err.to_string());
            state.refreshing = false;
        }
        guard.finish();
        self.ready.notify_all();
    }

    pub fn search_with<N, L>(&self, query: &str, now: N, loader: L) -> Result<Vec<Candidate>>
    where
        N: Fn() -> Instant,
        L: FnOnce() -> Result<Vec<Entry>>,
    {
        enum Action {
            Use(Arc<Index>),
            RefreshWithFallback(Arc<Index>),
            RefreshCold,
            Fail(String),
        }

        let action = {
            let mut state = self.state.lock().map_err(|_| anyhow!("索引不可用"))?;
            let current = now();
            if let Some(index) = state.index.clone() {
                if current < index.expires_at
                    || state.refreshing
                    || state.next_retry_at.is_some_and(|retry| current < retry)
                {
                    Action::Use(index)
                } else {
                    state.refreshing = true;
                    Action::RefreshWithFallback(index)
                }
            } else if state.refreshing {
                let state = self
                    .ready
                    .wait_while(state, |s| s.refreshing)
                    .map_err(|_| anyhow!("索引不可用"))?;
                if let Some(index) = state.index.clone() {
                    Action::Use(index)
                } else {
                    Action::Fail(
                        state
                            .last_error
                            .clone()
                            .unwrap_or_else(|| "索引不可用".into()),
                    )
                }
            } else if state.next_retry_at.is_some_and(|retry| current < retry) {
                Action::Fail(
                    state
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "索引暂不可用，请稍后重试".into()),
                )
            } else {
                state.refreshing = true;
                Action::RefreshCold
            }
        };

        match action {
            Action::Use(index) => Ok(Self::filter_entries(&index, query)),
            Action::Fail(msg) => Err(anyhow!(msg)),
            Action::RefreshWithFallback(stale) => {
                let guard = RefreshGuard::new(self);
                match loader() {
                    Ok(entries) => {
                        let fresh = self.commit_success(entries, now(), false, guard)?;
                        Ok(Self::filter_entries(&fresh, query))
                    }
                    Err(e) => {
                        self.commit_failure(&e, now(), false, guard);
                        Ok(Self::filter_entries(&stale, query))
                    }
                }
            }
            Action::RefreshCold => {
                let guard = RefreshGuard::new(self);
                match loader() {
                    Ok(entries) => {
                        let fresh = self.commit_success(entries, now(), false, guard)?;
                        Ok(Self::filter_entries(&fresh, query))
                    }
                    Err(e) => {
                        self.commit_failure(&e, now(), false, guard);
                        Err(e)
                    }
                }
            }
        }
    }

    fn force_refresh_after<N, L>(&self, seen_gen: u64, now: N, loader: L) -> Result<Arc<Index>>
    where
        N: Fn() -> Instant,
        L: FnOnce() -> Result<Vec<Entry>>,
    {
        enum Action {
            Use(Arc<Index>),
            Refresh,
            Fail(String),
        }

        let action = {
            let mut state = self.state.lock().map_err(|_| anyhow!("索引不可用"))?;
            let current = now();
            if let Some(index) = state.index.clone()
                && index.generation > seen_gen
            {
                Action::Use(index)
            } else if state.refreshing {
                let state = self
                    .ready
                    .wait_while(state, |s| s.refreshing)
                    .map_err(|_| anyhow!("索引不可用"))?;
                if let Some(index) = state.index.clone()
                    && index.generation > seen_gen
                {
                    Action::Use(index)
                } else {
                    Action::Fail(
                        state
                            .last_error
                            .clone()
                            .unwrap_or_else(|| "索引刷新失败".into()),
                    )
                }
            } else if state.next_retry_at.is_some_and(|retry| current < retry) {
                Action::Fail(
                    state
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "索引暂不可用，请稍后重试".into()),
                )
            } else if state
                .last_forced_refresh
                .is_some_and(|last| current < last + self.base_backoff)
            {
                Action::Fail("LunaBeat 校验失败".into())
            } else {
                state.refreshing = true;
                Action::Refresh
            }
        };

        match action {
            Action::Use(index) => Ok(index),
            Action::Fail(msg) => Err(anyhow!(msg)),
            Action::Refresh => {
                let guard = RefreshGuard::new(self);
                match loader() {
                    Ok(entries) => self.commit_success(entries, now(), true, guard),
                    Err(e) => {
                        self.commit_failure(&e, now(), true, guard);
                        Err(e)
                    }
                }
            }
        }
    }

    pub fn fetch_with<N, L, D>(
        &self,
        id: &str,
        now: N,
        loader: L,
        mut download: D,
    ) -> Result<String>
    where
        N: Fn() -> Instant,
        L: FnOnce() -> Result<Vec<Entry>>,
        D: FnMut(&str) -> Result<String>,
    {
        ensure!(path_ok(id), "请重新搜索");
        let (checksum, seen_gen) = {
            let state = self.state.lock().map_err(|_| anyhow!("索引不可用"))?;
            let index = state.index.as_ref().context("请重新搜索")?;
            let found = index
                .entries
                .iter()
                .find(|e| e.path == id)
                .context("请重新搜索")?;
            (found.checksum.clone(), index.generation)
        };

        let raw = download(id)?;
        match verify(&raw, checksum.as_deref()) {
            Ok(()) => super::providers::ttml(raw),
            Err(verify_err) if checksum.is_some() => {
                // Catalog may have been updated on the remote server; refresh once and re-verify.
                let refreshed = self.force_refresh_after(seen_gen, now, loader)?;
                let updated = refreshed
                    .entries
                    .iter()
                    .find(|e| e.path == id)
                    .ok_or_else(|| anyhow!("该歌词版本已失效，请重新搜索"))?;
                let updated_sha = updated
                    .checksum
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| anyhow!("LunaBeat 校验失败"))?;
                if verify(&raw, Some(updated_sha)).is_ok() {
                    return super::providers::ttml(raw);
                }
                if updated.checksum != checksum {
                    let retry_raw = download(id)?;
                    verify(&retry_raw, Some(updated_sha))?;
                    return super::providers::ttml(retry_raw);
                }
                Err(verify_err)
            }
            Err(err) => Err(err),
        }
    }
}

static AMLL_CACHE: OnceLock<CatalogCache> = OnceLock::new();
static HUB_CACHE: OnceLock<CatalogCache> = OnceLock::new();

fn cache(source: &str) -> &'static CatalogCache {
    if source == "AMLL" {
        AMLL_CACHE.get_or_init(|| {
            CatalogCache::new(DEFAULT_TTL, DEFAULT_BASE_BACKOFF, DEFAULT_MAX_BACKOFF)
        })
    } else {
        HUB_CACHE.get_or_init(|| {
            CatalogCache::new(DEFAULT_TTL, DEFAULT_BASE_BACKOFF, DEFAULT_MAX_BACKOFF)
        })
    }
}

pub fn path_ok(path: &str) -> bool {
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

pub fn entry(row: &Value, amll: bool) -> Option<Entry> {
    let mut external_ids = std::collections::BTreeMap::new();
    let mut id_terms = Vec::new();
    let (titles, artists, albums, path, checksum) = if amll {
        let values = |key: &str| {
            row["metadata"]
                .as_array()?
                .iter()
                .find(|v| v[0] == key)
                .map(|v| strings(&v[1]))
        };
        if let Some(meta) = row["metadata"].as_array() {
            for pair in meta {
                let Some(key) = pair[0].as_str() else { continue };
                let lower = key.to_ascii_lowercase();
                if lower == "isrc" || lower.ends_with("id") {
                    for val in strings(&pair[1]) {
                        external_ids.entry(key.to_owned()).or_insert_with(|| val.clone());
                        id_terms.push(val);
                    }
                }
            }
        }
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
        if let Some(sids) = row["sourceIds"].as_object() {
            for (k, v) in sids {
                if let Some(arr) = v.as_array() {
                    for item in arr {
                        let s = text(item);
                        if !s.is_empty() {
                            external_ids.entry(k.clone()).or_insert_with(|| s.clone());
                            id_terms.push(s);
                        }
                    }
                } else {
                    let s = text(v);
                    if !s.is_empty() {
                        external_ids.entry(k.clone()).or_insert_with(|| s.clone());
                        id_terms.push(s);
                    }
                }
            }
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
    track.external_ids = external_ids;
    if let Some(ref sha) = checksum {
        track.context.insert("sha256".into(), sha.clone());
    }
    let keywords = [titles, artists, albums, id_terms]
        .concat()
        .join(" ")
        .to_lowercase();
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
    http.get(url)
        .timeout(Duration::from_secs(40))
        .send()?
        .error_for_status()?
        .take(INDEX_LIMIT + 1)
        .read_to_string(&mut raw)?;
    ensure!(raw.len() as u64 <= INDEX_LIMIT, "索引过大");
    let entries: Vec<_> = if amll {
        raw.lines()
            .filter_map(|line| entry(&serde_json::from_str(line).ok()?, true))
            .take(MAX_ENTRIES)
            .collect()
    } else {
        verify(&raw, manifest["indexSha256"].as_str())?;
        let data: Value = serde_json::from_str(&raw)?;
        data["songs"]
            .as_array()
            .context("索引格式无效")?
            .iter()
            .filter_map(|row| entry(row, false))
            .take(MAX_ENTRIES)
            .collect()
    };
    ensure!(!entries.is_empty(), "空索引");
    Ok(entries)
}

pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    let amll = source == "AMLL";
    cache(source).search_with(query, Instant::now, || load(amll))
}

pub fn fetch(id: &str, source: &str) -> Result<String> {
    let amll = source == "AMLL";
    let base = if amll { AMLL } else { HUB };
    cache(source).fetch_with(
        id,
        Instant::now,
        || load(amll),
        |path| {
            let response = client()?.get(format!("{base}/{path}")).send()?;
            if response.status() == reqwest::StatusCode::NOT_FOUND {
                bail!("该歌词版本已失效，请重新搜索");
            }
            let mut raw = String::new();
            response
                .error_for_status()?
                .take(8 * 1024 * 1024)
                .read_to_string(&mut raw)?;
            Ok(raw)
        },
    )
}
