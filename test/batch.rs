use discarium_batch::*;
use serde_json::json;
use tempfile::tempdir;

fn options() -> Options {
    Options {
        fields: ["album".into()].into(),
        sources: vec!["mock".into()],
        ..Default::default()
    }
}
fn songs(count: usize) -> Vec<Song> {
    (0..count)
        .map(|i| Song {
            path: format!("{i}.mp3"),
            stamp: "v1".into(),
            ..Default::default()
        })
        .collect()
}
#[test]
fn restart_and_late_results() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let mut s = Store::open(dir.path())?;
    let id = s.create(options(), songs(3))?;
    assert_eq!(id, s.create(options(), songs(3))?);
    assert!(Store::open(dir.path()).is_err());
    s.control(id, Action::Start)?;
    let done = s.claim()?.unwrap();
    s.finish(&done, Outcome::Review, json!({"album":"a"}), 20)?;
    let old = s.claim()?.unwrap();
    drop(s);
    let mut s = Store::open(dir.path())?;
    assert_eq!(s.job(id)?.state, "paused");
    s.control(id, Action::Resume)?;
    let current = s.claim()?.unwrap();
    assert_eq!(old.item, current.item);
    assert!(!s.finish(&old, Outcome::Temporary, json!({}), 0)?);
    s.control(id, Action::Cancel)?;
    assert!(!s.finish(&current, Outcome::Review, json!({}), 0)?);
    assert_eq!(s.job(id)?.counts["cancelled"], 2);
    assert_eq!(s.page(id, 0, 1)?[0].elapsed_ms, 20);
    s.control(id, Action::Clear)?;
    assert!(s.job(id).is_err());
    Ok(())
}
#[test]
fn expired_snapshot_can_be_recreated() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let old = db.create(options(), songs(2))?;
    db.control(old, Action::Start)?;
    let first = db.claim()?.unwrap();
    db.finish(&first, Outcome::Review, json!({"album": "a"}), 0)?;
    let second = db.claim()?.unwrap();
    db.finish(&second, Outcome::Expired, json!({}), 0)?;
    let next = db.create(options(), songs(2))?;
    assert_ne!(next, old);
    assert_eq!(db.create(options(), songs(2))?, next);
    assert_eq!(db.job(old)?.counts["expired"], 1);
    assert_eq!(db.job(next)?.counts["pending"], 2);
    db.control(next, Action::Start)?;
    let c = db.claim()?.unwrap();
    db.finish(&c, Outcome::Review, json!({"album": "b"}), 0)?;
    db.expire(next, c.item)?;
    assert_ne!(db.create(options(), songs(2))?, next);
    assert_eq!(db.job(next)?.counts["expired"], 1);
    Ok(())
}

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
fn wait_for(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(60));
        thread::sleep(Duration::from_millis(5));
    }
}

#[derive(Default)]
struct Metrics {
    calls: AtomicUsize,
    live: AtomicUsize,
    peak: AtomicUsize,
}
struct Mock(Arc<Metrics>);
impl Processor for Mock {
    fn process(&self, c: &Claim, r: &Requests) -> Report {
        let source = format!("source{}", c.item % 3);
        let load = || {
            r.fetch(c, &source, c.item.to_string(), Duration::ZERO, || {
                let live = self.0.live.fetch_add(1, SeqCst) + 1;
                self.0.peak.fetch_max(live, SeqCst);
                self.0.calls.fetch_add(1, SeqCst);
                thread::sleep(Duration::from_millis(2));
                self.0.live.fetch_sub(1, SeqCst);
                Ok(c.item)
            })
        };
        assert_eq!(load(), Ok(c.item));
        assert_eq!(load(), Ok(c.item));
        (Outcome::Review, json!({"id":c.item}))
    }
}

#[test]
fn thousand_tracks() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let mut db = Store::open(dir.path())?;
    let songs = songs(1000);
    let start = Instant::now();
    let id = db.create(options(), songs)?;
    let loaded = start.elapsed();
    let m = Arc::new(Metrics::default());
    let pool = Pool::new(db, Mock(m.clone()))?;
    let start = Instant::now();
    pool.control(id, Action::Start)?;
    wait_for(|| pool.store().unwrap().job(id).unwrap().state == "completed");
    let elapsed = start.elapsed();
    assert_eq!(m.calls.load(SeqCst), 1000);
    assert!(m.peak.load(SeqCst) <= WORKERS);
    assert_eq!(pool.store()?.job(id)?.counts["review"], 1000);
    drop(pool);
    let start = Instant::now();
    let mut db = None;
    wait_for(|| {
        db = Store::open(dir.path()).ok();
        db.is_some()
    });
    let db = db.unwrap();
    assert_eq!(db.page(id, 999, 1)?[0].result.as_ref().unwrap()["id"], 1000);
    println!(
        "1000 tracks: create {loaded:?}, process+persist {elapsed:?}, peak {}, reopen+last page {:?}",
        m.peak.load(SeqCst),
        start.elapsed()
    );
    Ok(())
}

