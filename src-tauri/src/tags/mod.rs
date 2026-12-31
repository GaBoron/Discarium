mod audio;
pub mod portraits;
use ItemKey::*;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use lofty::{
    ape::{ApeItem, ApeTag},
    config::{ParseOptions, ParsingMode, WriteOptions},
    file::{FileType, TaggedFile},
    picture::{Picture, PictureType},
    prelude::*,
    probe::Probe,
    tag::{ItemValue, Tag, TagItem, TagType},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Cursor, path::Path, time::UNIX_EPOCH};

pub type Fields = BTreeMap<String, String>;
const GAIN_KEYS: [(&str, ItemKey); 4] = [
    ("trackGain", ReplayGainTrackGain),
    ("trackPeak", ReplayGainTrackPeak),
    ("albumGain", ReplayGainAlbumGain),
    ("albumPeak", ReplayGainAlbumPeak),
];

pub fn gain_fields(path: &Path) -> Result<Fields> {
    let file = Probe::open(path)?
        .guess_file_type()?
        .options(ParseOptions::new().read_cover_art(false))
        .read()?;
    let tags = ordered(&file);
    let mut values = read_fields(&tags, GAIN_KEYS);
    if let Some(reference) = tags.iter().find_map(|tag| legacy_reference(tag)) {
        values.insert("reference".into(), reference);
    }
    Ok(values)
}

// Lofty keeps this nonstandard field in the native companion. Display it
// without converting a legacy SPL value to LUFS or rewriting it.
fn legacy_reference(tag: &Tag) -> Option<String> {
    use lofty::{
        id3::v2::{Frame, Id3v2Tag},
        mp4::{AtomData, AtomIdent, Ilst},
        ogg::tag::VorbisComments,
    };
    const KEY: &str = "REPLAYGAIN_REFERENCE_LOUDNESS";
    if !tag.has_format_specific_items() {
        return None;
    }
    let mut native = tag.clone();
    native.clear();
    match tag.tag_type() {
        TagType::VorbisComments => VorbisComments::from(native).get(KEY).map(str::to_owned),
        TagType::Ape => ApeTag::from(native)
            .get(KEY)?
            .value()
            .text()
            .map(str::to_owned),
        TagType::Id3v2 => Id3v2Tag::from(native)
            .into_iter()
            .find_map(|frame| match frame {
                Frame::UserText(text) if text.description.eq_ignore_ascii_case(KEY) => {
                    Some(text.content.to_string())
                }
                _ => None,
            }),
        TagType::Mp4Ilst => Ilst::from(native).into_iter().find_map(|atom| {
            if let AtomIdent::Freeform { mean, name } = atom.ident()
                && mean == "com.apple.iTunes"
                && name.eq_ignore_ascii_case(KEY)
                && let Some(AtomData::UTF8(value)) = atom.data().next()
            {
                return Some(value.clone());
            }
            None
        }),
        _ => None,
    }
}

