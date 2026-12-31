mod backups {
    include!("../src-tauri/src/backups.rs");
    mod regression {
        include!("backups.rs");
    }
    pub use regression::failures;
}
#[path = "../src-tauri/src/catalogs/mod.rs"]
mod catalogs;
#[path = "../src-tauri/src/codecs.rs"]
mod codecs;
#[path = "../src-tauri/src/enrichment.rs"]
mod enrichment;
#[path = "../src-tauri/src/library.rs"]
mod library;
#[path = "../src-tauri/src/lyrics.rs"]
mod lyrics;
#[path = "../src-tauri/src/online.rs"]
mod online;
#[path = "../src-tauri/src/owned.rs"]
mod owned;
#[path = "../src-tauri/src/tags/mod.rs"]
mod tags;
use std::{fs, process::Command};
#[test]
#[ignore = "requires FFmpeg and DISCARIUM_TEST_DIR"]
fn roundtrip() -> anyhow::Result<()> {
    let defaults = library::Library::new()?;
    assert!(defaults.cache.ends_with("Discarium/cache"));
    let root = std::path::PathBuf::from(
        std::env::var("DISCARIUM_TEST_DIR")
            .expect("set DISCARIUM_TEST_DIR to a fresh temporary path"),
    );
    fs::create_dir(&root)?;
    let app = root.join("app");
    fs::create_dir(&app)?;
    let music = root.join("music");
    let songs = music.join("音乐");
    fs::create_dir_all(&songs)?;
    let mut lib = library::Library::with_paths(
        app.join("settings.json"),
        root.join("cache"),
        library::DEFAULT_MAX_BYTES,
    );
    fs::write(&lib.config, "[]")?;
    lib.change(Some(songs.clone()), None)?;
    let formats = [
        "mp3", "flac", "m4a", "ogg", "opus", "wav", "aif", "aiff", "wv",
    ];
    for ext in formats {
        let p = songs.join(format!("静音.{ext}"));
        assert!(
            Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc",
                    "-t",
                    "1",
                    "-metadata",
                    "title=旧标题"
                ])
                .args(if ext == "aif" {
                    &["-f", "aiff"][..]
                } else {
                    &[]
                })
                .arg(&p)
                .status()?
                .success()
        );
        let original = fs::read(&p)?;
        let track = tags::read(&p, false)?;
        let patch = tags::Fields::from([
            ("title".into(), "测试曲目".into()),
            ("artist".into(), "甲\n乙".into()),
            ("lyrics".into(), "[00:00]测试\n[00:01]合成".into()),
            ("track".into(), "2".into()),
        ]);
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbImage::new(16, 16).write_to(&mut png, image::ImageFormat::Png)?;
        let cover = tags::artwork(png.get_ref())?;
        println!("{ext}");
        let journal = lib.journal()?;
        let updated = journal.replace(&p, &track.stamp, |tmp| {
            tags::edit(tmp, &patch, Some(&cover))
        })?;
        assert_eq!(updated.fields["title"], "测试曲目");
        assert_eq!(
            fs::read(journal.status(Some(&p))?.current.unwrap().copy.path)?,
            original
        );
        assert!(
            journal
                .replace(&p, &track.stamp, |tmp| tags::edit(tmp, &patch, None))
                .is_err()
        );
        let changed = fs::read(&p)?;
        let cleared = journal.replace(&p, &updated.stamp, |tmp| {
            tags::edit(
                tmp,
                &tags::Fields::from([("lyrics".into(), String::new())]),
                Some(""),
            )
        })?;
        assert!(!cleared.embedded && cleared.cover.is_empty());
        assert_eq!(cleared.fields["artist"], "甲\n乙");
        {
            use lofty::prelude::*;
            let file = lofty::read_from_path(&p)?;
            let tag = file.primary_tag().unwrap();
            assert_eq!(
                tag.get_strings(ItemKey::TrackArtist).collect::<Vec<_>>(),
                ["甲", "乙"]
            );
        }
        let status = journal.status(Some(&p))?;
        assert_eq!(status.pending, 0);
        let previous = status.current.unwrap().copy.path;
        let restored = journal.restore(&p, &cleared.stamp, &previous)?;
        assert_eq!(fs::read(&p)?, changed);
        assert_eq!(restored.stamp, tags::stamp(&p)?);
        assert!(!previous.exists());
        let saved = journal.save(&p, &restored.stamp, |tmp| {
            tags::edit(
                tmp,
                &tags::Fields::from([("artist".into(), "30年前，50年后".into())]),
                None,
            )
        })?;
        assert_eq!(saved.stamp, tags::stamp(&p)?);
        assert_eq!(tags::read(&p, false)?.fields["artist"], "30年前，50年后");
        assert_eq!(journal.status(None)?.pending, 0);
        assert_eq!(
            fs::read_dir(status.folder)?.count(),
            fs::read_dir(&songs)?.count()
        );
    }
    for name in [
        "cover.jpg",
        "video.mp4",
        "notes.lrc",
        "other.MP3",
        ".discarium-copy.flac",
    ] {
        fs::write(songs.join(name), "unrelated file")?;
    }
    lib.change(Some(music.clone()), None)?;
    let mixed = lib.scan(true, |_, _| {})?;
    assert!(mixed.warnings.is_empty(), "{:?}", mixed.warnings);
    assert_eq!(mixed.tracks.len(), formats.len());
    fs::write(songs.join("broken.flac"), b"fLaC\x00\x00\x00\x22")?;
    let broken = lib.scan(false, |_, _| {})?;
    assert_eq!(broken.warnings.len(), 1);
    assert!(broken.warnings[0].contains("broken.flac"));
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), formats.len());
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), formats.len());
    lib.check(&songs.join("静音.mp3"))?;
    lib.change(None, Some(music.clone()))?;
    lib.change(None, Some(songs.clone()))?;
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), 0);
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(lib.cache.join("index-v2.json"))?)?;
    assert_eq!(index["entries"].as_array().map(Vec::len), Some(0));
    assert!(songs.join("静音.mp3").exists());
    backups::failures(&root, &songs.join("静音.flac"))?;
    Ok(())
}
#[test]
#[ignore = "requires live artist search and image services"]
fn live_artist_images() -> anyhow::Result<()> {
    for source in ["网易云音乐", "QQ 音乐"] {
        let rows = online::artist_images("Adele", source)?;
        let row = rows
            .iter()
            .find(|r| r.name == "Adele")
            .expect("matching artist");
        let image = online::cover(&row.image)?;
        assert!(!tags::thumbnail_from_data_url(&image)?.is_empty());
        println!("{source}: {} images", rows.len());
    }
    Ok(())
}

#[test]
#[ignore = "network"]
fn metadata_search() {
    assert!(online::cover("https://example.org/not-an-image").is_err());
    for source in ["网易云音乐", "Apple Music · 香港", "Apple Music · 美国"] {
        let results = online::search("Mozart", source);
        println!("{source} {:?}", results.as_ref().map(Vec::len));
        assert!(!results.unwrap().is_empty());
    }
}

#[test]
fn lyric_response() {
    use serde_json::json;
    let text = "[00:01.25]测试行\n";
    assert_eq!(
        online::extract_lyrics(&json!({"code":200,"lrc":{"lyric":text}})).unwrap(),
        text
    );
    let bilingual = online::extract_lyrics(&json!({
        "code":200,
        "lrc":{"lyric":"[00:00.50]A\n[00:01.25]B"},
        "tlyric":{"lyric":"[00:01.250]乙\n[00:02.00]丙"},
        "romalrc":{"lyric":"[00:01.30]yi"}
    }))
    .unwrap();
    let doc = lyrics::parse(&bilingual).unwrap();
    assert!(doc.lines[0].translation.is_empty());
    assert_eq!(doc.lines[1].translation, "乙");
    assert_eq!(
        lyrics::render(&doc.lines, "LRC").unwrap(),
        "[00:00.500]A\n[00:01.250]B\n[00:01.250]乙\n[00:01.250]yi"
    );
    assert_eq!(
        online::extract_lyrics(&json!({
            "code":200, "lrc":{"lyric":text}, "tlyric":{"lyric":"[00:04]甲"}
        })).unwrap(),
        text
    );
    for invalid in [
        json!({"code":200,"nolyric":true}),
        json!({"code":200,"lrc":{"lyric":" "}}),
        json!({"code":403}),
    ] {
        assert!(online::extract_lyrics(&invalid).is_err());
    }
}

