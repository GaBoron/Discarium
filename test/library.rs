mod backups {
    include!("../src-tauri/src/backups.rs");
    mod regression {
        include!("backups.rs");
    }
    pub use regression::failures;
}
#[path = "../src-tauri/src/catalogs.rs"]
mod catalogs;
#[path = "../src-tauri/src/library.rs"]
mod library;
#[path = "../src-tauri/src/lyrics.rs"]
mod lyrics;
#[path = "../src-tauri/src/online.rs"]
mod online;
#[path = "../src-tauri/src/owned.rs"]
mod owned;
#[path = "../src-tauri/src/tags.rs"]
mod tags;
use std::{collections::HashSet, fs, process::Command};
#[test]
#[ignore = "requires FFmpeg and DISCARIUM_TEST_DIR"]
fn roundtrip() -> anyhow::Result<()> {
    let defaults = library::Library::new()?;
    assert!(defaults.cache.ends_with("cache/discarium-index-v1.json"));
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
    let mut lib = library::Library {
        config: app.join("settings.json"),
        cache: root.join("index.json"),
        allowed: HashSet::new(),
    };
    fs::write(&lib.config, "[]")?;
    lib.change(Some(songs.clone()), None)?;
    for ext in ["mp3", "flac", "m4a", "ogg", "opus", "wav"] {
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
                .arg(&p)
                .status()?
                .success()
        );
        let original = fs::read(&p)?;
        let track = tags::read(&p, false)?;
        let patch = tags::Fields::from([
            ("title".into(), "测试曲目".into()),
            ("artist".into(), "甲".into()),
            ("lyrics".into(), "[00:00]测试".into()),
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
        assert_eq!(cleared.fields["artist"], "甲");
        let status = journal.status(Some(&p))?;
        assert_eq!(status.pending, 0);
        let previous = status.current.unwrap().copy.path;
        let restored = journal.restore(&p, &cleared.stamp, &previous)?;
        assert_eq!(fs::read(&p)?, changed);
        assert_eq!(restored.stamp, tags::stamp(&p)?);
        assert!(!previous.exists());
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
    assert_eq!(mixed.tracks.len(), 6);
    fs::write(songs.join("broken.flac"), b"fLaC\x00\x00\x00\x22")?;
    let broken = lib.scan(false, |_, _| {})?;
    assert_eq!(broken.warnings.len(), 1);
    assert!(broken.warnings[0].contains("broken.flac"));
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), 6);
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), 6);
    lib.check(&songs.join("静音.mp3"))?;
    lib.change(None, Some(music.clone()))?;
    lib.change(None, Some(songs.clone()))?;
    assert_eq!(lib.scan(false, |_, _| {})?.tracks.len(), 0);
    assert_eq!(fs::read_to_string(&lib.cache)?, "[]");
    assert!(songs.join("静音.mp3").exists());
    backups::failures(&root, &songs.join("静音.flac"))?;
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
        "lrc":{"lyric":"[00:00.00]A\n[00:01.25]B"},
        "tlyric":{"lyric":"[00:01.250]乙\n[00:02.00]丙"}
    }))
    .unwrap();
    let doc = lyrics::parse(&bilingual).unwrap();
    assert_eq!(doc.lines.len(), 2);
    assert_eq!(doc.lines[0].translation, "");
    assert_eq!(doc.lines[1].translation, "乙");
    assert_eq!(lyrics::with_translation(text, "[00:04]甲"), text);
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
    use catalogs::providers::parse;
    use serde_json::json;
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
