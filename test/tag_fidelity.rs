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
