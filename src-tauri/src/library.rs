use crate::tags::{self, CoverState, Fields, Track};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024;
const INDEX_VERSION: u32 = 3;
const INDEX_FILE: &str = "index-v2.json";
const DELTA_FILE: &str = "index-v2.delta.jsonl";
const THUMBS_DIR: &str = "thumbs";
const THUMB_PREFIX: &str = "discarium-";
const THUMB_SUFFIX: &str = ".jpg";
const MAX_THUMB_BYTES: u64 = 512 * 1024;
const DELTA_COMPACT_COUNT: usize = 64;
const DELTA_COMPACT_BYTES: u64 = 64 * 1024;
const PENDING_RECOVER_PER_SCAN: usize = 16;
const THUMB_INDEX_OVERHEAD: u64 = 64;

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    artist_photos: Vec<tags::portraits::Portrait>,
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
struct IndexEnvelope<T = Vec<CachedEntry>> {
    version: u32,
    #[serde(default)]
    min_evicted_thumb: u64,
    entries: T,
}

fn encode_index(
    bytes: &mut Vec<u8>,
    entries: &[&CachedEntry],
    min_evicted_thumb: u64,
) -> Result<()> {
    bytes.clear();
    serde_json::to_writer(
        bytes,
        &IndexEnvelope {
            version: INDEX_VERSION,
            min_evicted_thumb,
            entries,
        },
    )?;
    Ok(())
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
    min_evicted_thumb: u64,
    pub stats: CacheStats,
}

fn is_reparse_or_symlink(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    is_link(&meta)
}

fn is_link(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT covers junctions, mount points, and symlinks.
        if meta.file_attributes() & 0x0400 != 0 {
            return true;
        }
    }
    false
}

