//! Capability matrix for the synthetic fixtures in this module and roundtrip.
//! All nine encoded extensions exercise title, independent artists, track,
//! multiline lyrics, cover add/remove and byte-for-byte journal restoration.
//!
//! Extension    Editable primary     Read-only fallback / verification boundary
//! mp3          ID3v2.3/4            ID3v1, APE and trailing bytes retained
//! wav          ID3v2                RIFF INFO, all non-ID3 chunks retained
//! aif, aiff    ID3v2                AIFF text, all non-ID3 chunks retained
//! flac         Vorbis comments      STREAMINFO and encoded frames retained
//! ogg, opus    Vorbis comments      single stream, non-comment packets and EOS
//! m4a          MP4 ilst             untyped covers, mdat only for media integrity
//! wv           APEv2                native binary covers, encoded stream retained
//! ape          APEv2                header fixture only, no decoder acceptance
//!
//! Edits can normalize native encodings and padding. The string contract uses
//! LF for artist, album artist, composer, lyricist and genre lists only. An
//! embedded LF in a list element, ambiguous scalar duplicates, a legacy value
//! resurfacing on deletion, or unrepresentable number pairs can prevent edits.
//! Native extras are compared as exposed by Lofty, not as raw tag bytes.
use super::{make_cover_png, tags, write_synthetic_wav};
use anyhow::Result;
use lofty::{
    config::WriteOptions,
    picture::{Picture, PictureType},
    prelude::*,
    tag::{Tag, TagType},
};
use std::{fs, io::Cursor};

#[test]
fn artist_photos_are_independent_of_cover_and_each_other() -> Result<()> {
    use tags::portraits::PortraitEdit;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("duet.wav");
    write_synthetic_wav(&file, "标题", "甲", None)?;
    let cover = tags::artwork(&make_cover_png(1)?)?;
    let photo = |index, name: &str, data: String| PortraitEdit {
        index,
        kind: 8,
        description: name.into(),
        data,
    };
    let first = tags::artwork(&make_cover_png(2)?)?;
    let second = tags::artwork(&make_cover_png(3)?)?;
    let saved = tags::edit_with_photos(
        &file,
        &tags::Fields::from([("artist".into(), "甲\n乙".into())]),
        Some(&cover),
        &[
            photo(None, "甲", first.clone()),
            photo(None, "乙", second.clone()),
        ],
    )?;
    assert_eq!(
        saved
            .artist_photos
            .iter()
            .map(|p| p.description.as_str())
            .collect::<Vec<_>>(),
        ["甲", "乙"]
    );
    assert_eq!(
        tags::read_summary(&file)?.0.artist_photos,
        saved.artist_photos
    );
    assert_eq!(
        tags::portraits::read(&file, &saved.stamp, 1, false, None)?,
        second.as_bytes()
    );
    assert!(!tags::portraits::read(&file, &saved.stamp, 0, true, None)?.is_empty());
    let updated = tags::edit_with_photos(
        &file,
        &tags::Fields::new(),
        None,
        &[
            photo(Some(0), "", String::new()),
            photo(Some(1), "", first.clone()),
        ],
    )?;
    assert_eq!(updated.artist_photos, saved.artist_photos[1..]);
    assert_eq!(updated.fields["artist"], "甲\n乙");
    assert_eq!(updated.cover, cover);
    assert_eq!(
        tags::portraits::read(&file, &updated.stamp, 0, false, None)?,
        first.as_bytes()
    );
    assert!(tags::portraits::read(&file, &saved.stamp, 0, false, None).is_err());
    let hint = |i: usize| Some(("甲\n乙".to_owned(), saved.artist_photos[i].clone()));
    // The second singer moved to slot zero. The old first singer must never
    // display that image, and full-resolution reads still require a fresh stamp.
    assert_eq!(
        tags::portraits::read(&file, &saved.stamp, 1, true, hint(1))?,
        tags::thumbnail_from_data_url(&first)?
    );
    assert!(tags::portraits::read(&file, &saved.stamp, 0, true, hint(0)).is_err());
    assert!(tags::portraits::read(&file, &saved.stamp, 1, false, hint(1)).is_err());
    let other = Some(("其他".to_owned(), saved.artist_photos[1].clone()));
    assert!(tags::portraits::read(&file, &saved.stamp, 1, true, other).is_err());
    Ok(())
}