const KEYS: [(&str, ItemKey); 14] = [
    ("title", TrackTitle),
    ("artist", TrackArtist),
    ("album", AlbumTitle),
    ("albumArtist", AlbumArtist),
    ("date", RecordingDate),
    ("genre", Genre),
    ("track", TrackNumber),
    ("disc", DiscNumber),
    ("composer", Composer),
    ("lyricist", Lyricist),
    ("language", Language),
    ("copyright", CopyrightMessage),
    ("comment", Comment),
    ("lyrics", Lyrics),
];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoverState {
    #[default]
    None,
    Ready,
    Unreadable,
    Pending,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Track {
    pub path: String,
    pub stamp: String,
    pub fields: Fields,
    // Read-only matching evidence. Keep it outside the editable tag set.
    #[serde(rename = "externalIds", default, skip_serializing_if = "Fields::is_empty")]
    pub external_ids: Fields,
    pub cover: String,
    #[serde(rename = "artistPhotos", default, skip_serializing_if = "Vec::is_empty")]
    pub artist_photos: Vec<portraits::Portrait>,
    #[serde(rename = "thumbKey", default, skip_serializing_if = "Option::is_none")]
    pub thumb_key: Option<String>,
    #[serde(rename = "coverState", default)]
    pub cover_state: CoverState,
    pub seconds: u64,
    pub bitrate: u32,
    pub hz: u32,
    pub size: u64,
    pub embedded: bool,
}

pub fn stamp(path: &Path) -> Result<String> {
    stamp_file(&fs::File::open(path)?)
}

pub fn stamp_file(file: &fs::File) -> Result<String> {
    let m = file.metadata()?;
    Ok(format!(
        "{}-{}-{}-{}",
        crate::owned::change_time(file)?,
        crate::owned::identity(file)?,
        m.len(),
        m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos()
    ))
}
// Only the native primary container is edited. Legacy containers supply missing
// fields individually, with ID3v1 last even when it occurs first on disk.
fn ordered(file: &TaggedFile) -> Vec<&Tag> {
    let mut tags: Vec<_> = file.tags().iter().collect();
    tags.sort_by_key(|t| match t.tag_type() {
        kind if kind == file.primary_tag_type() => 0,
        TagType::Id3v2 => 1,
        TagType::Ape => 2,
        TagType::Id3v1 => 4,
        _ => 3,
    });
    tags
}

fn fields(tags: &[&Tag], summary: bool) -> Fields {
    let keys = KEYS
        .into_iter()
        .filter(|(_, key)| !summary || !matches!(key, Lyrics | Comment));
    read_fields(tags, keys)
}

fn read_fields(tags: &[&Tag], keys: impl IntoIterator<Item = (&'static str, ItemKey)>) -> Fields {
    let mut fields = Fields::new();
    for (name, key) in keys {
        for tag in tags {
            let value = tag
                .get_strings(key_for(tag, key))
                .collect::<Vec<_>>()
                .join("\n");
            if !value.is_empty() {
                fields.insert(name.into(), value);
                break;
            }
        }
    }
    fields
}

fn key_for(tag: &Tag, key: ItemKey) -> ItemKey {
    if key == Lyrics
        && (tag.tag_type() == TagType::Id3v2
            || (tag.get(Lyrics).is_none() && tag.get(UnsyncLyrics).is_some()))
    {
        UnsyncLyrics
    } else {
        key
    }
}
fn picture_index(tag: &Tag) -> Option<usize> {
    tag.pictures()
        .iter()
        .position(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| {
            tag.pictures()
                .iter()
                .position(|p| p.pic_type() == PictureType::Other)
        })
}
pub fn artwork(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= 16 * 1024 * 1024, "封面超过 16 MB");
    let mime = match image::guess_format(bytes)? {
        image::ImageFormat::Jpeg => "jpeg",
        image::ImageFormat::Png => "png",
        image::ImageFormat::WebP => "webp",
        _ => anyhow::bail!("请选择 JPG、PNG 或 WebP"),
    };
    Ok(format!(
        "data:image/{mime};base64,{}",
        STANDARD.encode(bytes)
    ))
}

pub fn thumbnail_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let img = reader.decode()?.thumbnail(96, 96).to_rgb8();
    let mut data = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 83).encode_image(&img)?;
    Ok(data)
}

pub fn thumbnail_from_data_url(data: &str) -> Result<Vec<u8>> {
    let bytes = STANDARD.decode(data.split_once(',').context("封面数据错误")?.1)?;
    thumbnail_bytes(&bytes)
}

// Lofty keeps APE pictures as native binary items, outside Tag::pictures.
// The filename before the NUL belongs to the cover, not to its image bytes.
const APE_FRONT: &str = "Cover Art (Front)";
const APE_OTHER: &str = "Cover Art (Other)";

fn ape_cover(tag: &ApeTag) -> Option<&ApeItem> {
    tag.get(APE_FRONT).or_else(|| tag.get(APE_OTHER))
}

fn selected(tag: &Tag) -> Option<std::borrow::Cow<'_, [u8]>> {
    if tag.tag_type() == TagType::Ape {
        let native = ApeTag::from(tag.clone());
        let item = ape_cover(&native)?;
        let bytes = item.value().binary().unwrap_or_default();
        let data = bytes.splitn(2, |&b| b == 0).nth(1).unwrap_or_default();
        return Some(data.to_vec().into());
    }
    picture_index(tag).map(|i| tag.pictures()[i].data().into())
}