fn store_atomic(file: &Path, bytes: &[u8]) -> Result<()> {
    let dir = file.parent().context("缺少数据目录")?;
    ensure!(!is_reparse_or_symlink(dir), "缓存目录不可用");
    fs::create_dir_all(dir)?;
    ensure!(!is_reparse_or_symlink(dir), "缓存目录不可用");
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
    key.len() == 32 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn owned_thumb_key(file_name: &OsStr) -> Option<&str> {
    let s = file_name.to_str()?;
    let key = s.strip_prefix(THUMB_PREFIX)?.strip_suffix(THUMB_SUFFIX)?;
    valid_thumb_key(key).then_some(key)
}

fn summary_fields(fields: &Fields) -> Fields {
    fields
        .iter()
        .filter(|(k, _)| k.as_str() != "lyrics" && k.as_str() != "comment")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

impl Library {
    pub fn home(&self) -> Result<&Path> {
        self.config.parent().context("缺少数据目录")
    }
    pub fn journal(&self) -> Result<crate::backups::Journal> {
        crate::backups::Journal::open(self.home()?)
    }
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
            min_evicted_thumb: 0,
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
            min_evicted_thumb: 0,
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
        self.thumbs_dir()
            .join(format!("{THUMB_PREFIX}{key}{THUMB_SUFFIX}"))
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.saturating_add(1);
        self.next_seq
    }

    fn verify_owned_cache_dir(&self) -> Result<()> {
        if self.cache.symlink_metadata().is_ok() {
            ensure!(!is_reparse_or_symlink(&self.cache), "缓存目录不可用");
            ensure!(self.cache.is_dir(), "缓存目录不可用");
        }
        Ok(())
    }

    /// Returns the verified thumbs directory only when both `self.cache` and `thumbs/` are real
    /// directories (not symlinks or Windows reparse points/junctions) and `thumbs/` resolves
    /// strictly inside `self.cache`.
    fn verified_thumbs_dir(&self) -> Option<PathBuf> {
        if is_reparse_or_symlink(&self.cache) {
            return None;
        }
        let thumbs = self.thumbs_dir();
        if is_reparse_or_symlink(&thumbs) {
            return None;
        }
        let Ok(meta) = fs::symlink_metadata(&thumbs) else {
            return None;
        };
        if !meta.is_dir() {
            return None;
        }
        let Ok(cache_canon) = fs::canonicalize(&self.cache) else {
            return None;
        };
        let Ok(thumbs_canon) = fs::canonicalize(&thumbs) else {
            return None;
        };
        if !thumbs_canon.starts_with(&cache_canon) {
            return None;
        }
        Some(thumbs)
    }

    fn cleanup_legacy_cache(&self) {
        let Some(legacy) = &self.legacy_cache else {
            return;
        };
        if legacy.parent() == Some(self.cache.as_path()) {
            return;
        }
        if is_reparse_or_symlink(legacy) || legacy.parent().is_some_and(is_reparse_or_symlink) {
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
        if is_reparse_or_symlink(&self.cache) {
            return Ok(());
        }
        for file in [self.index_path(), self.delta_path()] {
            if !is_reparse_or_symlink(&file)
                && fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file())
            {
                fs::remove_file(&file)?;
            }
        }
        if let Some(thumbs) = self.verified_thumbs_dir() {
            for entry in fs::read_dir(&thumbs)? {
                let entry = entry?;
                let path = entry.path();
                if is_reparse_or_symlink(&path) || !entry.file_type()?.is_file() {
                    continue;
                }
                if owned_thumb_key(&entry.file_name()).is_some() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Ok(())
    }

    pub fn read_thumb(&self, key: &str) -> Option<Vec<u8>> {
        if !valid_thumb_key(key) {
            return None;
        }
        let thumbs = self.verified_thumbs_dir()?;
        let path = thumbs.join(format!("{THUMB_PREFIX}{key}{THUMB_SUFFIX}"));
        if is_reparse_or_symlink(&path) {
            return None;
        }
        let file = fs::File::open(path).ok()?;
        let mut buf = Vec::new();
        file.take(MAX_THUMB_BYTES + 1).read_to_end(&mut buf).ok()?;
        if buf.is_empty() || buf.len() as u64 > MAX_THUMB_BYTES {
            return None;
        }
        (thumb_key(&buf) == key).then_some(buf)
    }

    fn write_thumb(&self, jpeg: &[u8]) -> Result<String> {
        self.verify_owned_cache_dir()?;
        let thumbs = self.thumbs_dir();
        if thumbs.symlink_metadata().is_ok() {
            ensure!(!is_reparse_or_symlink(&thumbs), "缓存目录不可用");
        }
        fs::create_dir_all(&thumbs)?;
        if self.verified_thumbs_dir().is_none() {
            bail!("缓存目录不可用");
        }
        let key = thumb_key(jpeg);
        let path = self.thumb_path(&key);
        ensure!(!is_reparse_or_symlink(&path), "缓存目录不可用");
        if !fs::metadata(&path).is_ok_and(|m| m.len() == jpeg.len() as u64) {
            store_atomic(&path, jpeg)?;
        }
        Ok(key)
    }

    fn summary(entry: &CachedEntry) -> Track {
        Track {
            path: entry.path.clone(),
            stamp: entry.stamp.clone(),
            fields: entry.fields.clone(),
            external_ids: Fields::new(),
            cover: String::new(),
            artist_photos: entry.artist_photos.clone(),
            thumb_key: entry.thumb.clone(),
            cover_state: entry.cover_state,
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
        self.min_evicted_thumb = 0;

        if is_reparse_or_symlink(&self.cache) {
            return (HashMap::new(), false);
        }

        let index_path = self.index_path();
        if !is_reparse_or_symlink(&index_path) && index_path.try_exists().unwrap_or(false) {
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
                Some(env)
            });
            match parsed {
                Some(env) => {
                    self.min_evicted_thumb = env.min_evicted_thumb;
                    for e in env.entries {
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
        if !is_reparse_or_symlink(&delta_path) && delta_path.try_exists().unwrap_or(false) {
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
        self.cache_inventory(|_, _| {})
    }

    fn cache_inventory(&self, mut visit: impl FnMut(&str, u64)) -> u64 {
        if is_reparse_or_symlink(&self.cache) {
            return 0;
        }
        let mut total = 0u64;
        for file in [self.index_path(), self.delta_path()] {
            if !is_reparse_or_symlink(&file)
                && let Ok(meta) = fs::metadata(file)
            {
                total = total.saturating_add(meta.len());
            }
        }
        if let Some(thumbs) = self.verified_thumbs_dir()
            && let Ok(read_dir) = fs::read_dir(thumbs)
        {
            for entry in read_dir.flatten() {
                if let Some(key) = owned_thumb_key(&entry.file_name())
                    && let Ok(meta) = entry.metadata()
                    && meta.is_file()
                    && !is_link(&meta)
                {
                    visit(key, meta.len());
                    total = total.saturating_add(meta.len());
                }
            }
        }
        total
    }

    fn persist_full(&mut self) -> Result<()> {
        self.verify_owned_cache_dir()?;
        fs::create_dir_all(&self.cache)?;
        let thumbs_dir = self.thumbs_dir();
        if thumbs_dir.symlink_metadata().is_ok() {
            ensure!(!is_reparse_or_symlink(&thumbs_dir), "缓存目录不可用");
        }
        fs::create_dir_all(&thumbs_dir)?;
        let verified_thumbs = self.verified_thumbs_dir().context("缓存目录不可用")?;

        let mut persisted: Vec<_> = self.entries.values().collect();
        let mut referenced: HashMap<String, (u64, u64)> = HashMap::new();
        for e in &persisted {
            if let Some(key) = e.thumb.as_deref()
                && valid_thumb_key(key)
            {
                if let Some((touched, _)) = referenced.get_mut(key) {
                    *touched = (*touched).max(e.touched);
                    continue;
                }
                let path = verified_thumbs.join(format!("{THUMB_PREFIX}{key}{THUMB_SUFFIX}"));
                let size = if is_reparse_or_symlink(&path) {
                    0
                } else {
                    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
                };
                if size > 0 {
                    referenced.insert(key.to_owned(), (e.touched, size));
                }
            }
        }

        // Remove only unreferenced owned thumbnail files inside the verified thumbs directory.
        if let Ok(read_dir) = fs::read_dir(&verified_thumbs) {
            for item in read_dir.flatten() {
                let path = item.path();
                if is_reparse_or_symlink(&path) || !item.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                if let Some(key) = owned_thumb_key(&item.file_name())
                    && !referenced.contains_key(key)
                {
                    let _ = fs::remove_file(path);
                }
            }
        }

        let mut min_evicted_thumb = 0u64;
        let mut thumb_total: u64 = referenced.values().map(|(_, sz)| *sz).sum();
        let mut index_bytes = Vec::new();
        encode_index(&mut index_bytes, &persisted, min_evicted_thumb)?;

        // Phase 1: Evict thumbnails granularly (oldest first) before touching metadata.
        if index_bytes.len() as u64 + thumb_total > self.max_bytes && !referenced.is_empty() {
            let mut order: Vec<(u64, String, u64)> = referenced
                .into_iter()
                .map(|(k, (touched, sz))| (touched, k, sz))
                .collect();
            order.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

            let mut evicted_keys = HashSet::new();
            for (_, key, sz) in order {
                if index_bytes.len() as u64 + thumb_total <= self.max_bytes {
                    break;
                }
                let path = verified_thumbs.join(format!("{THUMB_PREFIX}{key}{THUMB_SUFFIX}"));
                if !is_reparse_or_symlink(&path) {
                    let _ = fs::remove_file(path);
                }
                thumb_total = thumb_total.saturating_sub(sz);
                min_evicted_thumb = if min_evicted_thumb == 0 {
                    sz
                } else {
                    min_evicted_thumb.min(sz)
                };
                evicted_keys.insert(key);
                self.stats.thumbs_evicted += 1;
            }
            if !evicted_keys.is_empty() {
                drop(persisted);
                for entry in self.entries.values_mut() {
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
                persisted = self.entries.values().collect();
                encode_index(&mut index_bytes, &persisted, min_evicted_thumb)?;
            }
        }

        // Sorting leaves the compact JSON length unchanged. Measure each removed
        // row once, including its comma unless it was the only remaining row.
        if index_bytes.len() as u64 > self.max_bytes && !persisted.is_empty() {
            let total_entries = persisted.len();
            persisted.sort_by(|a, b| b.touched.cmp(&a.touched).then_with(|| a.path.cmp(&b.path)));
            let mut remaining = index_bytes.len() as u64;
            let mut row = Vec::new();
            while remaining > self.max_bytes
                && let Some(entry) = persisted.pop()
            {
                row.clear();
                serde_json::to_writer(&mut row, entry)?;
                remaining -= row.len() as u64 + u64::from(!persisted.is_empty());
            }
            self.stats.metadata_evicted += total_entries - persisted.len();
            encode_index(&mut index_bytes, &persisted, min_evicted_thumb)?;
            debug_assert_eq!(remaining, index_bytes.len() as u64);
        }

        store_atomic(&self.index_path(), &index_bytes)?;
        let delta = self.delta_path();
        if !is_reparse_or_symlink(&delta) && delta.try_exists().unwrap_or(false) {
            let _ = fs::remove_file(delta);
        }
        self.delta_count = 0;
        self.min_evicted_thumb = min_evicted_thumb;
        self.stats.full_index_writes += 1;
        self.cleanup_legacy_cache();
        Ok(())
    }

    fn append_delta(&mut self, entry: &CachedEntry) -> Result<u64> {
        self.verify_owned_cache_dir()?;
        fs::create_dir_all(&self.cache)?;
        let delta_path = self.delta_path();
        ensure!(!is_reparse_or_symlink(&delta_path), "缓存目录不可用");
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
        if self.delta_count < DELTA_COMPACT_COUNT && delta_size < DELTA_COMPACT_BYTES {
            let bytes = self.cache_bytes();
            if bytes <= self.max_bytes {
                return Ok(bytes);
            }
        }
        self.persist_full()?;
        Ok(self.cache_bytes())
    }

    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        if self.config.try_exists()? {
            return Ok(serde_json::from_slice(&fs::read(&self.config)?)?);
        }
        Ok(dirs::audio_dir().into_iter().collect())
    }

    pub fn change(&self, add: Option<PathBuf>, remove: Option<PathBuf>) -> Result<()> {
        let mut roots = self.roots()?;
        let added = add.is_some();
        if let Some(path) = add
            && !roots.contains(&path)
        {
            roots.push(path)
        }
        roots.retain(|p| Some(p) != remove.as_ref());
        let journal = self.journal()?;
        if added {
            journal.check_folder_if_reachable(&roots)?;
        }
        journal.store(&self.config, &serde_json::to_vec(&roots)?)
    }

    pub fn check(&self, path: &Path) -> Result<()> {
        ensure!(
            self.allowed.contains(path) && !path.is_symlink(),
            "请先扫描此文件"
        );
        Ok(())
    }

    fn build_thumb_from_data_url(
        &mut self,
        data: &str,
        warning: &mut Option<String>,
    ) -> (CoverState, Option<String>) {
        match tags::thumbnail_from_data_url(data) {
            Ok(jpeg) => {
                self.stats.thumbs_built += 1;
                match self.write_thumb(&jpeg) {
                    Ok(key) => (CoverState::Ready, Some(key)),
                    Err(e) => {
                        *warning = Some(format!("缓存无法保存 · {e}"));
                        (CoverState::Pending, None)
                    }
                }
            }
            Err(_) => (CoverState::Unreadable, None),
        }
    }

    pub fn scan(&mut self, rebuild: bool, progress: impl Fn(usize, usize)) -> Result<Snapshot> {
        let roots = self.roots()?;
        let mut warnings = vec![];
        if let Err(e) = self.journal() {
            warnings.push(format!("写入恢复失败 · {e:#}"));
        }
        let mut cache_dirty = rebuild;

        let mut old = if rebuild {
            if let Err(e) = self.clear_cache_files() {
                warnings.push(format!("缓存无法保存 · {e}"));
            }
            self.entries.clear();
            self.delta_count = 0;
            self.next_seq = 0;
            self.min_evicted_thumb = 0;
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
                    tracks.push(Self::summary(&cached_entry));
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

        let mut thumb_write_warned = false;
        std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::sync_channel(8);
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
                    Ok(Some((mut track, thumb_bytes))) => {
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
                            artist_photos: track.artist_photos.clone(),
                            path: track.path.clone(),
                            stamp: track.stamp.clone(),
                            fields: track.fields.clone(),
                            cover_state: track.cover_state,
                            thumb: thumb.clone(),
                            seconds: track.seconds,
                            bitrate: track.bitrate,
                            hz: track.hz,
                            size: track.size,
                            embedded: track.embedded,
                            touched,
                        };
                        next_entries.insert(PathBuf::from(&track.path), entry);
                        track.thumb_key = thumb;
                        tracks.push(track);
                    }
                    Ok(None) => {}
                    Err(e) => warnings.push(e),
                }
                if last.elapsed().as_millis() > 100 || i + 1 == pending.len() {
                    progress(cached + i + 1, total);
                    last = std::time::Instant::now();
                }
            }
        });

        // Estimate active cache size from currently referenced thumbnails + index (excluding
        // orphaned thumbnails from deleted tracks that persist_full is about to prune).
        let mut sizes = HashMap::new();
        let mut cache_bytes = self.cache_inventory(|key, len| {
            if (1..=MAX_THUMB_BYTES).contains(&len) {
                sizes.insert(key.to_owned(), len);
            }
        });
        let mut running_bytes = fs::metadata(self.index_path())
            .map(|m| m.len())
            .unwrap_or(0);
        for track in &mut tracks {
            if track.cover_state != CoverState::Ready {
                track.thumb_key = None;
                continue;
            }
            if let Some(size) = track.thumb_key.as_ref().and_then(|k| sizes.get_mut(k)) {
                // Shared album art counts once, but later rows still need the key.
                running_bytes = running_bytes.saturating_add(std::mem::take(size));
                continue;
            }
            track.cover_state = CoverState::Pending;
            track.thumb_key = None;
            if let Some(entry) = next_entries.get_mut(Path::new(&track.path)) {
                entry.cover_state = CoverState::Pending;
                entry.thumb = None;
            }
            cache_dirty = true;
        }
        self.stats.thumbs_reused += tracks[..cached]
            .iter()
            .filter(|t| t.thumb_key.is_some())
            .count();

        // Bounded recovery for Pending thumbnails when budget headroom permits.
        // Avoids thrashing under tight budgets (using min_evicted_thumb + JSON field overhead)
        // and caps work per scan.
        let min_needed = self.min_evicted_thumb.saturating_add(THUMB_INDEX_OVERHEAD);
        let headroom_ok = if self.min_evicted_thumb > 0 {
            running_bytes.saturating_add(min_needed) <= self.max_bytes
        } else {
            running_bytes.saturating_add(THUMB_INDEX_OVERHEAD) < self.max_bytes
        };
        if !rebuild && headroom_ok {
            let mut attempted = 0usize;
            for track in &mut tracks {
                if attempted >= PENDING_RECOVER_PER_SCAN {
                    break;
                }
                if track.cover_state != CoverState::Pending {
                    continue;
                }
                if self.min_evicted_thumb > 0
                    && running_bytes.saturating_add(min_needed) > self.max_bytes
                {
                    break;
                }
                let path = PathBuf::from(&track.path);
                attempted += 1;
                let Ok((fresh, thumb_bytes)) = tags::read_summary(&path) else {
                    continue;
                };
                if let Some(jpeg) = thumb_bytes {
                    let est_len = (jpeg.len() as u64).saturating_add(THUMB_INDEX_OVERHEAD);
                    if running_bytes.saturating_add(est_len) > self.max_bytes {
                        break;
                    }
                    self.stats.thumbs_built += 1;
                    match self.write_thumb(&jpeg) {
                        Ok(key) => {
                            running_bytes = running_bytes.saturating_add(est_len);
                            track.thumb_key = Some(key.clone());
                            track.cover_state = CoverState::Ready;
                            if let Some(entry) = next_entries.get_mut(&path) {
                                entry.cover_state = CoverState::Ready;
                                entry.thumb = Some(key);
                            }
                            cache_dirty = true;
                        }
                        Err(e) => {
                            if !thumb_write_warned {
                                warnings.push(format!("缓存无法保存 · {e}"));
                            }
                            break;
                        }
                    }
                } else {
                    track.cover_state = fresh.cover_state;
                    if let Some(entry) = next_entries.get_mut(&path) {
                        entry.cover_state = fresh.cover_state;
                        entry.thumb = None;
                    }
                    cache_dirty = true;
                }
            }
        }

        if offline > 0 {
            warnings.push(format!("跳过 {offline} 个云端文件，请先下载到本机"));
        }
        tracks.sort_by_cached_key(|t| t.fields.get("title").unwrap_or(&t.path).to_lowercase());
        self.allowed = tracks.iter().map(|t| PathBuf::from(&t.path)).collect();
        self.entries = next_entries;

        let needs_persist = cache_dirty
            || !self.index_path().try_exists().unwrap_or(false)
            || cache_bytes > self.max_bytes;
        if needs_persist {
            if let Err(e) = self.persist_full() {
                warnings.push(format!("缓存无法保存 · {e}"));
            }
            cache_bytes = self.cache_bytes();
            for track in &mut tracks {
                if let Some(entry) = self.entries.get(Path::new(&track.path)) {
                    track.thumb_key.clone_from(&entry.thumb);
                    track.cover_state = entry.cover_state;
                }
            }
        } else {
            self.cleanup_legacy_cache();
        }

        Ok(Snapshot {
            roots,
            tracks,
            warnings,
            cache: self.cache.clone(),
            bytes: cache_bytes,
        })
    }

    pub fn portrait_hint(
        &self,
        path: &Path,
        stamp: &str,
        index: usize,
    ) -> Option<(String, tags::portraits::Portrait)> {
        let entry = self
            .entries
            .get(path)
            .filter(|entry| entry.stamp == stamp)?;
        let artist = entry.fields.get("artist")?;
        Some((artist.clone(), entry.artist_photos.get(index)?.clone()))
    }

    pub fn validated_cover(&self, path: &Path) -> Option<String> {
        self.entries
            .get(path)
            .filter(|entry| matches!(entry.cover_state, CoverState::Ready | CoverState::Pending))
            .map(|entry| entry.stamp.clone())
    }

    pub fn finish_open(&mut self, path: &Path, opened: Track) -> Result<Track> {
        self.check(path)?;
        ensure!(tags::stamp(path)? == opened.stamp, "读取时文件已变化");
        if self
            .entries
            .get(path)
            .is_some_and(|e| e.stamp != opened.stamp)
        {
            // External edits invalidate both the sidebar metadata and its thumbnail.
            let outcome = self.cache_track(path, None, opened);
            return Ok(Track {
                thumb_key: outcome.summary.thumb_key,
                ..outcome.track
            });
        }
        self.maybe_recover_pending(path, &opened);
        Ok(Track {
            thumb_key: self.entries.get(path).and_then(|e| e.thumb.clone()),
            ..opened
        })
    }

    /// Opportunistically backfills a Pending thumbnail when a track is opened on demand and
    /// cache budget headroom permits. Never fails the open operation.
    pub fn maybe_recover_pending(&mut self, path: &Path, opened: &Track) {
        let Some(existing) = self.entries.get(path).cloned() else {
            return;
        };
        if existing.cover_state != CoverState::Pending
            || existing.stamp != opened.stamp
            || opened.cover_state != CoverState::Ready
            || opened.cover.is_empty()
        {
            return;
        }
        let current_bytes = self.cache_bytes();
        let min_needed = self.min_evicted_thumb.saturating_add(THUMB_INDEX_OVERHEAD);
        if self.min_evicted_thumb > 0 && current_bytes.saturating_add(min_needed) > self.max_bytes {
            return;
        }
        let Ok(jpeg) = tags::thumbnail_from_data_url(&opened.cover) else {
            return;
        };
        let est_len = (jpeg.len() as u64).saturating_add(THUMB_INDEX_OVERHEAD);
        if current_bytes.saturating_add(est_len) > self.max_bytes {
            return;
        }
        self.stats.thumbs_built += 1;
        let Ok(key) = self.write_thumb(&jpeg) else {
            return;
        };
        let mut updated = existing;
        updated.cover_state = CoverState::Ready;
        updated.thumb = Some(key);
        updated.touched = self.bump_seq();
        self.entries.insert(path.to_path_buf(), updated.clone());
        let _ = self.append_delta(&updated);
    }

    pub fn record_save(
        &mut self,
        path: &Path,
        expected_stamp: &str,
        saved: Track,
        cover_changed: bool,
    ) -> SaveOutcome {
        self.cache_track(path, (!cover_changed).then_some(expected_stamp), saved)
    }

    fn cache_track(
        &mut self,
        path: &Path,
        reuse_cover_from: Option<&str>,
        saved: Track,
    ) -> SaveOutcome {
        let mut warning = None;
        let fields = summary_fields(&saved.fields);

        // Reuse existing cached thumbnail only when the cover wasn't edited AND the cached entry
        // matches the exact pre-save file version and cover presence state.
        let can_reuse_existing = self.entries.get(path).is_some_and(|existing| {
            Some(existing.stamp.as_str()) == reuse_cover_from
                && existing.cover_state == saved.cover_state
        });

        let (cover_state, thumb) = if can_reuse_existing {
            let existing = &self.entries[path];
            if existing.cover_state == CoverState::Ready {
                self.stats.thumbs_reused += 1;
            }
            (existing.cover_state, existing.thumb.clone())
        } else if saved.cover_state == CoverState::Ready && !saved.cover.is_empty() {
            self.build_thumb_from_data_url(&saved.cover, &mut warning)
        } else {
            (saved.cover_state, None)
        };

        let touched = self.bump_seq();
        let entry = CachedEntry {
            artist_photos: saved.artist_photos.clone(),
            path: saved.path.clone(),
            stamp: saved.stamp.clone(),
            fields,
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
        let bytes = self.append_delta(&entry).unwrap_or_else(|e| {
            warning.get_or_insert_with(|| format!("缓存无法保存 · {e}"));
            self.cache_bytes()
        });

        let summary = Self::summary(&self.entries[path]);
        SaveOutcome {
            track: saved,
            summary,
            bytes,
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