#[test]
fn values_totals_and_artwork() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("signal.wav");
    write_synthetic_wav(&file, "标题", "初始", None)?;
    let mut tag = lofty::read_from_path(&file)?.primary_tag().unwrap().clone();
    tag.set_track(1);
    tag.set_track_total(12);
    tag.set_disk(1);
    tag.set_disk_total(2);
    for (i, kind) in [
        PictureType::CoverBack,
        PictureType::CoverFront,
        PictureType::Other,
    ]
    .into_iter()
    .enumerate()
    {
        let mut pic = Picture::from_reader(&mut Cursor::new(make_cover_png(i as u8)?))?;
        pic.set_pic_type(kind);
        tag.push_picture(pic);
    }
    tag.save_to_path(&file, WriteOptions::default())?;
    let patch = tags::Fields::from([
        ("artist".into(), "甲\n乙".into()),
        ("albumArtist".into(), "丙\n丁".into()),
        ("composer".into(), "A\nB".into()),
        ("genre".into(), "Rock\nJazz".into()),
        ("lyricist".into(), "一\n二".into()),
        ("track".into(), "3".into()),
        ("disc".into(), "2".into()),
        ("comment".into(), "行1\n行2".into()),
        ("lyrics".into(), "合成\n文本".into()),
    ]);
    let cover = tags::artwork(&make_cover_png(3)?)?;
    tags::edit(&file, &patch, Some(&cover))?;
    let result = lofty::read_from_path(&file)?;
    let updated = result.primary_tag().unwrap();
    assert_eq!(
        updated
            .get_strings(ItemKey::TrackArtist)
            .collect::<Vec<_>>(),
        ["甲", "乙"]
    );
    assert_eq!(
        updated.get_strings(ItemKey::Comment).collect::<Vec<_>>(),
        ["行1\n行2"]
    );
    assert_eq!(updated.track_total(), Some(12));
    assert_eq!(updated.disk_total(), Some(2));
    assert_eq!(updated.pictures()[1].data(), make_cover_png(3)?);
    let next = tags::edit(&file, &tags::Fields::new(), Some(""))?;
    assert_eq!(next.cover, tags::artwork(&make_cover_png(2)?)?);
    assert_eq!(
        lofty::read_from_path(&file)?
            .primary_tag()
            .unwrap()
            .pictures(),
        &[tag.pictures()[0].clone(), tag.pictures()[2].clone()]
    );
    Ok(())
}

#[test]
fn secondary_fallback_and_failed_delete() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mixed.wav");
    write_synthetic_wav(&path, "primary", "artist", None)?;
    let mut info = Tag::new(TagType::RiffInfo);
    info.insert_text(ItemKey::TrackTitle, "legacy".into());
    info.insert_text(ItemKey::AlbumTitle, "fallback".into());
    info.save_to_path(&path, WriteOptions::default())?;
    let summary = tags::read_summary(&path)?.0;
    assert_eq!(summary.fields["title"], "primary");
    assert_eq!(summary.fields["album"], "fallback");
    let changed = tags::edit(
        &path,
        &tags::Fields::from([("artist".into(), "new".into())]),
        None,
    )?;
    assert_eq!(changed.fields["album"], "fallback");
    let original = fs::read(&path)?;
    let journal = super::library::Library::with_paths(
        dir.path().join("settings.json"),
        dir.path().join("cache"),
        super::library::DEFAULT_MAX_BYTES,
    )
    .journal()?;
    let failure = journal.replace(&path, &changed.stamp, |tmp| {
        tags::edit(
            tmp,
            &tags::Fields::from([("title".into(), String::new())]),
            None,
        )
    });
    assert!(failure.err().unwrap().to_string().contains("title"));
    assert_eq!(original, fs::read(&path)?);
    Ok(())
}

#[test]
fn ape_descriptor_and_custom_item() -> Result<()> {
    use lofty::ape::{ApeItem, ApeTag};
    use lofty::tag::ItemValue;
    // Synthetic descriptor and header for tag I/O only, not decodable APE frames.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("header.ape");
    let mut header = vec![0u8; 256];
    header[..4].copy_from_slice(b"MAC ");
    header[4..6].copy_from_slice(&3990u16.to_le_bytes());
    header[8..12].copy_from_slice(&52u32.to_le_bytes());
    header[12..16].copy_from_slice(&24u32.to_le_bytes());
    header[56..60].copy_from_slice(&73728u32.to_le_bytes());
    header[60..64].copy_from_slice(&44100u32.to_le_bytes());
    header[64..68].copy_from_slice(&1u32.to_le_bytes());
    header[68..70].copy_from_slice(&16u16.to_le_bytes());
    header[70..72].copy_from_slice(&2u16.to_le_bytes());
    header[72..76].copy_from_slice(&44100u32.to_le_bytes());
    fs::write(&path, &header)?;
    let mut native = ApeTag::default();
    native.insert(ApeItem::new(
        "X-OPAQUE".into(),
        ItemValue::Binary(vec![1, 2, 3, 4]),
    )?);
    native.save_to_path(&path, WriteOptions::default())?;
    let result = tags::edit(
        &path,
        &tags::Fields::from([
            ("title".into(), "合成".into()),
            ("artist".into(), "一\n二".into()),
        ]),
        None,
    )?;
    assert_eq!(result.fields["title"], "合成");
    let bytes = fs::read(&path)?;
    assert!(bytes.starts_with(&header));
    assert!(
        bytes
            .windows(13)
            .any(|w| w == b"X-OPAQUE\0\x01\x02\x03\x04")
    );
    Ok(())
}

#[path = "../src-tauri/src/tags/audio.rs"]
mod audio;