#[test]
fn catalog_formats() -> anyhow::Result<()> {
    use serde_json::json;
    let k = catalogs::parse_search(
        r#"{'abslist':[{'MUSICRID':'MUSIC_99','SONGNAME':'Test','DURATION':'65','web_albumpic_short':'120/ab/c.jpg'}]}"#,
        "酷我音乐",
    )?;
    assert_eq!(k[0].id.as_deref(), Some("99"));
    assert_eq!(k[0].seconds, 65);
    assert_eq!(
        k[0].image,
        "https://img1.kuwo.cn/star/albumcover/500/ab/c.jpg"
    );
    let rows = json!({"data":{"lrclist":[{"time":"59.999","lineLyric":"测试"},{"time":-2,"lineLyric":"无效"}]}});
    assert_eq!(catalogs::parse_lyrics(&rows, "酷我音乐")?, "[01:00.00]测试");
    assert_eq!(
        catalogs::parse_lyrics(&json!({"syncedLyrics":"","plainLyrics":"测试"}), "LRCLIB")?,
        "测试"
    );
    assert!(catalogs::parse_lyrics(&json!({}), "LRCLIB").is_err());
    let mb = catalogs::parse_search(
        r#"{"recordings":[{"title":"A","length":5200,"artist-credit":[{"name":"B"}]}]}"#,
        "MusicBrainz",
    )?;
    assert_eq!(mb[0].fields["artist"], "B");
    assert_eq!(mb[0].seconds, 5);
    Ok(())
}

#[test]
#[ignore = "requires network access to public catalog metadata"]
fn provider_search() {
    std::thread::scope(|scope| {
        let handles: Vec<_> = [
            "AMLL",
            "QQ音乐",
            "酷狗音乐",
            "网易云音乐",
            "LRCLIB",
            "LunaBeat",
            "Unison",
            "汽水音乐",
            "酷我音乐",
            "Apple Music / lrc.red",
            "PetitLyrics",
        ]
        .into_iter()
        .map(|source| {
            scope.spawn(move || {
                let query = match source {
                    "汽水音乐" | "酷狗音乐" | "QQ音乐" | "酷我音乐" | "网易云音乐" => {
                        "晴天"
                    }
                    "PetitLyrics" => "アイドル",
                    _ => "Love",
                };
                let results = online::search(query, source);
                println!("{source}: {:?}", results.as_ref().map(Vec::len));
                results.is_ok_and(|songs| !songs.is_empty() && songs.iter().all(|c| c.id.is_some()))
            })
        })
        .collect();
        let success = handles
            .into_iter()
            .map(|job| job.join().unwrap())
            .filter(|v| *v)
            .count();
        assert_eq!(success, 11);
    });
}

#[test]
fn provider_formats() -> anyhow::Result<()> {
    use catalogs::providers::{parse, petit_search, ttml};
    use serde_json::json;
    let qq = json!({"req_1":{"code":0,"data":{"body":{"song":{"list":[{"mid":"00Ab","album":{"mid":"Album1"},"title":"Demo","singer":[{"name":"A"},{"name":"B"}]}]}}}}});
    let song = &parse(&qq, "QQ音乐")?[0];
    assert_eq!(song.id.as_deref(), Some("00Ab"));
    assert!(song.image.ends_with("M000Album1.jpg"));
    let kg = json!({"data":{"lists":[{"FileHash":"123","SongName":"Demo","Image":"http://imge.kugou.com/stdmusic/{size}/a.jpg"}]}});
    assert_eq!(
        parse(&kg, "酷狗音乐")?[0].image,
        "https://imge.kugou.com/stdmusic/480/a.jpg"
    );
    let red = json!({"hits":[{"isrc":"A","title":"Demo","cover":"https://lrc.red/s/A.webp"},{"isrc":"B","title":"Demo","cover":"https://lrc.red.example.org/s/B.webp"}]});
    let images = parse(&red, "Apple Music / lrc.red")?;
    assert_eq!(images[0].image, "https://lrc.red/s/A.webp");
    assert!(images[1].image.is_empty());
    assert_eq!(song.fields["artist"], "A / B");
    assert!(parse(&json!({"req_1":{"code":2001}}), "QQ音乐").is_err());
    let raw = "<songs><song><title>A &amp; B</title><lyricsId>123</lyricsId><duration>42000</duration></song></songs>";
    let song = &petit_search(raw)?[0];
    assert_eq!(song.seconds, 42);
    assert_eq!(song.fields["title"], "A & B");
    assert!(ttml("<html>error</html>".into()).is_err());
    assert!(catalogs::lyrics("../x", "AMLL").is_err());
    assert!(catalogs::lyrics("../x", "Apple Music / lrc.red").is_err());
    Ok(())
}

#[test]
fn qq_variants() -> anyhow::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use catalogs::providers::qq::parse_lrc_response;
    use catalogs::providers::parse;
    use serde_json::json;
    assert!(parse_lrc_response(&json!({"code": 0, "lyric": ""})).is_err());
    let qrc = catalogs::providers::qq::parse_qrc_xml(
        r#"<result><contentts type="1"><![CDATA[[00:03]甲]]></contentts>
        <content type="1"><![CDATA[[3000,1000]A(3000,1000)]]></content>
        <contentroma type="1"><![CDATA[[00:03]a]]></contentroma></result>"#,
    )?;
    let qrc_doc = lyrics::parse(&qrc)?;
    assert_eq!(qrc_doc.lines[0].translation, "甲");
    assert_eq!(qrc_doc.lines[0].roman, "a");
    let raw = parse_lrc_response(&json!({
        "lyric": STANDARD.encode("[00:03.01]A"),
        "trans": STANDARD.encode("[00:03.00]甲"),
        "roma": STANDARD.encode("[00:03.03]a")
    }))?;
    assert_eq!(
        lyrics::render(&lyrics::parse(&raw)?.lines, "LRC")?,
        "[00:03.010]A\n[00:03.010]甲\n[00:03.010]a"
    );
    let row = json!({"songname":"<em>A</em>","songmid":"A1","albumname":"LP","grp":[{"id":9,"name":"B"},{"mid":"A1","name":"A"}]});
    let suggestion =
        json!({"data":{"song":{"itemlist":[{"mid":"A1","name":"Song","singer":"Solo"}]}}});
    assert_eq!(parse(&suggestion, "QQ音乐")?[0].fields["artist"], "Solo");
    for root in [
        json!({"data":{"song":{"list":[row]}}}),
        json!({"music.search.SearchCgiService.DoSearchForQQMusicMobile":{"code":0,"data":{"body":{"item_song":[row]}}}}),
    ] {
        let songs = parse(&root, "QQ音乐")?;
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].fields["title"], "A");
        assert_eq!(songs[0].fields["album"], "LP");
        assert_eq!(songs[1].id.as_deref(), Some("9"));
    }
    Ok(())
}

#[test]
#[ignore = "requires QQ Music metadata service"]
fn qq_live_search() -> anyhow::Result<()> {
    let songs = online::search("晴天 周杰伦", "QQ音乐")?;
    println!("{} matches", songs.len());
    assert!(
        songs
            .iter()
            .any(|s| s.fields["title"].contains("晴天") && s.fields["artist"].contains("周杰伦"))
    );
    Ok(())
}

#[test]
#[ignore = "requires live metadata and artwork services"]
fn provider_artwork() {
    std::thread::scope(|scope| {
        for source in [
            "QQ音乐",
            "酷狗音乐",
            "酷我音乐",
            "汽水音乐",
            "Apple Music / lrc.red",
        ] {
            scope.spawn(move || {
                let songs =
                    online::search("Hello", source).unwrap_or_else(|e| panic!("{source}: {e}"));
                let images: Vec<_> = songs.iter().filter(|c| !c.image.is_empty()).collect();
                println!("{source}: {} of {} with artwork", images.len(), songs.len());
                assert!(
                    images
                        .iter()
                        .take(3)
                        .any(|c| online::cover(&c.image).is_ok()),
                    "{source}"
                );
            });
        }
    });
}

