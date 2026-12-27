use ItemKey::*;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use lofty::{
    config::WriteOptions,
    picture::{Picture, PictureType},
    prelude::*,
    tag::{Tag, TagType},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Cursor, path::Path, time::UNIX_EPOCH};

pub type Fields = BTreeMap<String, String>;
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
    pub cover: String,
    #[serde(rename = "coverState", default)]
    pub cover_state: CoverState,
    pub seconds: u64,
    pub bitrate: u32,
    pub hz: u32,
    pub size: u64,
    pub embedded: bool,
}

pub fn stamp(path: &Path) -> Result<String> {
    let m = path.metadata()?;
    Ok(format!(
        "{}-{}",
        m.len(),
        m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos()
    ))
}
fn read_tag(path: &Path) -> Result<(Tag, lofty::properties::FileProperties)> {
    let file = lofty::read_from_path(path)?;
    let tag = file
        .primary_tag()
        .cloned()
        .unwrap_or_else(|| Tag::new(file.primary_tag_type()));
    Ok((tag, file.properties().clone()))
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
pub fn jpeg_data_url(bytes: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes))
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

fn thumbnail(bytes: &[u8]) -> Result<String> {
    Ok(jpeg_data_url(&thumbnail_bytes(bytes)?))
}

pub fn read_summary(path: &Path) -> Result<(Track, Option<Vec<u8>>)> {
    let version = stamp(path)?;
    let (tag, p) = read_tag(path)?;
    let mut fields = Fields::new();
    let embedded = tag.get(key_for(&tag, Lyrics)).is_some();
    for (name, key) in KEYS {
        if matches!(key, Lyrics | Comment) {
            continue;
        }
        let value = tag
            .get_strings(key_for(&tag, key))
            .collect::<Vec<_>>()
            .join("\n");
        if !value.is_empty() {
            fields.insert(name.into(), value);
        }
    }
    let (cover, cover_state, thumb) = match picture_index(&tag) {
        None => (String::new(), CoverState::None, None),
        Some(i) => match thumbnail_bytes(tag.pictures()[i].data()) {
            Ok(jpeg) => (jpeg_data_url(&jpeg), CoverState::Ready, Some(jpeg)),
            Err(_) => (String::new(), CoverState::Unreadable, None),
        },
    };
    Ok((
        Track {
            path: path.to_string_lossy().into_owned(),
            fields,
            cover,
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

pub fn read(path: &Path, summary: bool) -> Result<Track> {
    if summary {
        return read_summary(path).map(|(track, _)| track);
    }
    let version = stamp(path)?;
    let (tag, p) = read_tag(path)?;
    let mut fields = Fields::new();
    let embedded = tag.get(key_for(&tag, Lyrics)).is_some();
    for (name, key) in KEYS {
        let value = tag
            .get_strings(key_for(&tag, key))
            .collect::<Vec<_>>()
            .join("\n");
        if !value.is_empty() {
            fields.insert(name.into(), value);
        }
    }
    let (cover, cover_state) = match picture_index(&tag) {
        None => (String::new(), CoverState::None),
        Some(i) => match artwork(tag.pictures()[i].data()) {
            Ok(url) => (url, CoverState::Ready),
            Err(_) => (String::new(), CoverState::Unreadable),
        },
    };
    Ok(Track {
        path: path.to_string_lossy().into_owned(),
        fields,
        cover,
        cover_state,
        stamp: version,
        seconds: p.duration().as_secs(),
        bitrate: p.audio_bitrate().unwrap_or_default(),
        hz: p.sample_rate().unwrap_or_default(),
        size: path.metadata()?.len(),
        embedded,
    })
}

pub fn write(path: &Path, expected: &str, patch: &Fields, cover: Option<&str>) -> Result<Track> {
    ensure!(stamp(path)? == expected, "文件已在其他地方修改，请重新扫描");
    ensure!(!path.metadata()?.permissions().readonly(), "文件为只读");
    let dir = path.parent().context("没有上级文件夹")?;
    let tmp = tempfile::Builder::new()
        .prefix(".discarium-")
        .suffix(&format!(
            ".{}",
            path.extension().unwrap_or_default().to_string_lossy()
        ))
        .tempfile_in(dir)?
        .into_temp_path();
    fs::copy(path, &tmp)?;
    let (mut tag, _) = read_tag(&tmp)?;
    for (name, value) in patch {
        let key = KEYS.iter().find(|(n, _)| n == name).context("未知标签")?.1;
        let actual = key_for(&tag, key);
        tag.remove_key(actual);
        if !value.is_empty() {
            ensure!(
                tag.insert_text(actual, value.clone()),
                "文件格式不支持 {name}"
            );
        }
    }
    if let Some(data) = cover {
        if let Some(index) = picture_index(&tag) {
            tag.remove_picture(index);
        }
        if !data.is_empty() {
            let bytes = STANDARD.decode(data.split_once(',').context("封面数据错误")?.1)?;
            thumbnail(&bytes)?;
            let mut pic = Picture::from_reader(&mut Cursor::new(bytes))?;
            pic.set_pic_type(PictureType::CoverFront);
            tag.push_picture(pic);
        }
    }
    tag.save_to_path(&tmp, WriteOptions::default())?;
    let mut verified = read(&tmp, false)?;
    for (name, value) in patch {
        ensure!(
            verified
                .fields
                .get(name)
                .map(String::as_str)
                .unwrap_or_default()
                == value,
            "{name} 回读不一致，请检查格式。未写入原文件"
        );
    }
    if let Some(data) = cover {
        ensure!(verified.cover == data, "封面回读不一致，未写入原文件")
    }
    ensure!(stamp(path)? == expected, "原文件已变化，请重新扫描");
    // Keep the original independently recoverable even if a future decoder drops unknown frames.
    let mut backup = path.as_os_str().to_owned();
    backup.push(format!(".{expected}.discarium.bak"));
    fs::hard_link(path, &backup)
        .or_else(|_| {
            let mut out = fs::File::create_new(&backup)?;
            std::io::copy(&mut fs::File::open(path)?, &mut out)?;
            out.sync_all()
        })
        .context("备份失败，未写入原文件")?;
    tmp.persist(path)?;
    verified.path = path.to_string_lossy().into_owned();
    verified.stamp = stamp(path)?;
    Ok(verified)
}
