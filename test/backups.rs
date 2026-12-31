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
    journal.configure(&home, Some(root.join("other")), &[])?;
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

fn dummy_track(path: &Path) -> Result<Track> {
    Ok(Track {
        external_ids: Default::default(),
        path: path.to_string_lossy().into_owned(),
        stamp: tags::stamp(path)?,
        fields: tags::Fields::new(),
        cover: String::new(),
        artist_photos: vec![],
        thumb_key: None,
        cover_state: tags::CoverState::None,
        seconds: 0,
        bitrate: 0,
        hz: 0,
        size: path.metadata()?.len(),
        embedded: false,
    })
}

#[test]
fn concurrent_publish_race_never_overwrites_external() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let home = root.join("home");
    let song = root.join("song.flac");
    fs::write(&song, b"original-v1")?;
    let journal = Journal::open(&home)?;

    // 1. While source and ready handles are locked, external renames over either
    // path must fail with sharing violation and publication succeeds cleanly.
    let ext_source = root.join("ext-source.flac");
    let ext_temp = root.join("ext-temp.flac");
    fs::write(&ext_source, b"external-race")?;
    fs::write(&ext_temp, b"external-temp")?;
    let stamp = tags::stamp(&song)?;
    let updated = journal.write_with_hooks(
        &song,
        &stamp,
        |tmp| {
            fs::write(tmp, b"edited-v2")?;
            dummy_track(tmp)
        },
        BackupPolicy::Retain,
        |edited_path| {
            assert!(fs::rename(&ext_source, &song).is_err());
            assert!(fs::rename(&ext_temp, edited_path).is_err());
            Ok(())
        },
        || Ok(()),
    )?;
    assert_eq!(fs::read(&song)?, b"edited-v2");
    let backup_v1 = journal.latest(&song)?.unwrap().copy.path;
    assert_eq!(fs::read(&backup_v1)?, b"original-v1");

    // 2. If an external process creates/moves a new file into `song` in the tiny
    // gap after `source` is displaced, ReplaceIfExists=false must reject the move
    // and never overwrite the external file or mark the job committed.
    let external_new = root.join("external-new.flac");
    fs::write(&external_new, b"external-v3")?;
    let result = journal.write_with_hooks(
        &song,
        &updated.stamp,
        |tmp| {
            fs::write(tmp, b"edited-v4")?;
            dummy_track(tmp)
        },
        BackupPolicy::Temporary,
        |_| Ok(()),
        || {
            fs::rename(&external_new, &song)?;
            Ok(())
        },
    );
    assert!(result.is_err());
    assert_eq!(fs::read(&song)?, b"external-v3");
    assert!(journal.status(Some(&song))?.pending > 0);
    // Original backup chain remains intact (not rotated to the failed write).
    assert_eq!(fs::read(&backup_v1)?, b"original-v1");
    Ok(())
}

#[test]
fn offline_backup_volume_preserves_scratch_until_reachable() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let home = root.join("home");
    let vol_a = root.join("vol_a");
    let vol_a_offline = root.join("vol_a_offline");
    let vol_b = root.join("vol_b");
    fs::create_dir_all(&vol_a)?;
    fs::create_dir_all(&vol_b)?;
    let song = root.join("track.flac");
    fs::write(&song, b"v1")?;

    let mut journal = Journal::open(&home)?;
    journal.configure(&home, Some(vol_a.clone()), &[])?;
    let t1 = journal.replace(&song, &tags::stamp(&song)?, |tmp| {
        fs::write(tmp, b"v2")?;
        dummy_track(tmp)
    })?;
    let old_backup = journal.latest(&song)?.unwrap().copy.path;
    assert!(old_backup.exists());

    // Switch backup location to vol_b, then take vol_a offline.
    journal.configure(&home, Some(vol_b.clone()), &[])?;
    fs::rename(&vol_a, &vol_a_offline)?;

    // Save again: old_backup is queued in scratch, but vol_a is unreachable so
    // cleanup must retain the pending scratch record instead of dropping it.
    let _t2 = journal.replace(&song, &t1.stamp, |tmp| {
        fs::write(tmp, b"v3")?;
        dummy_track(tmp)
    })?;
    assert_eq!(journal.status(Some(&song))?.pending, 1);

    // Reconnect vol_a and reopen journal: recovery verifies and removes old_backup.
    drop(journal);
    fs::rename(&vol_a_offline, &vol_a)?;
    let recovered = Journal::open(&home)?;
    assert_eq!(recovered.status(Some(&song))?.pending, 0);
    assert!(!old_backup.exists());
    Ok(())
}