#[path = "../src-tauri/src/updates.rs"]
mod updates;

#[test]
fn release_detection() -> anyhow::Result<()> {
    use updates::{Update, inspect, release_url};
    let releases = "https://github.com/GaBoron/Discarium/releases";
    let skip = |_: &str| panic!("unexpected asset request");
    assert_eq!(inspect(releases, "0.1.0", skip)?, Update::Unpublished);
    for tag in ["0.1.0", "v0.0.9"] {
        assert_eq!(
            inspect(&format!("{releases}/tag/{tag}"), "0.1.0", skip)?,
            Update::Current
        );
    }
    for tag in ["v0.10.0", "0.10.0"] {
        for asset in [true, false] {
            let result = inspect(&format!("{releases}/tag/{tag}"), "0.9.9", |url| {
                assert_eq!(
                    url,
                    format!("{releases}/download/{tag}/Discarium-0.10.0.exe")
                );
                Ok(asset)
            })?;
            assert_eq!(
                result,
                Update::Available {
                    tag: tag.into(),
                    asset
                }
            );
        }
    }
    assert!(inspect("https://example.org/tag/v1.0.0", "0.1.0", skip).is_err());
    for tag in ["v1.2", "v1.2.3-beta", "1.0.0/../x", "1.0.0?url=x"] {
        assert!(release_url(Some(tag), true).is_err());
    }
    assert!(release_url(None, true).is_err());
    Ok(())
}

#[test]
#[ignore = "requires public GitHub release access"]
fn github_release_check() -> anyhow::Result<()> {
    println!("{:?}", updates::check()?);
    Ok(())
}

fn write_synthetic_wav(
    path: &std::path::Path,
    title: &str,
    artist: &str,
    cover: Option<&[u8]>,
) -> anyhow::Result<()> {
    use lofty::{
        config::WriteOptions,
        picture::{Picture, PictureType},
        prelude::*,
        tag::{Tag, TagType},
    };
    // Minimal valid 16-bit mono 44.1 kHz PCM WAV (46 bytes).
    let mut wav = Vec::with_capacity(46);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&38u32.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&44100u32.to_le_bytes()); // sample rate
    wav.extend_from_slice(&88200u32.to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&2u32.to_le_bytes());
    wav.extend_from_slice(&[0u8, 0u8]);
    fs::write(path, &wav)?;

    let mut tag = Tag::new(TagType::Id3v2);
    tag.insert_text(ItemKey::TrackTitle, title.into());
    tag.insert_text(ItemKey::TrackArtist, artist.into());
    if let Some(bytes) = cover {
        let mut pic = Picture::unchecked(bytes.to_vec())
            .pic_type(PictureType::CoverFront)
            .build();
        pic.set_pic_type(PictureType::CoverFront);
        tag.push_picture(pic);
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

#[test]
fn local_recording_evidence_is_read_only() -> anyhow::Result<()> {
    use lofty::{config::WriteOptions, prelude::*};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("recording.wav");
    write_synthetic_wav(&path, "Sample", "Example", None)?;
    let mut audio = lofty::read_from_path(&path)?;
    let tag = audio.primary_tag_mut().unwrap();
    assert!(tag.insert_text(ItemKey::Isrc, "USABC2400001".into()));
    tag.save_to_path(&path, WriteOptions::default())?;
    let track = tags::read(&path, false)?;
    assert_eq!(track.external_ids["isrc"], "USABC2400001");
    assert!(!track.fields.contains_key("isrc"));
    Ok(())
}

fn make_cover_png(seed: u8) -> anyhow::Result<Vec<u8>> {
    let mut img = image::RgbImage::new(64, 64);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = image::Rgb([
            seed.wrapping_mul(17).wrapping_add((x as u8).wrapping_mul(3)),
            seed.wrapping_mul(31).wrapping_add((y as u8).wrapping_mul(5)),
            ((x ^ y) as u8).wrapping_add(seed.wrapping_mul(7)),
        ]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

#[test]
#[ignore = "creates 10,000 local WAV fixtures for large-library validation"]
fn large_library_snapshot() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;
    let sample = dir.path().join("source.wav");
    write_synthetic_wav(&sample, "Song", "Artist", Some(&make_cover_png(1)?))?;
    let wav = fs::read(sample)?;
    for i in 0..10_000 {
        fs::write(songs.join(format!("{i}.wav")), &wav)?;
    }
    let mut lib = library::Library::with_paths(
        dir.path().join("folders.json"),
        dir.path().join("cache"),
        library::DEFAULT_MAX_BYTES,
    );
    fs::write(dir.path().join("folders.json"), "[]")?;
    lib.change(Some(songs), None)?;
    for rebuild in [true, false] {
        lib.reset_stats();
        let start = std::time::Instant::now();
        let snapshot = lib.scan(rebuild, |_, _| {})?;
        let elapsed = start.elapsed();
        let payload = serde_json::to_string(&snapshot)?;
        eprintln!("rebuild={rebuild}, scan={elapsed:?}, JSON={} bytes", payload.len());
        assert_eq!(snapshot.tracks.len(), 10_000);
        assert_eq!(lib.stats.cache_hits, if rebuild { 0 } else { 10_000 });
        assert!(!payload.contains("data:image/"));
        let key = snapshot.tracks[0].thumb_key.as_deref().unwrap();
        assert!(snapshot.tracks.iter().all(|t| t.thumb_key.as_deref() == Some(key)));
        assert!(lib.read_thumb(key).is_some());
    }
    Ok(())
}

#[test]
fn library_cache_budget_and_eviction() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;

    let count = 24usize;
    for i in 0..count {
        let png = make_cover_png(i as u8)?;
        write_synthetic_wav(
            &songs.join(format!("track-{i:02}.wav")),
            &format!("Song {i:02}"),
            "Artist",
            Some(&png),
        )?;
    }

    let config = dir.path().join("folders.json");
    let cache = dir.path().join("cache");
    let mut lib = library::Library::with_paths(config.clone(), cache.clone(), 16 * 1024 * 1024);
    fs::write(&config, "[]")?;
    lib.change(Some(songs.clone()), None)?;

    // Measure full cache size (index + all 24 distinct thumbnails).
    let snap = lib.scan(true, |_, _| {})?;
    assert_eq!(snap.tracks.len(), count);
    let total_full = snap.bytes;
    let index_only = fs::metadata(cache.join("index-v2.json"))?.len();
    assert!(total_full > index_only);

    // 1. Slightly above limit: nothing evicted.
    lib.max_bytes = total_full + 512;
    lib.reset_stats();
    let s1 = lib.scan(true, |_, _| {})?;
    assert_eq!(lib.stats.thumbs_evicted, 0);
    assert_eq!(lib.stats.metadata_evicted, 0);
    assert!(s1.bytes <= lib.max_bytes);

    // 2. Exact limit: nothing evicted.
    lib.max_bytes = total_full;
    lib.reset_stats();
    let s2 = lib.scan(true, |_, _| {})?;
    assert_eq!(lib.stats.thumbs_evicted, 0);
    assert_eq!(lib.stats.metadata_evicted, 0);
    assert!(s2.bytes <= lib.max_bytes);

    // 3. Slightly below total (1 byte under): evicts only 1 thumbnail, keeps ALL metadata!
    lib.max_bytes = total_full - 1;
    lib.reset_stats();
    let s3 = lib.scan(true, |_, _| {})?;
    assert_eq!(lib.stats.thumbs_evicted, 1);
    assert_eq!(s3.tracks.iter().filter(|t| t.thumb_key.is_none()).count(), 1);
    assert_eq!(lib.stats.metadata_evicted, 0);
    assert!(s3.bytes <= lib.max_bytes);
    // Next startup sees all 24 cached (0 re-parsed), 23 Ready + 1 Pending (NOT None!).
    let mut reopened = library::Library::with_paths(config.clone(), cache.clone(), total_full - 1);
    let s3_reopen = reopened.scan(false, |_, _| {})?;
    assert_eq!(reopened.stats.parsed_tracks, 0);
    assert_eq!(reopened.stats.cache_hits, count);
    assert_eq!(
        s3_reopen
            .tracks
            .iter()
            .filter(|t| t.cover_state == tags::CoverState::Pending)
            .count(),
        1
    );
    assert_eq!(
        s3_reopen
            .tracks
            .iter()
            .filter(|t| t.cover_state == tags::CoverState::None)
            .count(),
        0
    );

    // 3b. Opening a Pending track on demand recovers its thumbnail when budget permits.
    let pending_path = std::path::PathBuf::from(
        &s3_reopen
            .tracks
            .iter()
            .find(|t| t.cover_state == tags::CoverState::Pending)
            .unwrap()
            .path,
    );
    reopened.max_bytes = total_full + 4096;
    reopened.reset_stats();
    let opened = tags::read(&pending_path, false)?;
    reopened.maybe_recover_pending(&pending_path, &opened);
    assert_eq!(reopened.stats.thumbs_built, 1);
    assert_eq!(reopened.stats.delta_appends, 1);

    // 3c. Re-evict under tight budget, then delete another track to free space -> same scan(false)
    //     recovers the Pending track without full rebuild.
    lib.max_bytes = total_full - 1;
    let _ = lib.scan(true, |_, _| {})?;
    let mut del_lib = library::Library::with_paths(config.clone(), cache.clone(), total_full - 1);
    let s_tight = del_lib.scan(false, |_, _| {})?;
    let ready_to_delete = s_tight
        .tracks
        .iter()
        .find(|t| t.cover_state == tags::CoverState::Ready)
        .unwrap()
        .path
        .clone();
    fs::remove_file(&ready_to_delete)?;
    del_lib.reset_stats();
    let s_after_del = del_lib.scan(false, |_, _| {})?;
    assert_eq!(s_after_del.tracks.len(), count - 1);
    assert_eq!(del_lib.stats.parsed_tracks, 0);
    assert_eq!(del_lib.stats.thumbs_built, 1);
    assert_eq!(
        s_after_del
            .tracks
            .iter()
            .filter(|t| t.cover_state == tags::CoverState::Ready)
            .count(),
        count - 1
    );
    // Restore the deleted track with a distinct cover seed so all `count` thumbnails remain unique.
    let restore_png = make_cover_png(count as u8)?;
    write_synthetic_wav(
        std::path::Path::new(&ready_to_delete),
        "Song Restored",
        "Artist",
        Some(&restore_png),
    )?;

    // 4. Slightly below metadata-only size: evicts thumbs first, then ONLY 1 metadata entry (not half!).
    lib.max_bytes = index_only - 1;
    lib.reset_stats();
    let s4 = lib.scan(true, |_, _| {})?;
    assert!(s4.bytes <= lib.max_bytes);
    assert_eq!(lib.stats.thumbs_evicted, count);
    assert!(
        lib.stats.metadata_evicted <= 2,
        "expected granular eviction, got {}",
        lib.stats.metadata_evicted
    );
    let persisted: serde_json::Value =
        serde_json::from_slice(&fs::read(cache.join("index-v2.json"))?)?;
    assert!(persisted["entries"].as_array().unwrap().len() >= count - 2);

    // 5. Restored budget + rebuild restores all thumbnails cleanly.
    lib.max_bytes = total_full + 4096;
    lib.reset_stats();
    let s5 = lib.scan(true, |_, _| {})?;
    assert_eq!(lib.stats.thumbs_evicted, 0);
    assert_eq!(lib.stats.metadata_evicted, 0);
    assert_eq!(
        s5.tracks
            .iter()
            .filter(|t| t.cover_state == tags::CoverState::Ready)
            .count(),
        count
    );
    Ok(())
}

#[test]
fn library_metadata_budget_counts_escaped_bytes_and_the_last_row() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;
    write_synthetic_wav(&songs.join("one.wav"), "曲名 \"A\" \\ B", "Artist", None)?;
    let cache = dir.path().join("cache");
    let mut lib = library::Library::with_paths(
        dir.path().join("folders.json"),
        cache.clone(),
        library::DEFAULT_MAX_BYTES,
    );
    fs::write(&lib.config, serde_json::to_vec(&[songs])?)?;
    let full = lib.scan(true, |_, _| {})?;
    assert_eq!(full.tracks.len(), 1);
    lib.max_bytes = full.bytes - 1;
    lib.reset_stats();
    let limited = lib.scan(false, |_, _| {})?;
    assert_eq!(limited.tracks.len(), 1);
    assert_eq!(lib.stats.metadata_evicted, 1);
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(cache.join("index-v2.json"))?)?;
    assert_eq!(index["entries"], serde_json::json!([]));
    lib.max_bytes = full.bytes;
    lib.reset_stats();
    assert_eq!(lib.scan(true, |_, _| {})?.bytes, full.bytes);
    assert_eq!(lib.stats.metadata_evicted, 0);
    Ok(())
}