fn describe(
    path: &Path,
    version: String,
    file: &TaggedFile,
    summary: bool,
    validated_cover: Option<&str>,
) -> Result<(Track, Option<Vec<u8>>)> {
    let tags = ordered(file);
    let p = file.properties();
    let embedded = tags.iter().any(|tag| tag.contains(key_for(tag, Lyrics)));
    let picture = tags.iter().find_map(|tag| selected(tag));
    let (cover, cover_state, thumb) = match picture {
        None => (String::new(), CoverState::None, None),
        // The scanner already decoded this exact file version. Opening the
        // editor only needs the original image, not another resized JPEG.
        Some(pic) if !summary && validated_cover == Some(version.as_str()) => match artwork(&pic) {
            Ok(url) => (url, CoverState::Ready, None),
            Err(_) => (String::new(), CoverState::Unreadable, None),
        },
        Some(pic) => match thumbnail_bytes(&pic).and_then(|jpeg| {
            if summary {
                Ok((String::new(), Some(jpeg)))
            } else {
                Ok((artwork(&pic)?, None))
            }
        }) {
            Ok((url, bytes)) => (url, CoverState::Ready, bytes),
            Err(_) => (String::new(), CoverState::Unreadable, None),
        },
    };
    let mut external_ids = Fields::new();
    if !summary && let Some(tag) = file.primary_tag() {
        for (name, key) in [("isrc", Isrc), ("mbRecordingId", MusicBrainzRecordingId)] {
            let mut values = tag.get_strings(key).map(str::trim).filter(|v| !v.is_empty());
            if let Some(first) = values.next() && values.all(|value| value == first) {
                external_ids.insert(name.into(), first.into());
            }
        }
    }
    Ok((
        Track {
            path: path.to_string_lossy().into_owned(),
            fields: fields(&tags, summary),
            external_ids,
            artist_photos: portraits::descriptions(&tags),
            cover,
            thumb_key: None,
            cover_state,
            stamp: version,
            seconds: p.duration().as_secs(),
            bitrate: p.audio_bitrate().unwrap_or_default(),
            hz: p.sample_rate().unwrap_or_default(),
            size: path.metadata()?.len(),
            embedded,
        },
        thumb,
    ))
}

pub fn read_summary(path: &Path) -> Result<(Track, Option<Vec<u8>>)> {
    describe(
        path,
        stamp(path)?,
        &lofty::read_from_path(path)?,
        true,
        None,
    )
}

pub fn read(path: &Path, summary: bool) -> Result<Track> {
    Ok(describe(
        path,
        stamp(path)?,
        &lofty::read_from_path(path)?,
        summary,
        None,
    )?
    .0)
}

pub fn read_editor(path: &Path, validated_cover: Option<&str>) -> Result<Track> {
    // A tagger can replace the file during parsing. Never pair old fields
    // with the stamp of a newer file, even if parsing happened to succeed.
    for _ in 0..2 {
        let version = stamp(path)?;
        let opened = lofty::read_from_path(path)
            .map_err(anyhow::Error::from)
            .and_then(|file| describe(path, version.clone(), &file, false, validated_cover));
        if stamp(path)? == version {
            return Ok(opened?.0);
        }
    }
    anyhow::bail!("读取时文件已变化")
}

fn patch_fields(tag: &mut Tag, patch: &Fields) -> Result<()> {
    for (name, value) in patch {
        let key = KEYS
            .iter()
            .chain(&GAIN_KEYS)
            .find(|(n, _)| n == name)
            .context("未知标签")?
            .1;
        let actual = key_for(tag, key);
        let multiple = matches!(key, TrackArtist | AlbumArtist | Genre | Composer | Lyricist);
        ensure!(!value.contains('\0'), "{name} 包含空字符");
        // A displayed newline in one existing value is indistinguishable from
        // two entries. Leave unchanged projections intact, including qualifiers.
        if tag.get_strings(actual).collect::<Vec<_>>().join("\n") == *value && !value.is_empty() {
            continue;
        }
        if multiple {
            ensure!(
                !tag.get_strings(actual).any(|v| v.contains('\n')),
                "{name} 含有无法区分的换行"
            );
        } else {
            ensure!(
                tag.get_items(actual).count() <= 1,
                "{name} 有多个条目，无法确定编辑目标"
            );
        }
        if key == Lyrics {
            ensure!(
                !(tag.contains(Lyrics) && tag.contains(UnsyncLyrics)),
                "存在多种歌词，无法确定编辑目标"
            );
        }
        let original = tag.get(actual).cloned();
        tag.remove_key(actual);
        if value.is_empty() {
            continue;
        }
        if matches!(key, TrackNumber | DiscNumber) {
            ensure!(
                value
                    .parse::<u32>()
                    .is_ok_and(|n| n > 0 && n.to_string() == *value),
                "{name} 请输入正整数，总数将单独保留"
            );
        }
        for part in value.splitn(if multiple { usize::MAX } else { 1 }, '\n') {
            ensure!(!part.is_empty(), "{name} 含有空条目");
            let mut item = TagItem::new(actual, ItemValue::Text(part.into()));
            if let Some(old) = &original {
                item.set_lang(*old.lang());
                item.set_description(old.description().into());
            }
            ensure!(tag.push(item), "文件格式不支持 {name}");
        }
    }
    Ok(())
}

