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