#[test]
fn editor_open_reloads_external_changes_without_accepting_stale_writes() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;
    let path = songs.join("track.wav");
    let config = dir.path().join("folders.json");
    fs::write(&config, "[]")?;
    let mut lib = library::Library::with_paths(config, dir.path().join("cache"), library::DEFAULT_MAX_BYTES);
    lib.change(Some(songs), None)?;
    let cover = make_cover_png(5)?;
    write_synthetic_wav(&path, "Old", "Artist", Some(&cover))?;
    let old = lib.scan(false, |_, _| {})?.tracks.remove(0);
    let validated = lib.validated_cover(&path);
    assert_eq!(validated.as_ref(), Some(&old.stamp));
    let opened = tags::read_editor(&path, validated.as_deref())?;
    let opened = lib.finish_open(&path, opened)?;
    assert_eq!(opened.cover, tags::artwork(&cover)?);
    assert_eq!(opened.thumb_key, old.thumb_key);
    assert_eq!(lib.stats.delta_appends, 0);

    write_synthetic_wav(&path, "External version", "Guest", None)?;
    assert!(lib.finish_open(&path, opened).is_err());
    let current = tags::read_editor(&path, validated.as_deref())?;
    let current = lib.finish_open(&path, current)?;
    assert!(current.thumb_key.is_none());
    assert_eq!(current.fields["title"], "External version");
    assert!(lib.validated_cover(&path).is_none());
    assert_eq!(lib.stats.delta_appends, 1);
    let journal = lib.journal()?;
    assert!(journal.save(&path, &old.stamp, |_| panic!("stale write")).is_err());
    let saved = journal.save(&path, &current.stamp, |tmp| {
        tags::edit(tmp, &tags::Fields::from([("title".into(), "Edited".into())]), None)
    })?;
    assert_eq!(saved.fields["title"], "Edited");
    assert_eq!(saved.fields["artist"], "Guest");
    Ok(())
}

