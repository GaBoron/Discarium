#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod backups;
mod batch;
mod catalogs;
mod codecs;
mod enrichment;
mod library;
mod lyrics;
mod online;
mod owned;
mod replaygain;
mod tags;
mod updates;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use library::{Library, SaveOutcome, Snapshot};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tags::{Fields, Track};

type Shared = Arc<Mutex<Library>>;

#[tauri::command]
fn cancel_gain(generation: tauri::State<'_, Arc<AtomicUsize>>) {
    generation.fetch_add(1, Ordering::Relaxed);
}

#[tauri::command]
async fn analyze_gain(
    state: tauri::State<'_, Shared>,
    generation: tauri::State<'_, Arc<AtomicUsize>>,
    sources: Vec<replaygain::Source>,
    album: bool,
    true_peak: bool,
    skip: bool,
    progress: tauri::ipc::Channel<usize>,
) -> Result<replaygain::Analysis, String> {
    let shared = state.inner().clone();
    let generation = generation.inner().clone();
    let current = generation.load(Ordering::Relaxed);
    work(move || {
        {
            let library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
            for source in &sources {
                library.check(&source.path)?;
            }
        }
        replaygain::analyze(
            &sources,
            album,
            true_peak,
            skip,
            || generation.load(Ordering::Relaxed) != current,
            |done| Ok(progress.send(done)?),
        )
    })
    .await
}

