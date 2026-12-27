use crate::tags::{self, CoverState, Fields, Track};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;
const INDEX_VERSION: u32 = 2;
const INDEX_FILE: &str = "index-v2.json";
const DELTA_FILE: &str = "index-v2.delta.jsonl";
const THUMBS_DIR: &str = "thumbs";
const MAX_THUMB_BYTES: u64 = 512 * 1024;
const DELTA_COMPACT_COUNT: usize = 64;
const DELTA_COMPACT_BYTES: u64 = 64 * 1024;

#[derive(Serialize)]
pub struct Snapshot {
    pub roots: Vec<PathBuf>,
    pub tracks: Vec<Track>,
    pub warnings: Vec<String>,
    pub cache: PathBuf,
    pub bytes: u64,
}

#[derive(Serialize)]
pub struct SaveOutcome {
    pub track: Track,
    pub summary: Track,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct CacheStats {
    pub cache_hits: usize,
    pub parsed_tracks: usize,
    pub thumbs_reused: usize,
    pub thumbs_built: usize,
    pub thumbs_evicted: usize,
    pub metadata_evicted: usize,
    pub full_index_writes: usize,
    pub delta_appends: usize,
}

#[derive(Serialize, Deserialize, Clone)]
struct CachedEntry {
    path: String,
    stamp: String,
    fields: Fields,
    cover_state: CoverState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thumb: Option<String>,
    seconds: u64,
    bitrate: u32,
    hz: u32,
    size: u64,
    embedded: bool,
    #[serde(default)]
    touched: u64,
}

#[derive(Serialize, Deserialize)]
struct IndexEnvelope {
    version: u32,
    entries: Vec<CachedEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum DeltaRecord {
    Upsert { entry: CachedEntry },
}

pub struct Library {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub allowed: HashSet<PathBuf>,
    pub max_bytes: u64,
    legacy_cache: Option<PathBuf>,
    entries: HashMap<PathBuf, CachedEntry>,
    delta_count: usize,
    next_seq: u64,
    pub stats: CacheStats,
}

fn store_atomic(file: &Path, bytes: &[u8]) -> Result<()> {
    let dir = file.parent().context("缺少数据目录")?;
    fs::create_dir_all(dir)?;
    let mut next = tempfile::NamedTempFile::new_in(dir)?;
    next.write_all(bytes)?;
    next.as_file().sync_all()?;
    next.persist(file)?;
    Ok(())
}

fn thumb_key(jpeg: &[u8]) -> String {
    let digest = Sha256::digest(jpeg);
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn valid_thumb_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

fn summary_fields(fields: &Fields) -> Fields {
    fields
        .iter()
        .filter(|(k, _)| k.as_str() != "lyrics" && k.as_str() != "comment")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

impl Library {
    pub fn new() -> Result<Self> {
        let app_dir = dirs::config_local_dir()
            .context("未找到用户目录")?
            .join("Discarium");
        let config = app_dir.join("folders.json");
        let cache = dirs::cache_dir()
            .unwrap_or_else(|| app_dir.parent().unwrap_or(&app_dir).to_path_buf())
            .join("Discarium")
            .join("cache");
        let legacy_cache = std::env::current_exe().ok().and_then(|exe| {
            exe.parent()
                .map(|dir| dir.join("cache").join("discarium-index-v1.json"))
        });
        Ok(Self {
            config,
            cache,
            allowed: HashSet::new(),
            max_bytes: DEFAULT_MAX_BYTES,
            legacy_cache,
            entries: HashMap::new(),
            delta_count: 0,
            next_seq: 0,
            stats: CacheStats::default(),
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_paths(config: PathBuf, cache: PathBuf, max_bytes: u64) -> Self {
        Self {
            config,
            cache,
            allowed: HashSet::new(),
            max_bytes,
            legacy_cache: None,
            entries: HashMap::new(),
            delta_count: 0,
            next_seq: 0,
            stats: CacheStats::default(),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_legacy_cache(mut self, legacy: PathBuf) -> Self {
        self.legacy_cache = Some(legacy);
        self
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn reset_stats(&mut self) {
        self.stats = CacheStats::default();
    }

    fn index_path(&self) -> PathBuf {
        self.cache.join(INDEX_FILE)
    }

    fn delta_path(&self) -> PathBuf {
        self.cache.join(DELTA_FILE)
    }

    fn thumbs_dir(&self) -> PathBuf {
        self.cache.join(THUMBS_DIR)
    }

    fn thumb_path(&self, key: &str) -> PathBuf {
        self.thumbs_dir().join(format!("{key}.jpg"))
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        self.next_seq
    }

    fn cleanup_legacy_cache(&self) {
        let Some(legacy) = &self.legacy_cache else {
            return;
        };
        if legacy.parent() == Some(self.cache.as_path()) {
            return;
        }
        if fs::symlink_metadata(legacy).is_ok_and(|m| m.file_type().is_file()) {
            let _ = fs::remove_file(legacy);
            if let Some(dir) = legacy.parent() {
                let _ = fs::remove_dir(dir);
            }
        }
    }

    fn clear_cache_files(&self) -> Result<()> {
        for file in [self.index_path(), self.delta_path()] {
            if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file()) {
                fs::remove_file(&file)?;
            }
        }
        let thumbs = self.thumbs_dir();
        if fs::symlink_metadata(&thumbs).is_ok_and(|m| m.file_type().is_dir()) {
            for entry in fs::read_dir(&thumbs)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }

    fn read_thumb(&self, key: &str) -> Option<Vec<u8>> {
        if !valid_thumb_key(key) {
            return None;
        }
        let file = fs::File::open(self.thumb_path(key)).ok()?;
        let mut buf = Vec::new();
        file.take(MAX_THUMB_BYTES + 1).read_to_end(&mut buf).ok()?;
        if buf.is_empty() || buf.len() as u64 > MAX_THUMB_BYTES {
            return None;
        }
        Some(buf)
    }

    fn write_thumb(&self, jpeg: &[u8]) -> Result<String> {
        let key = thumb_key(jpeg);
        let path = self.thumb_path(&key);
        if !path.try_exists().unwrap_or(false) {
            store_atomic(&path, jpeg)?;
        }
        Ok(key)
    }

    fn hydrate_track(&mut self, entry: &CachedEntry) -> Track {
        let (cover, cover_state) = match entry.cover_state {
            CoverState::Ready => match entry.thumb.as_deref().and_then(|k| self.read_thumb(k)) {
                Some(bytes) => {
                    self.stats.thumbs_reused += 1;
                    (tags::jpeg_data_url(&bytes), CoverState::Ready)
                }
                None => (String::new(), CoverState::Pending),
            },
            other => (String::new(), other),
        };
        Track {
            path: entry.path.clone(),
            stamp: entry.stamp.clone(),
            fields: entry.fields.clone(),
            cover,
            cover_state,
            seconds: entry.seconds,
            bitrate: entry.bitrate,
            hz: entry.hz,
            size: entry.size,
            embedded: entry.embedded,
        }
    }

    fn load_disk_cache(&mut self) -> (HashMap<PathBuf, CachedEntry>, bool) {
        let read_limit = self.max_bytes.max(DEFAULT_MAX_BYTES).saturating_mul(2);
        let mut map = HashMap::new();
        let mut had_corrupt_or_delta = false;

        let index_path = self.index_path();
        if index_path.try_exists().unwrap_or(false) {
            let parsed = fs::File::open(&index_path).ok().and_then(|file| {
                let mut raw = Vec::new();
                file.take(read_limit + 1).read_to_end(&mut raw).ok()?;
                if raw.len() as u64 > read_limit {
                    return None;
                }
                let env: IndexEnvelope = serde_json::from_slice(&raw).ok()?;
                if env.version != INDEX_VERSION {
                    return None;
                }
                Some(env.entries)
            });
            match parsed {
                Some(entries) => {
                    for e in entries {
                        self.next_seq = self.next_seq.max(e.touched);
                        map.insert(PathBuf::from(&e.path), e);
                    }
                }
                None => {
                    let _ = self.clear_cache_files();
                    return (HashMap::new(), true);
                }
            }
        }

        let delta_path = self.delta_path();
        if delta_path.try_exists().unwrap_or(false) {
            had_corrupt_or_delta = true;
            if let Ok(file) = fs::File::open(&delta_path) {
                let reader = BufReader::new(file.take(read_limit));
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(DeltaRecord::Upsert { entry }) = serde_json::from_str(trimmed) {
                        self.next_seq = self.next_seq.max(entry.touched);
                        map.insert(PathBuf::from(&entry.path), entry);
                    }
                }
            }
        }

        (map, had_corrupt_or_delta)
    }

    pub fn cache_bytes(&self) -> u64 {
        let mut total = 0u64;
        for file in [self.index_path(), self.delta_path()] {
            if let Ok(meta) = fs::metadata(file) {
                total = total.saturating_add(meta.len());
            }
        }
        if let Ok(read_dir) = fs::read_dir(self.thumbs_dir()) {
            for entry in read_dir.flatten() {
                if let Ok(meta) = entry.metadata()
                    && meta.is_file()
                {
                    total = total.saturating_add(meta.len());
                }
            }
        }
        total
    }

    fn persist_full(&mut self, entries: &[CachedEntry]) -> Result<()> {
        fs::create_dir_all(&self.cache)?;
        let thumbs_dir = self.thumbs_dir();
        fs::create_dir_all(&thumbs_dir)?;

        let mut persisted: Vec<CachedEntry> = entries.to_vec();
        let mut referenced: HashMap<String, (u64, u64)> = HashMap::new();
        for e in &persisted {
            if let Some(key) = e.thumb.as_deref()
                && valid_thumb_key(key)
            {
                let size = fs::metadata(self.thumb_path(key))
                    .map(|m| m.len())
                    .unwrap_or(0);
                if size > 0 {
                    referenced
                        .entry(key.to_owned())
                        .and_modify(|(touched, _)| *touched = (*touched).max(e.touched))
                        .or_insert((e.touched, size));
                }
            }
        }

        // Remove unreferenced thumbnail files inside our dedicated thumbs directory.
        if let Ok(read_dir) = fs::read_dir(&thumbs_dir) {
            for item in read_dir.flatten() {
                if !item.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let name = item.file_name();
                let keep = name
                    .to_str()
                    .and_then(|s| s.strip_suffix(".jpg"))
                    .is_some_and(|key| referenced.contains_key(key));
                if !keep {
                    let _ = fs::remove_file(item.path());
                }
            }
        }

        let serialize = |items: &[CachedEntry]| -> Result<Vec<u8>> {
            Ok(serde_json::to_vec(&IndexEnvelope {
                version: INDEX_VERSION,
                entries: items.to_vec(),
            })?)
        };

        let mut thumb_total: u64 = referenced.values().map(|(_, sz)| *sz).sum();
        let mut index_bytes = serialize(&persisted)?;

        // Phase 1: Evict thumbnails granularly (oldest first) before touching metadata.
        if index_bytes.len() as u64 + thumb_total > self.max_bytes && !referenced.is_empty() {
            let mut order: Vec<(u64, String, u64)> = referenced
                .iter()
                .map(|(k, (touched, sz))| (*touched, k.clone(), *sz))
                .collect();
            order.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

            let mut evicted_keys = HashSet::new();
            for (_, key, sz) in order {
                if index_bytes.len() as u64 + thumb_total <= self.max_bytes {
                    break;
                }
                let _ = fs::remove_file(self.thumb_path(&key));
                thumb_total = thumb_total.saturating_sub(sz);
                evicted_keys.insert(key);
                self.stats.thumbs_evicted += 1;
            }
            if !evicted_keys.is_empty() {
                for entry in &mut persisted {
                    if entry
                        .thumb
                        .as_deref()
                        .is_some_and(|k| evicted_keys.contains(k))
                    {
                        entry.thumb = None;
                        if entry.cover_state == CoverState::Ready {
                            entry.cover_state = CoverState::Pending;
                        }
                    }
                }
                index_bytes = serialize(&persisted)?;
            }
        }

        // Phase 2: Only if metadata alone still exceeds max_bytes, evict the exact minimum
        // number of least-recently-touched metadata entries via binary search.
        if index_bytes.len() as u64 > self.max_bytes && !persisted.is_empty() {
            let total_entries = persisted.len();
            persisted.sort_by(|a, b| b.touched.cmp(&a.touched).then_with(|| a.path.cmp(&b.path)));
            let mut lo = 0usize;
            let mut hi = persisted.len();
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let data = serialize(&persisted[..mid])?;
                if data.len() as u64 <= self.max_bytes {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let kept = lo;
            self.stats.metadata_evicted += total_entries.saturating_sub(kept);
            persisted.truncate(kept);
            index_bytes = serialize(&persisted)?;
        }

        store_atomic(&self.index_path(), &index_bytes)?;
        let delta = self.delta_path();
        if delta.try_exists().unwrap_or(false) {
            let _ = fs::remove_file(delta);
        }
        self.delta_count = 0;
        self.stats.full_index_writes += 1;
        self.cleanup_legacy_cache();
        Ok(())
    }

    fn append_delta(&mut self, entry: &CachedEntry) -> Result<()> {
        fs::create_dir_all(&self.cache)?;
        let delta_path = self.delta_path();
        let mut line = serde_json::to_vec(&DeltaRecord::Upsert {
            entry: entry.clone(),
        })?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&delta_path)?;
        file.write_all(&line)?;
        file.sync_all()?;
        self.delta_count += 1;
        self.stats.delta_appends += 1;

        let delta_size = fs::metadata(&delta_path).map(|m| m.len()).unwrap_or(0);
        if self.delta_count >= DELTA_COMPACT_COUNT
            || delta_size >= DELTA_COMPACT_BYTES
            || self.cache_bytes() > self.max_bytes
        {
            let all: Vec<CachedEntry> = self.entries.values().cloned().collect();
            self.persist_full(&all)?;
        }
        Ok(())
    }

    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        if self.config.try_exists()? {
            return Ok(serde_json::from_slice(&fs::read(&self.config)?)?);
        }
        Ok(dirs::audio_dir().into_iter().collect())
    }

    pub fn change(&self, add: Option<PathBuf>, remove: Option<PathBuf>) -> Result<()> {
        let mut roots = self.roots()?;
        if let Some(path) = add
            && !roots.contains(&path)
        {
            roots.push(path)
        }
        roots.retain(|p| Some(p) != remove.as_ref());
        store_atomic(&self.config, &serde_json::to_vec(&roots)?)
    }

    pub fn check(&self, path: &Path) -> Result<()> {
        ensure!(
            self.allowed.contains(path) && !path.is_symlink(),
            "请先扫描此文件"
        );
        Ok(())
    }

    pub fn scan(&mut self, rebuild: bool, progress: impl Fn(usize, usize)) -> Result<Snapshot> {
        let roots = self.roots()?;
        let mut warnings = vec![];
        let mut cache_dirty = rebuild;

        let mut old = if rebuild {
            if let Err(e) = self.clear_cache_files() {
                warnings.push(format!("缓存无法保存 · {e}"));
            }
            self.entries.clear();
            self.delta_count = 0;
            self.next_seq = 0;
            HashMap::new()
        } else {
            let (disk, dirty) = self.load_disk_cache();
            if dirty {
                cache_dirty = true;
            }
            disk
        };
        let initial_cached_count = old.len();

        let mut tracks = vec![];
        let mut next_entries = HashMap::new();
        let mut seen = HashSet::new();
        let mut pending = vec![];
        let mut offline = 0;

        for root in &roots {
            for entry in WalkDir::new(root).follow_links(false) {
                let e = match entry {
                    Ok(e) => e,
                    Err(error) => {
                        warnings.push(error.to_string());
                        continue;
                    }
                };
                let path = e.path();
                if !e.file_type().is_file()
                    || e.file_name().to_string_lossy().starts_with(".discarium-")
                {
                    continue;
                }
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if !matches!(
                    ext.as_str(),
                    "mp3" | "flac" | "ogg" | "opus" | "m4a" | "wav" | "aif" | "aiff" | "ape" | "wv"
                ) {
                    continue;
                }
                if !seen.insert(path.to_path_buf()) {
                    continue;
                }
                // Offline, recall-on-open or recall-on-data-access cloud placeholders.
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if path
                        .metadata()
                        .is_ok_and(|m| m.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0)
                    {
                        offline += 1;
                        continue;
                    }
                }
                if let Some(mut cached_entry) = old.remove(path)
                    && tags::stamp(path).is_ok_and(|s| s == cached_entry.stamp)
                {
                    self.stats.cache_hits += 1;
                    cached_entry.touched = self.bump_seq();
                    let hydrated = self.hydrate_track(&cached_entry);
                    tracks.push(hydrated);
                    next_entries.insert(path.to_path_buf(), cached_entry);
                    continue;
                }
                pending.push(path.to_path_buf());
            }
        }

        if !pending.is_empty() || !old.is_empty() || initial_cached_count != next_entries.len() {
            cache_dirty = true;
        }

        // Bound simultaneous cover decodes and avoid saturating slower removable drives.
        let total = tracks.len() + pending.len();
        let cached = tracks.len();
        progress(cached, total);

        let mut parsed_results: Vec<(Track, Option<Vec<u8>>)> = Vec::new();
        std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            for chunk in pending.chunks(pending.len().div_ceil(4).max(1)) {
                let sender = sender.clone();
                scope.spawn(move || {
                    for path in chunk {
                        let result =
                            scan_track(path).map_err(|e| format!("{} · {e}", path.display()));
                        if sender.send(result).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(sender);
            let mut last = std::time::Instant::now();
            for (i, result) in receiver.into_iter().enumerate() {
                match result {
                    Ok(Some(item)) => parsed_results.push(item),
                    Ok(None) => {}
                    Err(e) => warnings.push(e),
                }
                if last.elapsed().as_millis() > 100 || i + 1 == pending.len() {
                    progress(cached + i + 1, total);
                    last = std::time::Instant::now();
                }
            }
        });

        let mut thumb_write_warned = false;
        for (track, thumb_bytes) in parsed_results {
            self.stats.parsed_tracks += 1;
            let thumb = if let Some(jpeg) = thumb_bytes {
                self.stats.thumbs_built += 1;
                match self.write_thumb(&jpeg) {
                    Ok(key) => Some(key),
                    Err(e) => {
                        if !thumb_write_warned {
                            warnings.push(format!("缓存无法保存 · {e}"));
                            thumb_write_warned = true;
                        }
                        None
                    }
                }
            } else {
                None
            };
            let touched = self.bump_seq();
            let entry = CachedEntry {
                path: track.path.clone(),
                stamp: track.stamp.clone(),
                fields: track.fields.clone(),
                cover_state: track.cover_state,
                thumb,
                seconds: track.seconds,
                bitrate: track.bitrate,
                hz: track.hz,
                size: track.size,
                embedded: track.embedded,
                touched,
            };
            next_entries.insert(PathBuf::from(&track.path), entry);
            tracks.push(track);
        }

        if offline > 0 {
            warnings.push(format!("跳过 {offline} 个云端文件，请先下载到本机"));
        }
        tracks.sort_by_cached_key(|t| t.fields.get("title").unwrap_or(&t.path).to_lowercase());
        self.allowed = tracks.iter().map(|t| PathBuf::from(&t.path)).collect();
        self.entries = next_entries;

        let needs_persist = cache_dirty
            || !self.index_path().try_exists().unwrap_or(false)
            || self.cache_bytes() > self.max_bytes;
        if needs_persist {
            let all: Vec<CachedEntry> = self.entries.values().cloned().collect();
            if let Err(e) = self.persist_full(&all) {
                warnings.push(format!("缓存无法保存 · {e}"));
            }
        } else {
            self.cleanup_legacy_cache();
        }

        Ok(Snapshot {
            roots,
            tracks,
            warnings,
            cache: self.cache.clone(),
            bytes: self.cache_bytes(),
        })
    }

    pub fn record_save(&mut self, path: &Path, saved: Track, cover_changed: bool) -> SaveOutcome {
        let mut warning = None;
        let fields = summary_fields(&saved.fields);
        let (cover, cover_state, thumb) = if !cover_changed {
            if let Some(existing) = self.entries.get(path).cloned() {
                match existing.cover_state {
                    CoverState::Ready => match existing.thumb.as_deref().and_then(|k| self.read_thumb(k)) {
                        Some(bytes) => {
                            self.stats.thumbs_reused += 1;
                            (
                                tags::jpeg_data_url(&bytes),
                                CoverState::Ready,
                                existing.thumb,
                            )
                        }
                        None => (String::new(), CoverState::Pending, None),
                    },
                    other => (String::new(), other, None),
                }
            } else if saved.cover_state == CoverState::Ready && !saved.cover.is_empty() {
                match tags::thumbnail_from_data_url(&saved.cover) {
                    Ok(jpeg) => {
                        self.stats.thumbs_built += 1;
                        let key = match self.write_thumb(&jpeg) {
                            Ok(k) => Some(k),
                            Err(e) => {
                                warning = Some(format!("缓存无法保存 · {e}"));
                                None
                            }
                        };
                        (tags::jpeg_data_url(&jpeg), CoverState::Ready, key)
                    }
                    Err(_) => (String::new(), CoverState::Unreadable, None),
                }
            } else {
                (String::new(), saved.cover_state, None)
            }
        } else if saved.cover_state == CoverState::Ready && !saved.cover.is_empty() {
            match tags::thumbnail_from_data_url(&saved.cover) {
                Ok(jpeg) => {
                    self.stats.thumbs_built += 1;
                    let key = match self.write_thumb(&jpeg) {
                        Ok(k) => Some(k),
                        Err(e) => {
                            warning = Some(format!("缓存无法保存 · {e}"));
                            None
                        }
                    };
                    (tags::jpeg_data_url(&jpeg), CoverState::Ready, key)
                }
                Err(_) => (String::new(), CoverState::Unreadable, None),
            }
        } else {
            (String::new(), saved.cover_state, None)
        };

        let touched = self.bump_seq();
        let entry = CachedEntry {
            path: saved.path.clone(),
            stamp: saved.stamp.clone(),
            fields: fields.clone(),
            cover_state,
            thumb,
            seconds: saved.seconds,
            bitrate: saved.bitrate,
            hz: saved.hz,
            size: saved.size,
            embedded: saved.embedded,
            touched,
        };
        self.entries.insert(path.to_path_buf(), entry.clone());
        if let Err(e) = self.append_delta(&entry)
            && warning.is_none()
        {
            warning = Some(format!("缓存无法保存 · {e}"));
        }

        let summary = Track {
            path: saved.path.clone(),
            stamp: saved.stamp.clone(),
            fields,
            cover,
            cover_state,
            seconds: saved.seconds,
            bitrate: saved.bitrate,
            hz: saved.hz,
            size: saved.size,
            embedded: saved.embedded,
        };
        SaveOutcome {
            track: saved,
            summary,
            bytes: self.cache_bytes(),
            warning,
        }
    }
}

fn scan_track(path: &Path) -> Result<Option<(Track, Option<Vec<u8>>)>> {
    // Only probe failed candidates so a misleading extension doesn't generate a tag error.
    match tags::read_summary(path) {
        Ok(item) => Ok(Some(item)),
        Err(error) => {
            let file = std::io::BufReader::new(fs::File::open(path)?);
            let probe = lofty::probe::Probe::new(file).guess_file_type()?;
            if probe.file_type().is_none() {
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}
