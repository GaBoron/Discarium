use super::*;
use std::borrow::Cow;

const KINDS: [PictureType; 3] = [
    PictureType::Artist,
    PictureType::LeadArtist,
    PictureType::Band,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Portrait {
    pub kind: u8,
    pub description: String,
}

#[derive(Deserialize)]
pub struct PortraitEdit {
    pub index: Option<usize>,
    pub kind: u8,
    pub description: String,
    pub data: String,
}

fn pictures(tag: &Tag) -> Vec<Cow<'_, Picture>> {
    if tag.tag_type() == TagType::Ape {
        let native = ApeTag::from(tag.clone());
        return KINDS
            .iter()
            .filter_map(|kind| {
                let key = kind.as_ape_key()?;
                let bytes = native.get(key)?.value().binary()?;
                Picture::from_ape_bytes(key, bytes).ok().map(Cow::Owned)
            })
            .collect();
    }
    tag.pictures()
        .iter()
        .filter(|p| KINDS.contains(&p.pic_type()))
        .map(Cow::Borrowed)
        .collect()
}

fn source<'a>(tags: &[&'a Tag]) -> Vec<Cow<'a, Picture>> {
    tags.iter()
        .map(|t| pictures(t))
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

pub(super) fn descriptions(tags: &[&Tag]) -> Vec<Portrait> {
    source(tags)
        .iter()
        .map(|p| Portrait {
            kind: p.pic_type().as_u8(),
            description: p.description().unwrap_or_default().to_owned(),
        })
        .collect()
}

pub fn read(
    path: &Path,
    expected: &str,
    index: usize,
    small: bool,
    hint: Option<(String, Portrait)>,
) -> Result<Vec<u8>> {
    let current = stamp(path)?;
    let stale = current != expected;
    ensure!(!stale || (small && hint.is_some()), "文件已变化");
    let file = lofty::read_from_path(path)?;
    ensure!(stamp(path)? == current, "读取时文件已变化");
    let tags = ordered(&file);
    let pics = source(&tags);
    // A stale index can point at a different singer. Only a display thumbnail
    // may follow a unique picture with the same credit, kind and description.
    let picture = if stale {
        let (artist, photo) = hint.context("文件已变化")?;
        ensure!(
            fields(&tags, true).get("artist") == Some(&artist),
            "文件已变化"
        );
        let mut matches = pics.iter().filter(|p| {
            p.pic_type().as_u8() == photo.kind
                && p.description().unwrap_or_default() == photo.description
        });
        let found = matches.next().context("没有艺术家图片")?;
        ensure!(matches.next().is_none(), "艺术家图片已变化");
        found
    } else {
        pics.get(index).context("没有艺术家图片")?
    };
    let bytes = picture.data();
    if small {
        thumbnail_bytes(bytes)
    } else {
        Ok(artwork(bytes)?.into_bytes())
    }
}

pub(super) fn patch(tag: &mut Tag, others: &[Tag], edits: &[PortraitEdit]) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    ensure!(
        matches!(
            tag.tag_type(),
            TagType::Id3v2 | TagType::VorbisComments | TagType::Ape
        ),
        "此格式不支持独立的艺术家图片"
    );
    let originals = pictures(tag);
    ensure!(
        !originals.is_empty() || others.iter().all(|t| pictures(t).is_empty()),
        "艺术家图片位于只读的次要标签中"
    );
    let mut changes = std::collections::BTreeMap::new();
    let mut additions = Vec::new();
    for edit in edits {
        if let Some(index) = edit.index {
            let original = originals.get(index).context("艺术家图片已变化")?;
            let replacement = if edit.data.is_empty() {
                None
            } else {
                let mut p = decode_cover(&edit.data)?;
                p.set_pic_type(original.pic_type());
                p.set_description(original.description().map(str::to_owned));
                Some(p)
            };
            ensure!(
                changes.insert(index, replacement).is_none(),
                "重复修改艺术家图片"
            );
        } else {
            ensure!(!edit.description.contains('\0'), "歌手名称包含空字符");
            let mut p = decode_cover(&edit.data)?;
            let kind = PictureType::from_u8(edit.kind);
            ensure!(KINDS.contains(&kind), "无效的艺术家图片类型");
            p.set_pic_type(kind);
            if !edit.description.is_empty() {
                p.set_description(Some(edit.description.clone()));
            }
            additions.push(p);
        }
    }
    if tag.tag_type() == TagType::Ape {
        let mut native = ape_companion(tag);
        for (index, replacement) in changes {
            let kind = originals[index].pic_type();
            let key = kind.as_ape_key().unwrap();
            native.remove(key);
            if let Some(p) = replacement {
                native.insert(ApeItem::new(
                    key.into(),
                    ItemValue::Binary(p.as_ape_bytes()),
                )?);
            }
        }
        for p in additions {
            let kind = p.pic_type();
            let key = kind.as_ape_key().unwrap();
            ensure!(
                native.get(key).is_none(),
                "APEv2 只能保存一张同类型艺术家图片"
            );
            native.insert(ApeItem::new(
                key.into(),
                ItemValue::Binary(p.as_ape_bytes()),
            )?);
        }
        restore_ape(tag, native);
        return Ok(());
    }
    // Resolve photo ordinals independently of front cover changes, then remove from the end.
    let slots: Vec<_> = tag
        .pictures()
        .iter()
        .enumerate()
        .filter(|(_, p)| KINDS.contains(&p.pic_type()))
        .map(|(i, _)| i)
        .collect();
    for (index, replacement) in changes.into_iter().rev() {
        if let Some(p) = replacement {
            tag.set_picture(slots[index], p);
        } else {
            tag.remove_picture(slots[index]);
        }
    }
    for p in additions {
        tag.push_picture(p);
    }
    Ok(())
}