fn decode_cover(data: &str) -> Result<Picture> {
    ensure!(data.len() <= 23_000_000, "封面超过 16 MB");
    let bytes = STANDARD.decode(data.split_once(',').context("封面数据错误")?.1)?;
    ensure!(artwork(&bytes)? == data, "封面数据错误");
    thumbnail_bytes(&bytes)?;
    Ok(Picture::from_reader(&mut Cursor::new(bytes))?)
}

fn ape_companion(tag: &Tag) -> ApeTag {
    let mut companion = tag.clone();
    companion.clear();
    ApeTag::from(companion)
}

fn restore_ape(tag: &mut Tag, native: ApeTag) {
    let mut updated = Tag::from(native);
    for item in tag.items() {
        updated.push_unchecked(item.clone());
    }
    *tag = updated;
}

fn patch_cover(tag: &mut Tag, data: &str) -> Result<()> {
    if tag.tag_type() == TagType::Ape {
        let mut native = ape_companion(tag);
        if let Some(item) = ape_cover(&native) {
            ensure!(item.value().binary().is_some(), "APEv2 封面不是二进制数据");
            let key = item.key().to_owned();
            native.remove(&key);
        }
        if !data.is_empty() {
            let picture = decode_cover(data)?;
            native.insert(ApeItem::new(
                APE_FRONT.into(),
                ItemValue::Binary(picture.as_ape_bytes()),
            )?);
        }
        restore_ape(tag, native);
        return Ok(());
    }
    let index = picture_index(tag);
    if data.is_empty() {
        if let Some(i) = index {
            tag.remove_picture(i);
        }
    } else {
        let mut pic = decode_cover(data)?;
        if tag.tag_type() != TagType::Mp4Ilst {
            pic.set_pic_type(PictureType::CoverFront);
        }
        tag.set_picture(index.unwrap_or(tag.pictures().len()), pic);
    }
    Ok(())
}

fn strict_read(path: &Path) -> Result<TaggedFile> {
    Ok(Probe::open(path)?
        .guess_file_type()?
        .options(ParseOptions::new().parsing_mode(ParsingMode::Strict))
        .read()?)
}

// clear() removes generic items and pictures but retains Lofty's native
// companion, including custom keys that never appear in Tag::items().
fn remainder(tag: &Tag) -> Result<Vec<u8>> {
    let mut native = tag.clone();
    native.clear();
    let mut bytes = Vec::new();
    native.dump_to(&mut bytes, WriteOptions::new().implicit_truncation(false))?;
    Ok(bytes)
}

fn verify_tag(expected: &Tag, actual: &Tag) -> Result<()> {
    // Different keys may move during serialization. Within a key, order,
    // multiplicity, language and description must survive.
    let mut keys = std::collections::HashSet::new();
    for item in expected.items().chain(actual.items()) {
        let key = item.key();
        if keys.insert(key) {
            ensure!(
                expected.get_items(key).eq(actual.get_items(key)),
                "{key:?} 回读不一致"
            );
        }
    }
    ensure!(
        expected.pictures() == actual.pictures(),
        "图片内容、类型或顺序发生变化"
    );
    ensure!(
        remainder(expected)? == remainder(actual)?,
        "自定义标签回读不一致"
    );
    Ok(())
}

#[cfg(test)]
pub fn edit(tmp: &Path, patch: &Fields, cover: Option<&str>) -> Result<Track> {
    edit_with_photos(tmp, patch, cover, &[])
}

