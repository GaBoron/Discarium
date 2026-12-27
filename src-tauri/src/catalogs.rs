#[path = "indexes.rs"]
pub mod indexes;
#[path = "providers.rs"]
pub mod providers;
use crate::online::{Candidate, client, text};
use crate::tags::Fields;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::io::Read;

fn cover_url(raw: &str) -> String {
    reqwest::Url::parse(&raw.replacen("http:", "https:", 1))
        .ok()
        .filter(crate::online::allowed_cover)
        .map(String::from)
        .unwrap_or_default()
}

fn candidate(
    id: Option<u64>,
    title: String,
    artist: String,
    album: String,
    seconds: u64,
) -> Candidate {
    Candidate {
        credit: None,
        id: id.map(|n| n.to_string()),
        image: String::new(),
        seconds,
        fields: Fields::from([
            ("title".into(), title),
            ("artist".into(), artist),
            ("album".into(), album),
        ]),
    }
}
fn get(request: reqwest::blocking::RequestBuilder) -> Result<String> {
    let mut raw = String::new();
    request
        .send()?
        .error_for_status()?
        .take(8 * 1024 * 1024)
        .read_to_string(&mut raw)?;
    Ok(raw)
}
pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    match source {
        "AMLL" | "LunaBeat" => return indexes::search(query, source),
        "酷我音乐" | "MusicBrainz" | "LRCLIB" => {}
        _ => return providers::search(query, source),
    }
    let client = client()?;
    let request = match source {
        "酷我音乐" => client
            .get("https://search.kuwo.cn/r.s")
            .header("Referer", "https://www.kuwo.cn/")
            .query(&[
                ("all", query),
                ("ft", "music"),
                ("rformat", "json"),
                ("encoding", "utf8"),
                ("rn", "25"),
                ("pn", "0"),
                ("vipver", "1"),
                ("show_copyright_off", "1"),
                ("newsearch", "1"),
            ]),
        "LRCLIB" => client
            .get("https://lrclib.net/api/search")
            .query(&[("q", query)]),
        "MusicBrainz" => client
            .get("https://musicbrainz.org/ws/2/recording")
            .query(&[("query", query), ("fmt", "json"), ("limit", "25")]),
        _ => anyhow::bail!("未知平台"),
    };
    parse_search(&get(request)?, source)
}

// Kuwo can return a single-quoted object. Preserve apostrophes and escaped quotes inside strings.
fn kuwo_json(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut quote = None;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => {
                quote = Some(c);
                result.push('"');
            }
            (Some(delimiter), x) if x == delimiter => {
                quote = None;
                result.push('"');
            }
            (Some(_), '\\') => {
                if let Some(next) = chars.next() {
                    if next != '\'' {
                        result.push('\\');
                    }
                    result.push(next);
                }
            }
            (Some('\''), '"') => result.push_str("\\\""),
            _ => result.push(c),
        }
    }
    result
}

pub fn parse_search(raw: &str, source: &str) -> Result<Vec<Candidate>> {
    let data: Value = if source == "酷我音乐" {
        serde_json::from_str(&kuwo_json(raw))?
    } else {
        serde_json::from_str(raw)?
    };
    let items = match source {
        "酷我音乐" => &data["abslist"],
        "MusicBrainz" => &data["recordings"],
        _ => &data,
    }
    .as_array()
    .context("搜索服务没有返回曲目")?;
    let mut list = Vec::new();
    for item in items.iter().take(25) {
        let result = match source {
            "酷我音乐" => {
                let rid = text(&item["MUSICRID"]);
                let Some(id) = rid.trim_start_matches("MUSIC_").parse().ok() else {
                    continue;
                };
                let mut c = candidate(
                    Some(id),
                    text(&item["SONGNAME"]),
                    text(&item["ARTIST"]),
                    text(&item["ALBUM"]),
                    text(&item["DURATION"]).parse().unwrap_or_default(),
                );
                if let Some(path) = item["web_albumpic_short"].as_str() {
                    let suffix = path.strip_prefix("120/").unwrap_or(path);
                    if !suffix.is_empty() {
                        c.image = cover_url(&format!(
                            "https://img1.kuwo.cn/star/albumcover/500/{suffix}"
                        ));
                    }
                }
                if c.fields["title"].is_empty() {
                    c.fields.insert("title".into(), text(&item["NAME"]));
                }
                c
            }
            "MusicBrainz" => {
                let artist = item["artist-credit"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| text(&a["name"]) + &text(&a["joinphrase"]))
                    .collect::<String>();
                let mut c = candidate(
                    None,
                    text(&item["title"]),
                    artist,
                    text(&item["releases"][0]["title"]),
                    item["length"].as_u64().unwrap_or_default() / 1000,
                );
                c.fields
                    .insert("date".into(), text(&item["first-release-date"]));
                c
            }
            _ => candidate(
                item["id"].as_u64(),
                text(&item["trackName"]),
                text(&item["artistName"]),
                text(&item["albumName"]),
                item["duration"].as_f64().unwrap_or_default().round() as u64,
            ),
        };
        if !result.fields["title"].is_empty() {
            list.push(result);
        }
    }
    Ok(list)
}

pub fn lyrics(id: &str, source: &str) -> Result<String> {
    match source {
        "AMLL" | "LunaBeat" => return indexes::fetch(id, source),
        "网易云音乐" => return crate::online::lyrics(id.parse()?),
        "酷我音乐" | "LRCLIB" => {}
        _ => return providers::fetch(id, source),
    }
    let id: u64 = id.parse()?;
    let client = client()?;
    let request = match source {
        "酷我音乐" => client
            .get("https://m.kuwo.cn/newh5/singles/songinfoandlrc")
            .header("Referer", "https://www.kuwo.cn/")
            .query(&[("musicId", id), ("httpsStatus", 1)]),
        "LRCLIB" => client.get(format!("https://lrclib.net/api/get/{id}")),
        _ => anyhow::bail!("未知平台"),
    };
    parse_lyrics(&serde_json::from_str(&get(request)?)?, source)
}

pub fn parse_lyrics(json: &Value, source: &str) -> Result<String> {
    let lyrics = if source == "LRCLIB" {
        ["syncedLyrics", "plainLyrics"]
            .iter()
            .find_map(|key| json[key].as_str().filter(|v| !v.trim().is_empty()))
            .unwrap_or_default()
            .to_owned()
    } else {
        json["data"]["lrclist"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let seconds = row["time"]
                    .as_f64()
                    .or_else(|| row["time"].as_str()?.parse().ok())?;
                let words = row["lineLyric"].as_str()?.trim();
                if words.is_empty() || !seconds.is_finite() || seconds < 0.0 {
                    return None;
                }
                let ticks = (seconds * 100.0).round() as u64;
                Some(format!(
                    "[{:02}:{:02}.{:02}]{words}",
                    ticks / 6000,
                    ticks / 100 % 60,
                    ticks % 100
                ))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    ensure!(!lyrics.is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(lyrics)
}
