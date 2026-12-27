use crate::tags::{self, Track};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Serialize)]
pub struct Snapshot {
    pub roots: Vec<PathBuf>,
    pub tracks: Vec<Track>,
    pub warnings: Vec<String>,
    pub cache: PathBuf,
    pub bytes: u64,
}
pub struct Library {
    pub config: PathBuf,
    pub cache: PathBuf,
    pub allowed: HashSet<PathBuf>,
}
impl Library {
    pub fn home(&self) -> Result<&Path> {
        self.config.parent().context("缺少数据目录")
    }
    pub fn journal(&self) -> Result<crate::backups::Journal> {
        crate::backups::Journal::open(self.home()?)
    }
    pub fn new() -> Result<Self> {
        let config = dirs::config_local_dir()
            .context("未找到用户目录")?
            .join("Discarium")
            .join("folders.json");
        let cache = std::env::current_exe()?
            .parent()
            .context("未找到程序目录")?
            .join("cache")
            .join("discarium-index-v1.json");
        Ok(Self {
            config,
            cache,
            allowed: HashSet::new(),
        })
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
    pub fn scan(&mut self, rebuild: bool, progress: impl Fn(usize, usize)) -> Result<Snapshot> {
        let roots = self.roots()?;
        let cached: Vec<Track> = if rebuild {
            vec![]
        } else {
            fs::read(&self.cache)
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default()
        };
        let mut old: HashMap<_, _> = cached
            .into_iter()
            .map(|t| (PathBuf::from(&t.path), t))
            .collect();
        let mut warnings = vec![];
        if let Err(e) = self.journal() {
            warnings.push(format!("写入恢复失败 · {e:#}"));
        }
        let mut tracks = vec![];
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
                use std::os::windows::fs::MetadataExt;
                if path
                    .metadata()
                    .is_ok_and(|m| m.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0)
                {
                    offline += 1;
                    continue;
                }
                if let Some(t) = old.remove(path)
                    && tags::stamp(path).is_ok_and(|s| s == t.stamp)
                {
                    tracks.push(t);
                    continue;
                }
                pending.push(path.to_path_buf());
            }
        }
        // Bound simultaneous cover decodes and avoid saturating slower removable drives.
        let total = tracks.len() + pending.len();
        let cached = tracks.len();
        progress(cached, total);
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
                    Ok(Some(t)) => tracks.push(t),
                    Ok(None) => {}
                    Err(e) => warnings.push(e),
                }
                if last.elapsed().as_millis() > 100 || i + 1 == pending.len() {
                    progress(cached + i + 1, total);
                    last = std::time::Instant::now();
                }
            }
        });
        if offline > 0 {
            warnings.push(format!("跳过 {offline} 个云端文件，请先下载到本机"));
        }
        tracks.sort_by_cached_key(|t| t.fields.get("title").unwrap_or(&t.path).to_lowercase());
        self.allowed = tracks.iter().map(|t| PathBuf::from(&t.path)).collect();
        // Replace the entire owned index each scan, pruning stale files and limiting disk use.
        let mut end = tracks.len();
        loop {
            let data = serde_json::to_vec(&tracks[..end])?;
            if data.len() <= 64 * 1024 * 1024 {
                if let Err(e) = self.journal().and_then(|j| j.store(&self.cache, &data)) {
                    warnings.push(format!("缓存无法保存 · {e}"))
                }
                break;
            }
            end /= 2;
        }
        Ok(Snapshot {
            roots,
            tracks,
            warnings,
            cache: self.cache.clone(),
            bytes: self.cache.metadata().map(|m| m.len()).unwrap_or_default(),
        })
    }
}

fn scan_track(path: &Path) -> Result<Option<Track>> {
    // Only probe failed candidates so a misleading extension doesn't generate a tag error.
    match tags::read(path, true) {
        Ok(track) => Ok(Some(track)),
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