#[test]
fn same_length_sample_damage_and_truncated_chunk() -> Result<()> {
    use lofty::file::FileType;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pcm.wav");
    write_synthetic_wav(&path, "one", "two", None)?;
    let original = audio::fingerprint(&path, FileType::Wav)?;
    let mut bytes = fs::read(&path)?;
    let offset = bytes.windows(4).position(|v| v == b"data").unwrap();
    bytes[offset + 8] ^= 1;
    fs::write(&path, &bytes)?;
    assert_ne!(original, audio::fingerprint(&path, FileType::Wav)?);
    bytes[offset + 4..offset + 8].fill(255);
    fs::write(&path, &bytes)?;
    assert!(audio::fingerprint(&path, FileType::Wav).is_err());
    Ok(())
}

#[test]
fn legacy_id3_and_private_frame() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mixed.mp3");
    // Three MPEG-1 Layer III frames at 128 kb/s, 44100 Hz, with empty side info.
    let mut frame = [0; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
    let mut bytes = frame.repeat(3);
    let mut legacy = [0; 128];
    legacy[..9].copy_from_slice(b"TAGlegacy");
    legacy[33..37].copy_from_slice(b"solo");
    legacy[93..97].copy_from_slice(b"2001");
    legacy[127] = 255;
    bytes.extend_from_slice(&legacy);
    fs::write(&path, &bytes)?;
    assert_eq!(tags::read(&path, false)?.fields["title"], "legacy");
    let private = b"PRIV\0\0\0\x08\0\0test\0\x01\x02\x03";
    let mut mixed = b"ID3\x04\0\0\0\0\0\x12".to_vec();
    mixed.extend_from_slice(private);
    mixed.extend_from_slice(&bytes);
    fs::write(&path, &mixed)?;
    let changed = tags::edit(
        &path,
        &tags::Fields::from([("title".into(), "新".into())]),
        None,
    )?;
    assert_eq!(changed.fields["artist"], "solo");
    let edited = fs::read(&path)?;
    assert!(edited.ends_with(&bytes));
    assert!(edited.windows(private.len()).any(|block| block == private));
    let mut duplicate = mixed[..28].to_vec();
    duplicate.extend_from_slice(&mixed);
    fs::write(&path, &duplicate)?;
    assert!(audio::fingerprint(&path, lofty::file::FileType::Mpeg).is_err());
    Ok(())
}

#[test]
fn damaged_cover_and_unrepresentable_input() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("damaged.wav");
    let broken = b"\x89PNG\r\n\x1a\nnot-a-png";
    write_synthetic_wav(&path, "one", "two", Some(broken))?;
    assert_eq!(
        tags::read(&path, false)?.cover_state,
        tags::CoverState::Unreadable
    );
    assert_eq!(
        tags::read_summary(&path)?.0.cover_state,
        tags::CoverState::Unreadable
    );
    for (name, value) in [
        ("track", "2/4"),
        ("artist", "one\n\ntwo"),
        ("title", "a\0b"),
        ("unknown", "x"),
    ] {
        let patch = tags::Fields::from([(name.into(), value.into())]);
        assert!(tags::edit(&path, &patch, None).is_err());
    }
    let replacement = tags::artwork(&make_cover_png(7)?)?;
    assert_eq!(
        tags::edit(&path, &tags::Fields::new(), Some(&replacement))?.cover,
        replacement
    );
    Ok(())
}
#[test]
#[ignore = "requires FFmpeg"]
fn portrait_formats() -> Result<()> {
    use tags::portraits::PortraitEdit;
    let dir = tempfile::tempdir()?;
    let cover = tags::artwork(&make_cover_png(1)?)?;
    let data = tags::artwork(&make_cover_png(2)?)?;
    for ext in ["mp3", "flac", "ogg", "opus", "aiff", "wv", "m4a"] {
        println!("{ext}");
        let path = dir.path().join(format!("signal.{ext}"));
        assert!(
            std::process::Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc",
                    "-t",
                    "1"
                ])
                .arg(&path)
                .status()?
                .success()
        );
        let edit = PortraitEdit {
            index: None,
            kind: 7,
            description: "甲".into(),
            data: data.clone(),
        };
        let result = tags::edit_with_photos(&path, &tags::Fields::new(), Some(&cover), &[edit]);
        if ext == "m4a" {
            assert!(result.is_err());
            continue;
        }
        let saved = result?;
        assert_eq!(saved.cover, cover);
        assert_eq!(saved.artist_photos[0].kind, 7);
        assert_eq!(
            tags::portraits::read(&path, &saved.stamp, 0, false, None)?,
            data.as_bytes()
        );
        let remove = PortraitEdit {
            index: Some(0),
            kind: 7,
            description: String::new(),
            data: String::new(),
        };
        let cleared = tags::edit_with_photos(&path, &tags::Fields::new(), None, &[remove])?;
        assert!(cleared.artist_photos.is_empty());
        assert_eq!(cleared.cover, cover);
    }
    Ok(())
}