async fn work<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}
#[tauri::command]
async fn scan(
    window: tauri::Window,
    state: tauri::State<'_, Shared>,
    add: bool,
    remove: Option<PathBuf>,
    rebuild: bool,
) -> Result<Snapshot, String> {
    let shared = state.inner().clone();
    work(move || {
        let folder = if add {
            rfd::FileDialog::new().pick_folder()
        } else {
            None
        };
        let mut library = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("曲库忙，请重启"))?;
        if folder.is_some() || remove.is_some() {
            library.change(folder, remove)?
        }
        library.scan(rebuild, |done, total| {
            use tauri::Emitter;
            let _ = window.emit("scan-progress", (done, total));
        })
    })
    .await
}
#[tauri::command]
async fn thumbnail(
    state: tauri::State<'_, Shared>,
    key: String,
) -> Result<tauri::ipc::Response, String> {
    let shared = state.inner().clone();
    work(move || {
        let library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
        let bytes = library
            .read_thumb(&key)
            .ok_or_else(|| anyhow::anyhow!("缩略图不可用"))?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
}

#[tauri::command]
async fn open_track(state: tauri::State<'_, Shared>, path: PathBuf) -> Result<Track, String> {
    let shared = state.inner().clone();
    work(move || {
        let validated = {
            let library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
            library.check(&path)?;
            library.validated_cover(&path)
        };
        let opened = tags::read_editor(&path, validated.as_deref())?;
        let mut library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
        library.finish_open(&path, opened)
    })
    .await
}
#[tauri::command]
async fn allow_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, Shared>,
    path: PathBuf,
) -> Result<(), String> {
    use tauri::Manager;
    let shared = state.inner().clone();
    work(move || {
        shared
            .lock()
            .map_err(|_| anyhow::anyhow!("曲库忙"))?
            .check(&path)?;
        app.asset_protocol_scope().allow_file(path)?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn artist_photo(
    state: tauri::State<'_, Shared>,
    path: PathBuf,
    stamp: String,
    index: usize,
    small: bool,
) -> Result<tauri::ipc::Response, String> {
    let shared = state.inner().clone();
    work(move || {
        let hint = {
            let library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
            library.check(&path)?;
            if small {
                library.portrait_hint(&path, &stamp, index)
            } else {
                None
            }
        };
        Ok(tauri::ipc::Response::new(tags::portraits::read(
            &path, &stamp, index, small, hint,
        )?))
    })
    .await
}
#[tauri::command]
async fn save(
    state: tauri::State<'_, Shared>,
    path: PathBuf,
    stamp: String,
    patch: Fields,
    cover: Option<String>,
    photos: Option<Vec<tags::portraits::PortraitEdit>>,
) -> Result<SaveOutcome, String> {
    let shared = state.inner().clone();
    work(move || {
        let mut library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
        library.check(&path)?;
        let journal = library.journal()?;
        journal.check_folder(&library.roots()?)?;
        let saved = journal.save(&path, &stamp, |tmp| {
            tags::edit_with_photos(
                tmp,
                &patch,
                cover.as_deref(),
                photos.as_deref().unwrap_or_default(),
            )
        })?;
        Ok(library.record_save(&path, &stamp, saved, cover.is_some()))
    })
    .await
}

#[tauri::command]
async fn backup_status(
    state: tauri::State<'_, Shared>,
    path: Option<PathBuf>,
    action: String,
) -> Result<backups::Status, String> {
    let shared = state.inner().clone();
    work(move || {
        let folder = if action == "choose" {
            rfd::FileDialog::new().pick_folder()
        } else {
            None
        };
        let library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
        let mut journal = library.journal()?;
        if folder.is_some() || action == "default" {
            let roots = library.roots()?;
            journal.configure(library.home()?, folder, &roots)?;
        }
        journal.status(path.as_deref())
    })
    .await
}

#[tauri::command]
async fn restore_backup(
    state: tauri::State<'_, Shared>,
    path: PathBuf,
    stamp: String,
    backup: PathBuf,
) -> Result<SaveOutcome, String> {
    let shared = state.inner().clone();
    work(move || {
        let mut library = shared.lock().map_err(|_| anyhow::anyhow!("曲库忙"))?;
        library.check(&path)?;
        let journal = library.journal()?;
        journal.check_folder(&library.roots()?)?;
        let restored = journal.restore(&path, &stamp, &backup)?;
        Ok(library.record_save(&path, &stamp, restored, true))
    })
    .await
}
#[tauri::command]
async fn artist_images(query: String, source: String) -> Result<Vec<online::ArtistImage>, String> {
    work(move || online::artist_images(&query, &source)).await
}
#[tauri::command]
async fn search(query: String, source: String) -> Result<Vec<online::Candidate>, String> {
    work(move || online::search(&query, &source)).await
}
#[tauri::command]
async fn fetch_lyrics(
    id: String,
    source: String,
    context: Option<std::collections::BTreeMap<String, String>>,
) -> Result<String, String> {
    work(move || catalogs::lyrics_with_context(&id, &source, context.as_ref())).await
}
#[tauri::command]
async fn fetch_cover(url: String) -> Result<String, String> {
    work(move || online::cover(&url)).await
}
#[tauri::command]
async fn enrich_candidate(
    candidate: online::Candidate,
    source: String,
) -> Result<enrichment::EnrichedCandidate, String> {
    work(move || Ok(enrichment::enrich(&candidate, &source))).await
}
#[tauri::command]
async fn parse_lyrics(value: String) -> Result<lyrics::Document, String> {
    work(move || lyrics::parse(&value)).await
}
#[tauri::command]
async fn render_lyrics(
    lines: Vec<lyrics::Line>,
    target: String,
    metadata: Option<Vec<(String, String)>>,
) -> Result<String, String> {
    work(move || match metadata {
        Some(tags) => lyrics::render_with_metadata(&lines, &target, &tags),
        None => lyrics::render(&lines, &target),
    })
    .await
}
#[tauri::command]
async fn import_file(image: bool) -> Result<Option<String>, String> {
    work(move || {
        let dialog = rfd::FileDialog::new();
        let file = if image {
            dialog.add_filter("封面", &["jpg", "jpeg", "png", "webp"])
        } else {
            dialog.add_filter(
                "歌词",
                &[
                    "lrc", "txt", "ttml", "srt", "spl", "lys", "vtt", "yrc", "qrc",
                ],
            )
        };
        let Some(p) = file.pick_file() else {
            return Ok(None);
        };
        ensure!(p.metadata()?.len() <= 16 * 1024 * 1024, "文件超过 16 MB");
        Ok(Some(if image {
            tags::artwork(&fs::read(p)?)?
        } else {
            fs::read_to_string(p)?.trim_start_matches('\u{feff}').into()
        }))
    })
    .await
}
#[tauri::command]
async fn export_file(value: String, image: bool, format: Option<String>) -> Result<bool, String> {
    work(move || {
        let (name, bytes) = if image {
            let (prefix, data) = value
                .split_once(',')
                .ok_or_else(|| anyhow::anyhow!("无封面"))?;
            let ext = if prefix.contains("png") {
                "png"
            } else if prefix.contains("webp") {
                "webp"
            } else {
                "jpg"
            };
            (format!("cover.{ext}"), STANDARD.decode(data)?)
        } else {
            let ext =
                lyrics::extension(format.as_deref().unwrap_or_else(|| lyrics::detect(&value)));
            (format!("lyrics.{ext}"), value.into_bytes())
        };
        let ext = name.rsplit_once('.').unwrap().1;
        let Some(p) = rfd::FileDialog::new()
            .add_filter(ext, &[ext])
            .set_file_name(&name)
            .save_file()
        else {
            return Ok(false);
        };
        ensure!(
            p.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)),
            "请使用图片或歌词文件扩展名"
        );
        fs::write(p, bytes)?;
        Ok(true)
    })
    .await
}
#[tauri::command]
async fn check_update() -> Result<updates::Update, String> {
    work(updates::check).await
}

#[tauri::command]
fn open_release(tag: Option<String>, download: bool) -> Result<(), String> {
    updates::open(tag.as_deref(), download).map_err(|e| e.to_string())
}

#[tauri::command]
async fn batch_request(
    state: tauri::State<'_, Shared>,
    service: tauri::State<'_, batch::Service>,
    request: batch::Request,
) -> Result<batch::Reply, String> {
    let library = state.inner().clone();
    let service = service.inner().clone();
    work(move || service.handle(library, request)).await
}

fn main() {
    tauri::Builder::default()
        .manage(Arc::new(Mutex::new(
            Library::new().expect("曲库初始化失败"),
        )))
        .manage(batch::Service::default())
        .manage(Arc::new(AtomicUsize::new(0)))
        .invoke_handler(tauri::generate_handler![
            analyze_gain,
            cancel_gain,
            batch_request,
            check_update,
            open_release,
            scan,
            open_track,
            thumbnail,
            artist_photo,
            artist_images,
            allow_preview,
            save,
            backup_status,
            restore_backup,
            search,
            fetch_cover,
            enrich_candidate,
            fetch_lyrics,
            parse_lyrics,
            render_lyrics,
            import_file,
            export_file
        ])
        .run(tauri::generate_context!())
        .expect("无法打开 Discarium");
}