#[test]
fn backup_folder_rejects_junction_and_root_overlap() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let home = root.join("home");
    let music = root.join("music");
    let parent = root.join("chosen");
    fs::create_dir_all(&music)?;
    fs::create_dir_all(&parent)?;

    // Create a junction `chosen/Discarium -> music` so `chosen/Discarium/backups`
    // would actually write into `music/backups`.
    let link = parent.join("Discarium");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&music)
        .status()?;
    assert!(status.success(), "mklink /J failed");

    let mut journal = Journal::open(&home)?;
    assert!(
        journal
            .configure(&home, Some(parent), std::slice::from_ref(&music))
            .is_err()
    );
    assert!(!music.join("backups").exists());

    // Valid external folder is accepted, then later adding a music root that
    // contains it is rejected by both root-change and pre-write checks.
    let external = root.join("external");
    fs::create_dir_all(&external)?;
    journal.configure(&home, Some(external.clone()), std::slice::from_ref(&music))?;
    assert!(journal.check_folder_if_reachable(std::slice::from_ref(&external)).is_err());
    assert!(journal.check_folder(std::slice::from_ref(&external)).is_err());
    Ok(())
}

fn minimal_wav(payload: &[u8]) -> Vec<u8> {
    let mut wav = Vec::with_capacity(44 + payload.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + payload.len()) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    wav.extend_from_slice(payload);
    wav
}

#[test]
fn verified_saves_release_only_the_new_backup() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let song = temp.path().join("song.wav");
    let journal = Journal::open(&temp.path().join("home"))?;
    fs::write(&song, minimal_wav(b"original"))?;
    let edit = |tmp: &Path| {
        fs::write(tmp, minimal_wav(b"new-data"))?;
        tags::read(tmp, false)
    };
    journal.save(&song, &tags::stamp(&song)?, edit)?;
    assert_eq!(fs::read(&song)?, minimal_wav(b"new-data"));
    assert_eq!(journal.status(Some(&song))?.pending, 0);
    assert!(journal.latest(&song)?.is_none());
    assert_eq!(fs::read_dir(&journal.folder)?.count(), 0);
    journal.replace(&song, &tags::stamp(&song)?, edit)?;
    let prior = journal.latest(&song)?.unwrap().copy.path;
    journal.save(&song, &tags::stamp(&song)?, edit)?;
    assert!(prior.exists());
    assert_eq!(fs::read_dir(&journal.folder)?.count(), 1);
    Ok(())
}

#[test]
fn consecutive_double_restore_undoes_first_restore() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let home = root.join("home");
    let song = root.join("song.wav");
    let v1 = minimal_wav(b"version-1-samples");
    let v2 = minimal_wav(b"version-2-samples");
    fs::write(&song, &v1)?;
    let journal = Journal::open(&home)?;

    let saved = journal.replace(&song, &tags::stamp(&song)?, |tmp| {
        fs::write(tmp, &v2)?;
        tags::read(tmp, false)
    })?;
    let first_backup = journal.status(Some(&song))?.current.unwrap().copy.path;
    let restored_1 = journal.restore(&song, &saved.stamp, &first_backup)?;
    assert_eq!(fs::read(&song)?, v1);
    assert_ne!(restored_1.stamp, saved.stamp);

    // Reusing the stale first_backup path must fail.
    assert!(
        journal
            .restore(&song, &restored_1.stamp, &first_backup)
            .is_err()
    );

    // Refreshing status (as UI does on stamp change) yields the rotated backup
    // containing version-2, so a second restore cleanly undoes the first.
    let second_backup = journal.status(Some(&song))?.current.unwrap().copy.path;
    assert_ne!(second_backup, first_backup);
    let restored_2 = journal.restore(&song, &restored_1.stamp, &second_backup)?;
    assert_eq!(fs::read(&song)?, v2);
    assert_ne!(restored_2.stamp, restored_1.stamp);
    Ok(())
}