#[test]
fn library_incremental_writes_and_cover_states() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;

    let valid_png = make_cover_png(1)?;
    let p_ok = songs.join("valid.wav");
    let p_none = songs.join("nocover.wav");
    let p_bad = songs.join("unreadable_cover.wav");
    write_synthetic_wav(&p_ok, "Valid", "Artist A", Some(&valid_png))?;
    write_synthetic_wav(&p_none, "NoCover", "Artist B", None)?;
    write_synthetic_wav(&p_bad, "BadCover", "Artist C", Some(b"not-a-valid-image-bytes"))?;

    let config = dir.path().join("folders.json");
    let cache = dir.path().join("cache");
    let legacy_dir = dir.path().join("legacy_exe_dir").join("cache");
    fs::create_dir_all(&legacy_dir)?;
    let legacy_index = legacy_dir.join("discarium-index-v1.json");
    let sibling_file = legacy_dir.join("keep-me.txt");
    fs::write(&legacy_index, "[]")?;
    fs::write(&sibling_file, "user-file")?;

    let mut lib = library::Library::with_paths(config.clone(), cache.clone(), library::DEFAULT_MAX_BYTES)
        .with_legacy_cache(legacy_index.clone());
    fs::write(&config, "[]")?;
    lib.change(Some(songs.clone()), None)?;

    // Cold scan.
    let s1 = lib.scan(false, |_, _| {})?;
    assert_eq!(lib.stats.parsed_tracks, 3);
    assert_eq!(lib.stats.cache_hits, 0);
    assert_eq!(lib.stats.thumbs_built, 1);
    assert_eq!(lib.stats.full_index_writes, 1);
    // Legacy index file cleaned up without touching unrelated sibling.
    assert!(!legacy_index.exists());
    assert!(sibling_file.exists());

    let by_path = |tracks: &[tags::Track], p: &std::path::Path| {
        tracks
            .iter()
            .find(|t| std::path::Path::new(&t.path) == p)
            .unwrap()
            .clone()
    };
    assert_eq!(by_path(&s1.tracks, &p_ok).cover_state, tags::CoverState::Ready);
    assert_eq!(by_path(&s1.tracks, &p_none).cover_state, tags::CoverState::None);
    assert_eq!(by_path(&s1.tracks, &p_bad).cover_state, tags::CoverState::Unreadable);
    assert!(by_path(&s1.tracks, &p_bad).cover.is_empty());

    let ready = by_path(&s1.tracks, &p_ok);
    let key = ready.thumb_key.as_deref().unwrap();
    assert!(s1.tracks.iter().all(|t| t.cover.is_empty()));
    assert!(lib.read_thumb("../index-v2.json").is_none());
    assert!(lib.read_thumb(&"0".repeat(32)).is_none());
    let jpeg = lib.read_thumb(key).unwrap();
    assert!(image::load_from_memory(&jpeg).is_ok());

    // Consecutive startup scan: 0 parsed, 3 hits, 0 thumbs built, 0 full index writes!
    lib.reset_stats();
    let warm = lib.scan(false, |_, _| {})?;
    assert_eq!(by_path(&warm.tracks, &p_ok).thumb_key, ready.thumb_key);
    assert!(!serde_json::to_string(&warm)?.contains("data:image/"));
    assert_eq!(lib.stats.parsed_tracks, 0);
    assert_eq!(lib.stats.cache_hits, 3);
    assert_eq!(lib.stats.thumbs_built, 0);
    assert_eq!(lib.stats.thumbs_reused, 1);
    assert_eq!(lib.stats.full_index_writes, 0);

    // Single tag-only edit: incremental delta append, NO thumbnail rebuild, NO full index rewrite.
    lib.reset_stats();
    let orig = by_path(&s1.tracks, &p_ok);
    let saved = lib.journal()?.replace(&p_ok, &orig.stamp, |tmp| {
        tags::edit(
            tmp,
            &tags::Fields::from([("title".into(), "Valid Renamed".into())]),
            None,
        )
    })?;
    let outcome = lib.record_save(&p_ok, &orig.stamp, saved, false);
    assert!(outcome.warning.is_none());
    assert_eq!(outcome.bytes, lib.cache_bytes());
    assert_eq!(outcome.summary.fields["title"], "Valid Renamed");
    assert_eq!(outcome.summary.cover_state, tags::CoverState::Ready);
    assert!(outcome.summary.cover.is_empty());
    assert_eq!(outcome.summary.thumb_key.as_deref(), Some(key));
    assert!(outcome.track.cover.starts_with("data:image/"));
    assert_eq!(lib.stats.thumbs_built, 0);
    assert_eq!(lib.stats.thumbs_reused, 1);
    assert_eq!(lib.stats.delta_appends, 1);
    assert_eq!(lib.stats.full_index_writes, 0);

    // Regression: external tool adds cover to a previously coverless track, then user saves title only.
    let ext_cover_png = make_cover_png(9)?;
    write_synthetic_wav(&p_none, "NoCover", "Artist B", Some(&ext_cover_png))?;
    let ext_opened = tags::read(&p_none, false)?;
    assert_eq!(ext_opened.cover_state, tags::CoverState::Ready);
    lib.reset_stats();
    let ext_saved = lib.journal()?.replace(&p_none, &ext_opened.stamp, |tmp| {
        tags::edit(
            tmp,
            &tags::Fields::from([("title".into(), "Now Has Cover".into())]),
            None,
        )
    })?;
    let ext_outcome = lib.record_save(&p_none, &ext_opened.stamp, ext_saved, false);
    assert_eq!(ext_outcome.summary.cover_state, tags::CoverState::Ready);
    assert!(ext_outcome.summary.cover.is_empty());
    assert_ne!(ext_outcome.summary.thumb_key.as_deref().unwrap(), key);
    assert_eq!(lib.stats.thumbs_built, 1);
    assert_eq!(lib.stats.thumbs_reused, 0);

    // Next startup replays delta: 0 parsed, 3 hits, updated title & cover state preserved.
    let mut reopened = library::Library::with_paths(config.clone(), cache.clone(), library::DEFAULT_MAX_BYTES);
    let s2 = reopened.scan(false, |_, _| {})?;
    assert_eq!(reopened.stats.parsed_tracks, 0);
    assert_eq!(reopened.stats.cache_hits, 3);
    assert_eq!(by_path(&s2.tracks, &p_ok).fields["title"], "Valid Renamed");
    assert_eq!(by_path(&s2.tracks, &p_none).cover_state, tags::CoverState::Ready);

    // External update, rename, delete, folder removal, corrupt cache & write error.
    write_synthetic_wav(&p_none, "External Update", "Artist B", None)?;
    let p_renamed = songs.join("renamed.wav");
    fs::rename(&p_bad, &p_renamed)?;
    reopened.reset_stats();
    let s3 = reopened.scan(false, |_, _| {})?;
    assert_eq!(s3.tracks.len(), 3);
    assert_eq!(reopened.stats.cache_hits, 1); // p_ok unchanged
    assert_eq!(reopened.stats.parsed_tracks, 2); // p_none modified + p_renamed new path
    assert_eq!(by_path(&s3.tracks, &p_none).fields["title"], "External Update");

    // Corrupt cache file recovers cleanly without failing startup.
    fs::write(cache.join("index-v2.json"), b"{corrupt json")?;
    let mut recovered = library::Library::with_paths(config.clone(), cache.clone(), library::DEFAULT_MAX_BYTES);
    let s4 = recovered.scan(false, |_, _| {})?;
    assert_eq!(s4.tracks.len(), 3);

    // Cache write error (cache path blocked by a regular file): scan succeeds with warning, user files intact.
    let blocked_cache = dir.path().join("blocked-cache");
    fs::write(&blocked_cache, b"blocker")?;
    let mut blocked = library::Library::with_paths(config.clone(), blocked_cache, library::DEFAULT_MAX_BYTES);
    let s5 = blocked.scan(false, |_, _| {})?;
    assert_eq!(s5.tracks.len(), 3);
    assert!(s5.warnings.iter().any(|w| w.contains("缓存无法保存")));
    assert!(p_ok.exists());

    // Remove folder: list becomes empty, original music files remain untouched.
    recovered.change(None, Some(songs.clone()))?;
    let s6 = recovered.scan(false, |_, _| {})?;
    assert!(s6.tracks.is_empty());
    assert!(p_ok.exists() && p_none.exists() && p_renamed.exists());
    Ok(())
}