pub fn edit_with_photos(
    tmp: &Path,
    patch: &Fields,
    cover: Option<&str>,
    photos: &[portraits::PortraitEdit],
) -> Result<Track> {
    let mut before = strict_read(tmp)?;
    // Lofty 0.26 buffers the complete file for these writers. Bound their
    // input while leaving its streaming splice paths available for large PCM.
    if matches!(
        before.file_type(),
        FileType::Mp4 | FileType::Opus | FileType::Vorbis | FileType::Ape | FileType::WavPack
    ) {
        ensure!(
            tmp.metadata()?.len() <= 512 * 1024 * 1024,
            "此格式写入时需整文件载入，超过 512 MiB 暂不支持"
        );
    }
    let kind = before.primary_tag_type();
    let mut tag = before.remove(kind).unwrap_or_else(|| Tag::new(kind));
    patch_fields(&mut tag, patch)?;
    if let Some(data) = cover {
        ensure!(
            selected(&tag).is_some() || !before.tags().iter().any(|t| selected(t).is_some()),
            "所选封面位于只读的次要标签中"
        );
        patch_cover(&mut tag, data)?;
    }
    portraits::patch(&mut tag, before.tags(), photos)?;
    let media = audio::fingerprint(tmp, before.file_type())?;
    let mut options = WriteOptions::new()
        .implicit_truncation(false)
        .lossy_text_encoding(false);
    if before.file_type() == FileType::Wav {
        // Do not leave old ID3 bytes in a JUNK chunk when a tag shrinks.
        options = options.preferred_padding(0);
    }
    if kind == TagType::Ape {
        // Native merging packs repeated text into one NUL-delimited APE item.
        ApeTag::from(tag.clone()).save_to_path(tmp, options)?;
    } else {
        tag.save_to_path(tmp, options)?;
    }
    ensure!(
        media == audio::fingerprint(tmp, before.file_type())?,
        "音频数据发生变化，未写入原文件"
    );
    let after = strict_read(tmp)?;
    ensure!(before.file_type() == after.file_type(), "文件类型发生变化");
    let empty = Tag::new(kind);
    verify_tag(&tag, after.primary_tag().unwrap_or(&empty))?;
    ensure!(
        before.tags().len() == after.tags().iter().filter(|t| t.tag_type() != kind).count(),
        "标签容器数量发生变化"
    );
    for other in before.tags() {
        verify_tag(other, after.tag(other.tag_type()).context("次要标签丢失")?)?;
    }
    let verified = describe(tmp, stamp(tmp)?, &after, false, None)?.0;
    let gains = read_fields(&ordered(&after), GAIN_KEYS);
    for (name, value) in patch {
        ensure!(
            verified
                .fields
                .get(name)
                .or_else(|| gains.get(name))
                .map(String::as_str)
                .unwrap_or_default()
                == value,
            "{name} 回读不一致或仍有次要标签值，未写入原文件"
        );
    }
    // Removing just the selected picture may reveal another front or untyped picture.
    if let Some(data) = cover.filter(|data| !data.is_empty()) {
        ensure!(verified.cover == data, "封面回读不一致，未写入原文件")
    }
    Ok(verified)
}

/// Read only the matching inputs and selected fields. Presence is separate
/// from text so opaque tags and undecodable pictures aren't treated as gaps.
pub fn batch_snapshot(
    path: &Path,
    options: &discarium_batch::Options,
) -> Result<discarium_batch::Song> {
    let version = stamp(path)?;
    let file = lofty::read_from_path(path)?;
    let tags = ordered(&file);
    let mut song = discarium_batch::Song {
        path: path.to_str().context("路径编码无效")?.into(),
        stamp: version,
        seconds: file.properties().duration().as_secs(),
        ..Default::default()
    };
    for (name, key) in KEYS {
        if !tags.iter().any(|tag| tag.contains(key_for(tag, key))) {
            continue;
        }
        song.occupied.insert(name.into());
        if matches!(name, "artist" | "title" | "album")
            || (options.replace_existing && options.fields.contains(name))
        {
            for tag in &tags {
                let value = tag.get_strings(key_for(tag, key)).collect::<Vec<_>>().join("\n");
                if !value.is_empty() {
                    song.fields.insert(name.into(), value);
                    break;
                }
            }
        }
    }
    if let Some(tag) = file.primary_tag() {
        let mut values = tag.get_strings(Isrc).map(str::trim).filter(|v| !v.is_empty());
        if let Some(first) = values.next() && values.all(|value| value == first) {
            song.fields.insert("isrc".into(), first.into());
        }
    }
    if tags.iter().any(|tag| selected(tag).is_some()) {
        song.occupied.insert("cover".into());
    }
    ensure!(stamp(path)? == song.stamp, "读取时文件已变化");
    Ok(song)
}

pub fn batch_field(name: &str) -> bool {
    name == "cover" || KEYS.iter().any(|(k, _)| *k == name)
}
