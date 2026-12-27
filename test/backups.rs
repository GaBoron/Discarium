use super::*;
use std::os::windows::fs::OpenOptionsExt;

#[test]
fn interrupted_copies_and_reused_names() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let journal = Journal::open(root)?;
    let (partial, mut out) = journal.create(root, "bak")?;
    out.write_all(b"partial")?;
    drop(out);
    let (index, _) = journal.create(root, "tmp")?;
    let (song, _) = journal.create(root, "flac")?;
    let user = root.join("user");
    fs::write(&user, "not ours")?;
    fs::rename(&user, &song.path)?;
    assert!(Journal::open(root).is_err());
    assert!(partial.path.exists());
    drop(journal);
    let recovered = Journal::open(root)?;
    assert!(!partial.path.exists() && !index.path.exists());
    assert_eq!(fs::read_to_string(song.path)?, "not ours");
    assert_eq!(recovered.status(None)?.bytes, 0);
    Ok(())
}

// Use the generated FLAC so decoding, tag edits and file replacement are real.
pub fn failures(root: &Path, fixture: &Path) -> Result<()> {
    let home = root.join("transactions");
    let mut journal = Journal::open(&home)?;
    journal.configure(&home, Some(root.join("other")))?;
    let mut paths = vec![];
    for dir in ["a", "b"] {
        let dir = home.join(dir);
        fs::create_dir(&dir)?;
        let song = dir.join("same.flac");
        fs::copy(fixture, &song)?;
        tags::edit(
            &song,
            &tags::Fields::from([("title".into(), dir.to_string_lossy().into_owned())]),
            None,
        )?;
        paths.push(song);
    }
    let a = &paths[0];
    let b = &paths[1];
    let original = fs::read(a)?;
    let other = fs::read(b)?;
    assert_ne!(original, other);
    let legacy = a.with_extension("flac.123.discarium.bak");
    fs::write(&legacy, "old")?;
    let write = |j: &Journal, path: &Path, title: &str| {
        j.replace(path, &tags::stamp(path)?, |tmp| {
            tags::edit(
                tmp,
                &tags::Fields::from([("title".into(), title.into())]),
                None,
            )
        })
    };
    let first = write(&journal, a, "first")?;
    let saved = fs::read(a)?;
    let previous = journal.latest(a)?.unwrap().copy.path;
    // This handle permits reads, including the backup copy, but denies replacement.
    let lock = File::options().read(true).share_mode(1).open(a)?;
    let batch = paths
        .iter()
        .map(|p| write(&journal, p, "batch"))
        .collect::<Vec<_>>();
    assert!(
        batch[0]
            .as_ref()
            .err()
            .unwrap()
            .to_string()
            .contains("替换失败")
    );
    assert!(batch[1].is_ok());
    drop(lock);
    assert_eq!(fs::read(a)?, saved);
    assert_eq!(fs::read(&previous)?, original);
    assert_eq!(fs::read_dir(journal.status(None)?.folder)?.count(), 2);
    assert_eq!(journal.status(None)?.pending, 0);
    let second = journal.latest(b)?.unwrap().copy.path;
    assert!(journal.restore(a, &first.stamp, &second).is_err());
    journal.restore(b, &tags::stamp(b)?, &second)?;
    assert_eq!(fs::read(b)?, other);

    // Reject publication when the journal cannot accept the prepared record.
    journal.db.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON pending BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )?;
    assert!(
        write(&journal, a, "no space")
            .err()
            .unwrap()
            .to_string()
            .contains("disk full")
    );
    journal.db.execute_batch("DROP TRIGGER full")?;
    assert_eq!(fs::read(a)?, saved);
    assert_eq!(fs::read(&previous)?, original);
    assert_eq!(journal.status(None)?.pending, 0);
    // Fail after rename and reopen with the durable intent still pending.
    journal.db.execute_batch(
        "CREATE TRIGGER stop BEFORE INSERT ON versions BEGIN SELECT RAISE(ABORT, 'stop'); END;",
    )?;
    write(&journal, a, "retry")?;
    assert_eq!(fs::read(&previous)?, original);
    assert!(journal.status(None)?.pending > 0);
    journal.db.execute_batch("DROP TRIGGER stop")?;
    drop(journal);
    let journal = Journal::open(&home)?;
    assert_eq!(journal.status(None)?.pending, 0);
    assert!(!previous.exists());
    let latest = journal.latest(a)?.unwrap().copy.path;
    assert_eq!(fs::read(&latest)?, saved);
    journal.restore(a, &tags::stamp(a)?, &latest)?;
    assert_eq!(fs::read(a)?, saved);
    assert_eq!(fs::read_to_string(legacy)?, "old");
    let damaged = journal.latest(a)?.unwrap().copy.path;
    fs::write(&damaged, "partial")?;
    assert!(journal.restore(a, &tags::stamp(a)?, &damaged).is_err());
    assert_eq!(fs::read(a)?, saved);
    let stale = tags::stamp(a)?;
    let external = home.join("external.flac");
    fs::copy(a, &external)?;
    File::options()
        .write(true)
        .open(&external)?
        .set_modified(a.metadata()?.modified()?)?;
    fs::rename(external, a)?;
    assert!(
        journal
            .replace(a, &stale, |_| panic!("stale target"))
            .is_err()
    );
    assert_eq!(fs::read_dir(a.parent().unwrap())?.count(), 2);
    Ok(())
}