#[test]
fn online_catalog_cache_concurrency_backoff_and_checksum() -> anyhow::Result<()> {
    use catalogs::indexes::{CatalogCache, Entry};
    use sha2::{Digest, Sha256};
    use std::{
        sync::{
            Arc, Barrier, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    let sha = |s: &str| -> String {
        Sha256::digest(s.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    let make_entry = |title: &str, path: &str, checksum: Option<String>| -> Entry {
        let mut fields = tags::Fields::new();
        fields.insert("title".into(), title.into());
        Entry {
            track: online::Candidate {
                credit: None,
                id: Some(path.into()),
                fields,
                image: String::new(),
                seconds: 0,
                ..Default::default()
            },
            keywords: title.to_lowercase(),
            path: path.into(),
            checksum,
        }
    };

    let clock = Arc::new(Mutex::new(Instant::now()));
    let now = {
        let clock = clock.clone();
        move || *clock.lock().unwrap()
    };
    let advance = |d: Duration| {
        let mut t = clock.lock().unwrap();
        *t += d;
    };

    let cache = Arc::new(CatalogCache::new(
        Duration::from_secs(60),
        Duration::from_secs(10),
        Duration::from_secs(40),
    ));

    // 1. Cold start with 4 concurrent searches -> only 1 actual load, shared by all callers.
    let loads = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        let c1 = cache.clone();
        let l1 = loads.clone();
        let g1 = gate.clone();
        let n1 = now.clone();
        let h1 = scope.spawn(move || {
            c1.search_with("alpha", n1, || {
                l1.fetch_add(1, Ordering::SeqCst);
                g1.wait();
                Ok(vec![make_entry("Alpha V1", "songs/a.ttml", None)])
            })
        });

        // Wait briefly until h1 enters loader, then launch concurrent callers and release gate.
        std::thread::sleep(Duration::from_millis(25));
        let mut others = Vec::new();
        for _ in 0..3 {
            let c = cache.clone();
            let l = loads.clone();
            let n = now.clone();
            others.push(scope.spawn(move || {
                c.search_with("alpha", n, || {
                    l.fetch_add(1, Ordering::SeqCst);
                    Ok(vec![make_entry("Unexpected", "songs/x.ttml", None)])
                })
            }));
        }
        gate.wait();
        assert_eq!(h1.join().unwrap().unwrap()[0].fields["title"], "Alpha V1");
        for h in others {
            assert_eq!(h.join().unwrap().unwrap()[0].fields["title"], "Alpha V1");
        }
    });
    assert_eq!(loads.load(Ordering::SeqCst), 1);

    // 2. Within TTL -> cached, no loader call.
    let hit = cache.search_with("alpha", now.clone(), || {
        loads.fetch_add(1, Ordering::SeqCst);
        Ok(vec![])
    })?;
    assert_eq!(hit[0].fields["title"], "Alpha V1");
    assert_eq!(loads.load(Ordering::SeqCst), 1);

    // 3. Expire cache -> Thread 1 starts refresh and blocks on barrier; Thread 2 searches concurrently
    //    and MUST return stale V1 immediately without waiting for Thread 1's network load!
    advance(Duration::from_secs(61));
    let refresh_entered = Arc::new(Barrier::new(2));
    let release_refresh = Arc::new(Barrier::new(2));
    std::thread::scope(|scope| {
        let c1 = cache.clone();
        let l1 = loads.clone();
        let entered = refresh_entered.clone();
        let release = release_refresh.clone();
        let n1 = now.clone();
        let h1 = scope.spawn(move || {
            c1.search_with("alpha", n1, || {
                l1.fetch_add(1, Ordering::SeqCst);
                entered.wait();
                release.wait();
                Ok(vec![make_entry("Alpha V2", "songs/a.ttml", None)])
            })
        });

        refresh_entered.wait();
        // While h1 is blocked inside network loader, concurrent reader gets stale V1 immediately!
        let fast = cache
            .search_with("alpha", now.clone(), || {
                loads.fetch_add(1, Ordering::SeqCst);
                panic!("concurrent reader must not start a second refresh");
            })
            .unwrap();
        assert_eq!(fast[0].fields["title"], "Alpha V1");

        release_refresh.wait();
        assert_eq!(h1.join().unwrap().unwrap()[0].fields["title"], "Alpha V2");
    });
    assert_eq!(loads.load(Ordering::SeqCst), 2);

    // 4. Expire again -> refresh fails -> falls back to stale V2 and enters backoff.
    advance(Duration::from_secs(61));
    let fallback = cache.search_with("alpha", now.clone(), || {
        loads.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("simulated network failure")
    })?;
    assert_eq!(fallback[0].fields["title"], "Alpha V2");
    assert_eq!(loads.load(Ordering::SeqCst), 3);

    // Repeated searches during backoff (10s) do NOT call loader!
    advance(Duration::from_secs(5));
    for _ in 0..3 {
        let during_backoff = cache.search_with("alpha", now.clone(), || {
            loads.fetch_add(1, Ordering::SeqCst);
            panic!("should not reload during backoff");
        })?;
        assert_eq!(during_backoff[0].fields["title"], "Alpha V2");
    }
    assert_eq!(loads.load(Ordering::SeqCst), 3);

    // Advance past backoff -> recovery succeeds -> adopts V3 and resets backoff!
    advance(Duration::from_secs(6));
    let recovered = cache.search_with("alpha", now.clone(), || {
        loads.fetch_add(1, Ordering::SeqCst);
        Ok(vec![make_entry("Alpha V3", "songs/a.ttml", None)])
    })?;
    assert_eq!(recovered[0].fields["title"], "Alpha V3");
    assert_eq!(loads.load(Ordering::SeqCst), 4);

    // 5. LunaBeat checksum mismatch -> controlled refresh once + verify against new checksum.
    let hub = CatalogCache::new(
        Duration::from_secs(60),
        Duration::from_secs(10),
        Duration::from_secs(40),
    );
    let old_ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:00.00" end="00:01.00">Old</p></div></body></tt>"#;
    let new_ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="00:00.00" end="00:01.00">New</p></div></body></tt>"#;
    let _ = hub.search_with("beta", now.clone(), || {
        Ok(vec![make_entry(
            "Beta",
            "lyrics/beta.ttml",
            Some(sha(old_ttml)),
        )])
    })?;

    // Server updated beta.ttml -> old checksum fails -> controlled refresh fetches new checksum -> passes!
    let fetched = hub.fetch_with(
        "lyrics/beta.ttml",
        now.clone(),
        || {
            Ok(vec![make_entry(
                "Beta",
                "lyrics/beta.ttml",
                Some(sha(new_ttml)),
            )])
        },
        |_| Ok(new_ttml.to_owned()),
    )?;
    assert!(fetched.contains("New"));

    // Removed candidate after refresh -> explicit error, never returns another track.
    advance(Duration::from_secs(11));
    let removed_err = hub
        .fetch_with(
            "lyrics/beta.ttml",
            now.clone(),
            || Ok(vec![make_entry("Other", "lyrics/other.ttml", Some(sha(old_ttml)))]),
            |_| Ok(old_ttml.to_owned()),
        )
        .unwrap_err();
    assert!(removed_err.to_string().contains("失效"));

    // Persistent checksum mismatch -> MUST fail, never skip verification!
    advance(Duration::from_secs(11));
    let persistent_loads = Arc::new(AtomicUsize::new(0));
    let mismatch_err = hub
        .fetch_with(
            "lyrics/other.ttml",
            now.clone(),
            || {
                persistent_loads.fetch_add(1, Ordering::SeqCst);
                Ok(vec![make_entry("Other", "lyrics/other.ttml", Some(sha(old_ttml)))])
            },
            |_| Ok(new_ttml.to_owned()),
        )
        .unwrap_err();
    assert!(mismatch_err.to_string().contains("校验失败"));
    assert_eq!(persistent_loads.load(Ordering::SeqCst), 1);

    // Even when the forced refresh SUCCEEDED, repeated clicks on a still-mismatched lyric
    // within cooldown must NOT re-download the entire catalog!
    advance(Duration::from_secs(5));
    let throttled_err = hub
        .fetch_with(
            "lyrics/other.ttml",
            now.clone(),
            || {
                persistent_loads.fetch_add(1, Ordering::SeqCst);
                panic!("repeated checksum mismatch bypassed forced-refresh cooldown");
            },
            |_| Ok(new_ttml.to_owned()),
        )
        .unwrap_err();
    assert!(throttled_err.to_string().contains("校验失败"));
    assert_eq!(persistent_loads.load(Ordering::SeqCst), 1);

    // Known checksum cannot downgrade to unchecked (None) after refresh!
    advance(Duration::from_secs(11));
    let downgrade_err = hub
        .fetch_with(
            "lyrics/other.ttml",
            now.clone(),
            || Ok(vec![make_entry("Other", "lyrics/other.ttml", None)]),
            |_| Ok(new_ttml.to_owned()),
        )
        .unwrap_err();
    assert!(downgrade_err.to_string().contains("校验失败"));

    // Forced refresh on checksum mismatch must also respect failure backoff.
    let hub_backoff = CatalogCache::new(
        Duration::from_secs(60),
        Duration::from_secs(10),
        Duration::from_secs(40),
    );
    let _ = hub_backoff.search_with("delta", now.clone(), || {
        Ok(vec![make_entry(
            "Delta",
            "lyrics/delta.ttml",
            Some(sha(old_ttml)),
        )])
    })?;
    let fetch_refresh_calls = Arc::new(AtomicUsize::new(0));
    assert!(
        hub_backoff
            .fetch_with(
                "lyrics/delta.ttml",
                now.clone(),
                || {
                    fetch_refresh_calls.fetch_add(1, Ordering::SeqCst);
                    anyhow::bail!("catalog refresh down")
                },
                |_| Ok(new_ttml.to_owned()),
            )
            .is_err()
    );
    assert_eq!(fetch_refresh_calls.load(Ordering::SeqCst), 1);
    // Repeated fetch within backoff window must NOT re-download the catalog.
    advance(Duration::from_secs(5));
    assert!(
        hub_backoff
            .fetch_with(
                "lyrics/delta.ttml",
                now.clone(),
                || {
                    fetch_refresh_calls.fetch_add(1, Ordering::SeqCst);
                    panic!("fetch refresh bypassed backoff");
                },
                |_| Ok(new_ttml.to_owned()),
            )
            .is_err()
    );
    assert_eq!(fetch_refresh_calls.load(Ordering::SeqCst), 1);
    // After backoff elapses, retry succeeds with updated checksum.
    advance(Duration::from_secs(6));
    let retried = hub_backoff.fetch_with(
        "lyrics/delta.ttml",
        now.clone(),
        || {
            fetch_refresh_calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![make_entry(
                "Delta",
                "lyrics/delta.ttml",
                Some(sha(new_ttml)),
            )])
        },
        |_| Ok(new_ttml.to_owned()),
    )?;
    assert!(retried.contains("New"));
    assert_eq!(fetch_refresh_calls.load(Ordering::SeqCst), 2);

    // 6. Source isolation: failure in another cache instance never affects `cache`.
    let isolated_other = CatalogCache::new(
        Duration::from_secs(60),
        Duration::from_secs(10),
        Duration::from_secs(40),
    );
    assert!(
        isolated_other
            .search_with("gamma", now.clone(), || anyhow::bail!("down"))
            .is_err()
    );
    assert_eq!(
        cache
            .search_with("alpha", now, || Ok(vec![]))?
            .first()
            .unwrap()
            .fields["title"],
        "Alpha V3"
    );
    Ok(())
}

#[test]
fn library_cache_sentinel_and_junction_safety() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let songs = dir.path().join("songs");
    fs::create_dir(&songs)?;
    let png = make_cover_png(3)?;
    write_synthetic_wav(&songs.join("one.wav"), "One", "Artist", Some(&png))?;

    let config = dir.path().join("folders.json");
    let cache = dir.path().join("cache");
    let thumbs = cache.join("thumbs");
    fs::create_dir_all(&thumbs)?;
    let sentinel_root = cache.join("keep-root.txt");
    let sentinel_txt = thumbs.join("user-notes.txt");
    let sentinel_jpg = thumbs.join("photo.jpg");
    fs::write(&sentinel_root, "root-sentinel")?;
    fs::write(&sentinel_txt, "txt-sentinel")?;
    fs::write(&sentinel_jpg, "jpg-sentinel")?;

    let mut lib = library::Library::with_paths(config.clone(), cache.clone(), library::DEFAULT_MAX_BYTES);
    fs::write(&config, "[]")?;
    lib.change(Some(songs.clone()), None)?;

    // Rebuild, corrupt recovery, and tight-budget eviction must NEVER delete sentinel files.
    let _ = lib.scan(true, |_, _| {})?;
    assert!(sentinel_root.exists() && sentinel_txt.exists() && sentinel_jpg.exists());

    fs::write(cache.join("index-v2.json"), b"corrupt")?;
    let _ = lib.scan(false, |_, _| {})?;
    assert!(sentinel_root.exists() && sentinel_txt.exists() && sentinel_jpg.exists());

    lib.max_bytes = 128;
    let _ = lib.scan(true, |_, _| {})?;
    assert!(sentinel_root.exists() && sentinel_txt.exists() && sentinel_jpg.exists());

    // Reparse-point / directory junction safety on Windows: never follow or delete target files.
    #[cfg(windows)]
    {
        let external = dir.path().join("external_user_dir");
        fs::create_dir(&external)?;
        let external_file = external.join("discarium-0123456789abcdef0123456789abcdef.jpg");
        fs::write(&external_file, "must-not-be-deleted")?;

        let j_cache = dir.path().join("junction_cache");
        fs::create_dir(&j_cache)?;
        let j_thumbs = j_cache.join("thumbs");
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&j_thumbs)
            .arg(&external)
            .status()?;
        assert!(status.success());

        let mut j_lib = library::Library::with_paths(config, j_cache, library::DEFAULT_MAX_BYTES);
        let snap = j_lib.scan(true, |_, _| {})?;
        assert_eq!(snap.tracks.len(), 1);
        assert!(snap.warnings.iter().any(|w| w.contains("缓存无法保存")));
        assert!(external_file.exists());
    }
    Ok(())
}