struct Errors(Arc<AtomicUsize>);
impl Processor for Errors {
    fn process(&self, c: &Claim, r: &Requests) -> Report {
        let result = r.fetch(c, "mock", "query".into(), Duration::ZERO, || {
            match self.0.fetch_add(1, SeqCst) {
                0 => Err(Failure::Timeout),
                1 => Err(Failure::RateLimited),
                _ => Ok(42),
            }
        });
        (Outcome::Temporary, json!({"error":result.err()}))
    }
}
#[test]
fn pause_stops_backoff() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let pool = Pool::new(Store::open(dir.path())?, Errors(calls.clone()))?;
    let id = pool.store()?.create(options(), songs(8))?;
    pool.control(id, Action::Start)?;
    wait_for(|| calls.load(SeqCst) == 2);
    pool.control(id, Action::Pause)?;
    thread::sleep(Duration::from_millis(125));
    assert_eq!(calls.load(SeqCst), 2);
    assert_eq!(pool.store()?.job(id)?.counts["pending"], 8);
    Ok(())
}
struct Fake;
impl Provider for Fake {
    fn current(&self, s: &Song) -> bool {
        s.stamp == "v1"
    }
    fn interval(&self, _: &str) -> Duration {
        Duration::ZERO
    }
    fn search(&self, _: &str, q: &str) -> Response<Vec<Candidate>> {
        let mut title = q.split_whitespace().next().unwrap().to_string();
        if title == "demo" {
            title.push_str(" (live)")
        }
        if title == "bad" {
            return Err(Failure::Invalid);
        }
        Ok(vec![Candidate {
            seconds: 120,
            fields: [
                ("title".into(), title),
                ("artist".into(), "B / A".into()),
                ("album".into(), "New".into()),
            ]
            .into(),
            id: Some("123".into()),
            image: "fake".into(),
            ..Default::default()
        }])
    }
    fn lyrics(&self, _: &Candidate) -> Response<String> {
        Ok("[00:01.00]Synthetic line".into())
    }
    fn render(&self, s: &str, _: &Options) -> Response<String> {
        Ok(s.into())
    }
    fn cover(&self, _: &Candidate) -> Response<String> {
        Err(Failure::Unavailable)
    }
}
#[test]
fn drafts_are_read_only_and_recording_first() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let pool = Pool::new(Store::open(dir.path())?, Matcher(Fake))?;
    let mut input = songs(4);
    for (s, title) in input.iter_mut().zip(["studio", "demo", "bad", "gone"]) {
        s.fields.insert("title".into(), title.into());
        s.fields.insert("artist".into(), "A / B".into());
        s.seconds = 120;
    }
    input[0].fields.insert("lyrics".into(), "Keep".into());
    input[3].stamp = "changed".into();
    let mut o = options();
    o.fields.extend(["lyrics".into(), "cover".into()]);
    let id = pool.store()?.create(o, input)?;
    pool.control(id, Action::Start)?;
    wait_for(|| pool.store().unwrap().job(id).unwrap().state == "completed");
    let rows = pool.store()?.page(id, 0, 10)?;
    assert_eq!(
        rows.iter().map(|r| r.state.as_str()).collect::<Vec<_>>(),
        ["review", "ambiguous", "permanent", "expired"]
    );
    let result = rows[0].result.as_ref().unwrap();
    assert_eq!(result["changes"], json!({"album":"New"}));
    assert_eq!(result["errors"][0][1], "cover");
    assert_eq!(rows[1].result.as_ref().unwrap()["changes"], json!({}));
    pool.control(id, Action::Retry(3))?;
    wait_for(|| pool.store().unwrap().job(id).unwrap().state == "completed");
    assert_eq!(pool.store()?.job(id)?.counts["permanent"], 1);
    Ok(())
}

#[test]
fn failed_snapshot_items_do_not_block_other_items() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let pool = Pool::new(Store::open(dir.path())?, Matcher(Fake))?;
    let mut good = songs(1).pop().unwrap();
    good.path = "b.mp3".into();
    good.fields.insert("title".into(), "studio".into());
    good.fields.insert("artist".into(), "A / B".into());
    good.seconds = 120;
    let id = pool.store()?.create_items(
        options(),
        vec![
            NewItem::Failed {
                path: "a.mp3".into(),
                detail: "无法读取：file missing".into(),
            },
            NewItem::Ready(good),
        ],
    )?;
    assert_eq!(pool.store()?.job(id)?.counts["permanent"], 1);
    assert_eq!(pool.store()?.job(id)?.counts["pending"], 1);
    pool.control(id, Action::Start)?;
    wait_for(|| pool.store().unwrap().job(id).unwrap().state == "completed");
    let rows = pool.store()?.page(id, 0, 10)?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].song.path, "a.mp3");
    assert_eq!(rows[0].state, "permanent");
    assert_eq!(rows[0].result.as_ref().unwrap()["error"], "snapshot");
    assert_eq!(
        rows[0].result.as_ref().unwrap()["detail"],
        "无法读取：file missing"
    );
    assert_eq!(rows[1].song.path, "b.mp3");
    assert_eq!(rows[1].state, "review");
    // Unsnapshotted failed items cannot be retried in place.
    assert!(pool.control(id, Action::Retry(rows[0].id)).is_err());

    // A job where every item failed snapshot completes cleanly on Start.
    let all_failed = pool.store()?.create_items(
        options(),
        vec![NewItem::Failed {
            path: "gone.mp3".into(),
            detail: "无法读取：gone".into(),
        }],
    )?;
    pool.control(all_failed, Action::Start)?;
    let job = pool.store()?.job(all_failed)?;
    assert_eq!(job.state, "completed");
    assert_eq!(job.counts["permanent"], 1);
    Ok(())
}
