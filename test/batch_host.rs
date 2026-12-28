use super::*;
use serde_json::json;
use std::{fs, process::Command, time::Instant};

#[test]
fn lyric_requirements() {
    let line = "[00:01.00]Generated example";
    let mut o = Options {
        word_timing: true,
        ..Default::default()
    };
    assert_eq!(render(line, &o), Err(Failure::Unavailable));
    let words = "[00:01.250]<00:01.250>A <00:02.050>B<00:03.000>";
    assert!(render(words, &o).unwrap().contains("<span"));
    o.word_timing = false;
    o.translation = true;
    assert_eq!(render(line, &o), Err(Failure::Unavailable));
    o.translation = false;
    o.roman = true;
    assert_eq!(render(line, &o), Err(Failure::Unavailable));
}

struct Synthetic(Catalog);
impl Provider for Synthetic {
    fn current(&self, s: &Song) -> bool {
        self.0.current(s)
    }
    fn interval(&self, _: &str) -> Duration {
        Duration::ZERO
    }
    fn search(&self, _: &str, q: &str) -> Response<Vec<Candidate>> {
        assert_eq!(q, "Test Artist");
        Ok(vec![Candidate {
            fields: [
                ("title".into(), "Test".into()),
                ("artist".into(), "Artist".into()),
                ("album".into(), "Demo".into()),
            ]
            .into(),
            seconds: 2,
            id: Some("1".into()),
            ..Default::default()
        }])
    }
    fn cover(&self, _: &Candidate) -> Response<String> {
        panic!("unexpected cover")
    }
    fn lyrics(&self, _: &Candidate) -> Response<String> {
        Ok("[00:01.00]Synthetic test".into())
    }
    fn render(&self, raw: &str, o: &Options) -> Response<String> {
        self.0.render(raw, o)
    }
}

#[test]
#[ignore = "requires FFmpeg on PATH"]
fn read_only_job() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let music = dir.path().join("music");
    let app = dir.path().join("app");
    fs::create_dir(&music)?;
    fs::create_dir(&app)?;
    let path = music.join("sample.flac");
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
                "2",
                "-metadata",
                "title=Test",
                "-metadata",
                "artist=Artist"
            ])
            .arg(&path)
            .status()?
            .success()
    );
    let original = fs::read(&path)?;
    let mut lib = Library::with_paths(app.join("settings.json"), app.join("cache"), 1024 * 1024);
    fs::write(&lib.config, serde_json::to_vec(&[&music])?)?;
    lib.scan(false, |_, _| {})?;
    let shared = Arc::new(Mutex::new(lib));
    let pool = Pool::new(
        Store::open(&app)?,
        Matcher(Synthetic(Catalog(shared.clone()))),
    )?;
    let service = Service(Arc::new(Mutex::new(Some(Arc::new(pool)))));
    let call = |v| service.handle(shared.clone(), serde_json::from_value(v)?);
    let mut create = json!({"op":"create","options":{"fields":["album","lyrics","artist"],"missing_any":["album"],"sources":["LRCLIB"]}});
    let Reply::Id(job) = call(create.clone())? else {
        panic!()
    };
    create["paths"] = json!([app.join("settings.json")]);
    assert!(call(create).is_err());
    call(json!({"op":"control","job":job,"action":"start"}))?;
    let inspect = || -> Result<Item> {
        let Reply::Item(row) = call(json!({"op":"inspect","job":job,"item":1}))? else {
            panic!()
        };
        Ok(row)
    };
    let start = Instant::now();
    loop {
        let row = inspect()?;
        if row.state == "review" {
            let patch = &row.result.unwrap()["changes"];
            assert_eq!(patch["album"], "Demo");
            assert!(patch["lyrics"].as_str().unwrap().contains("Synthetic test"));
            assert!(patch.get("artist").is_none());
            break;
        }
        assert!(
            matches!(row.state.as_str(), "pending" | "processing")
                && start.elapsed() < Duration::from_secs(15),
            "{}",
            row.state
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(original, fs::read(&path)?);
    assert_eq!(fs::read_dir(&music)?.count(), 1);
    tags::edit(&path, &[("album".into(), "Manual".into())].into(), None)?;
    let stale = inspect()?;
    assert_eq!(stale.state, "expired");
    assert!(stale.result.is_none());
    assert_eq!(tags::read(&path, false)?.fields["album"], "Manual");
    Ok(())
}