mod tag_fidelity;

#[test]
fn aligned_providers_and_enrichment_regression() -> anyhow::Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use enrichment::{
        DetailPatch, EnrichmentCache, parse_kugou_detail, parse_musicbrainz_detail,
        parse_netease_album_detail, parse_qq_detail, parse_soda_detail,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    // NetEase YRC + translation + romanization + instrumental check
    let ncm_out = online::extract_lyrics(&json!({
        "code": 200,
        "yrc": {"lyric": "{\"t\":0,\"c\":[{\"tx\":\"credit\"}]}\n[1000,2000](1000,500,0)Hel(1500,1500,0)lo"},
        "ytlrc": {"lyric": "[00:00.00]"},
        "tlyric": {"lyric": "[00:01.00]你好"},
        "romalrc": {"lyric": "[00:01.05]he lo"}
    }))?;
    let ncm_doc = lyrics::parse(&ncm_out)?;
    assert_eq!(ncm_doc.format, "TTML");
    assert_eq!(ncm_doc.lines[0].translation, "你好");
    assert_eq!(ncm_doc.lines[0].roman, "he lo");
    assert_eq!(
        lyrics::render(&ncm_doc.lines, "LRC")?,
        "[00:01.000]Hello\n[00:01.000]你好\n[00:01.000]he lo"
    );
    assert!(
        online::extract_lyrics(&json!({"code": 200, "lrc": {"lyric": "[00:00.00]纯音乐，请欣赏"}}))
            .is_err()
    );

    // Soda SEO translation & share page fallback
    let soda_out = catalogs::providers::parse_soda_seo_lyrics(&json!({
        "seo_track": {
            "lyric": {
                "content": "[1000,2000]<0,500,0>A <500,1500,0>B",
                "translations": { "cn": "[00:01.00]甲乙" }
            }
        }
    }))?;
    assert_eq!(lyrics::parse(&soda_out)?.lines[0].translation, "甲乙");
    let share_html = r#"<script>window._ROUTER_DATA = {"loaderData":{"track_page":{"audioWithLyricsOption":{"lyrics":{"sentences":[{"startMs":1000,"endMs":3000,"words":[{"text":"Hi"}]}]}}}}};</script>"#;
    assert_eq!(
        lyrics::parse(&catalogs::providers::parse_soda_share_html(share_html)?)?.lines[0].words[0]
            .text,
        "Hi"
    );

    // PetitLyrics WSY XML + MHDROBJT binary rejection
    let drm_xml = format!(
        "<response><songs><song><lyricsId>7</lyricsId><lyricsData>{}</lyricsData></song></songs></response>",
        STANDARD.encode(b"MHDROBJT\x01\x02")
    );
    assert!(catalogs::providers::parse_petit_lyrics_xml(&drm_xml, "7", true).is_err());

    // LRCLIB lyricsfile word-sync preference & instrumental rejection
    let lf = "lines:\n  - text: \"Hi there\"\n    start_ms: 1000\n    end_ms: 2000\n    words:\n      - text: \"Hi \"\n        start_ms: 1000\n        end_ms: 1400\n      - text: \"there\"\n        start_ms: 1400\n        end_ms: 2000\n";
    let lrclib_out = catalogs::parse_lyrics(
        &json!({"lyricsfile": lf, "syncedLyrics": "[00:01.00]Hi there"}),
        "LRCLIB",
    )?;
    assert_eq!(lyrics::parse(&lrclib_out)?.format, "TTML");
    assert!(catalogs::parse_lyrics(&json!({"instrumental": true}), "LRCLIB").is_err());

    // Metadata detail parsers (multi-value preservation)
    let mb = parse_musicbrainz_detail(
        &json!({"genres":[{"name":"Pop"},{"name":"Rock"}], "relations":[
            {"work":{"relations":[{"type":"writer","artist":{"name":"W1"}}]}},
            {"work":{"relations":[{"type":"composer","artist":{"name":"W2"}}]}}
        ]}),
    );
    assert_eq!(mb.fields["genre"], "Pop\nRock");
    assert_eq!(mb.fields["composer"], "W1\nW2");
    assert_eq!(mb.fields["lyricist"], "W1");

    let ncm_alb = parse_netease_album_detail(
        &json!({"code":200,"album":{"id":42,"publishTime":1704067200000u64,"artists":[{"name":"A1"}],"picUrl":"http://p1.music.126.net/a.jpg"}}),
        "42",
    )?;
    assert_eq!(ncm_alb.fields["date"], "2024-01-01");

    let qq_det = parse_qq_detail(&json!({
        "code": 0,
        "song": {"code": 0, "data": {"info": {"genre": {"content": [{"value": "Pop"}]}, "lan": {"content": [{"value": "国语"}]}}}},
        "album": {"code": 0, "data": {"singer": {"singerList": [{"name": "AA"}]}}}
    }))?;
    assert_eq!(qq_det.fields["albumArtist"], "AA");

    let kg_det = parse_kugou_detail(
        Some(&json!({"error_code":0,"data":[{"base":{"album_audio_id":10,"language":"英语"},"extra":{"sort":3,"disc":1,"composer":"A、未知","lyrics":"B"}}]})),
        Some("10"),
        None,
        None,
    );
    assert_eq!(kg_det.fields["composer"], "A");

    let base = online::Candidate {
        id: Some("1".into()),
        fields: tags::Fields::from([("title".into(), "Demo".into())]),
        ..Default::default()
    };
    let soda_det = parse_soda_detail(
        &json!({"seo_track":{"track":{"tags":[{"category":{"name":"copyright"},"first":{"name":"Demo Corp"}}]}}}),
    );
    assert_eq!(soda_det.fields["copyright"], "Demo Corp");

    // Enrichment cache, failure cooldown, and base preservation
    let cache = EnrichmentCache::new(Duration::from_secs(60), Duration::from_secs(30), 4);
    let t0 = Instant::now();
    let calls = AtomicUsize::new(0);
    let failed = cache.enrich_with("k", &base, || t0, || {
        calls.fetch_add(1, Ordering::SeqCst);
        Err(anyhow::anyhow!("network"))
    });
    assert_eq!(failed.candidate.fields["title"], "Demo");
    assert!(failed.notice.is_some());
    let cooled = cache.enrich_with("k", &base, || t0 + Duration::from_secs(10), || {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(DetailPatch::default())
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(cooled.notice.is_some());
    let recovered = cache.enrich_with("k", &base, || t0 + Duration::from_secs(31), || {
        calls.fetch_add(1, Ordering::SeqCst);
        let mut p = DetailPatch::default();
        p.fields.insert("genre".into(), "Jazz".into());
        Ok(p)
    });
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(recovered.candidate.fields["genre"], "Jazz");
    assert!(recovered.notice.is_none());

    // Cover Art Archive allowlist & controlled redirect safety
    let caa = reqwest::Url::parse("https://coverartarchive.org/release/12345678-1234-1234-1234-1234567890ab/front-500")?;
    let ia = reqwest::Url::parse("https://ia800100.us.archive.org/1/items/mbid/front.jpg")?;
    let evil = reqwest::Url::parse("https://evil.example.com/a.jpg")?;
    assert!(online::allowed_cover(&caa));
    assert!(!online::allowed_cover(&ia));
    assert!(online::allowed_cover_redirect(&ia));
    assert!(!online::allowed_cover_redirect(&evil));
    Ok(())
}

#[test]
fn musicbrainz_release_and_partial_cache() -> anyhow::Result<()> {
    use enrichment::{DetailPatch, EnrichmentCache, detail_key, release_fields};
    use serde_json::json;
    use std::time::{Duration, Instant};
    let mut release = json!({
        "id":"edition", "date":"2020-03",
        "artist-credit":[{"name":"A"},{"artist":{"name":"B"}}],
        "media":[
            {"position":1,"tracks":[{"position":1,"recording":{"id":"other"}}]},
            {"position":2,"tracks":[{"position":7,"recording":{"id":"chosen"}}]}
        ]
    });
    let fields = release_fields(&release, "edition", "chosen")?;
    assert_eq!(fields["albumArtist"], "A\nB");
    assert_eq!(fields["date"], "2020-03");
    assert_eq!(fields["disc"], "2");
    assert_eq!(fields["track"], "7");
    assert!(release_fields(&release, "different", "chosen").is_err());
    assert!(release_fields(&release, "edition", "missing").is_err());
    release["media"][0]["tracks"][0]["recording"]["id"] = json!("chosen");
    assert!(!release_fields(&release, "edition", "chosen")?.contains_key("track"));

    let mut candidate = online::Candidate::default();
    let key = detail_key("MusicBrainz", "chosen", &candidate);
    candidate
        .context
        .insert("releaseId".into(), "edition".into());
    let edition = detail_key("MusicBrainz", "chosen", &candidate);
    assert_ne!(key, edition);
    let cache = EnrichmentCache::new(Duration::from_secs(60), Duration::from_secs(5), 4);
    let start = Instant::now();
    let partial = cache.enrich_with(
        &edition,
        &candidate,
        || start,
        || {
            Ok(DetailPatch {
                fields,
                partial: true,
                ..Default::default()
            })
        },
    );
    assert!(partial.notice.is_some());
    assert_eq!(partial.candidate.fields["track"], "7");
    let hit = cache.enrich_with(
        &edition,
        &candidate,
        || start,
        || panic!("should reuse patch"),
    );
    assert!(hit.notice.is_some());
    let retry = cache.enrich_with(
        &edition,
        &candidate,
        || start + Duration::from_secs(6),
        || Ok(DetailPatch::default()),
    );
    assert!(retry.notice.is_none());
    Ok(())
}

#[test]
fn concurrent_details_share_only_the_patch() {
    use enrichment::{DetailPatch, EnrichmentCache};
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::{Duration, Instant};
    let cache = EnrichmentCache::new(Duration::from_secs(60), Duration::from_secs(5), 4);
    let calls = AtomicUsize::new(0);
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        for i in 0..4 {
            let (cache, calls, start) = (&cache, &calls, &start);
            scope.spawn(move || {
                let mut base = online::Candidate::default();
                base.fields.insert("title".into(), i.to_string());
                start.wait();
                let out = cache.enrich_with("same", &base, Instant::now, || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(25));
                    let mut patch = DetailPatch::default();
                    patch.fields.insert("genre".into(), "Example".into());
                    Ok(patch)
                });
                assert_eq!(out.candidate.fields["title"], i.to_string());
                assert_eq!(out.candidate.fields["genre"], "Example");
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
