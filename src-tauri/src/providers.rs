#[path = "qq.rs"]
pub mod qq;
use super::{Candidate, candidate, client, cover_url, get, text};
use crate::online::{epoch_to_date, is_valid_isrc, parse_itunes_results};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    time::{SystemTime, UNIX_EPOCH},
};

const RED: &str = "Apple Music / lrc.red";
const UNISON: &str = "https://unison.betterlyrics.org";
const KUGOU_SEARCH_SALT: &str = "LnT6xpN3khm36zse0QzvmgTZ3waWdRSA";
const SODA_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 16_6 like Mac OS X) AppleWebKit/605.1.15 Version/16.6 Mobile/15E148 Safari/604.1";

fn json(request: RequestBuilder) -> Result<Value> {
    Ok(serde_json::from_str(&get(request)?)?)
}
fn number(v: &Value) -> u64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or_default()
        .round() as u64
}
fn artists(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|a| text(&a["name"]))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}
fn song(
    id: String,
    title: String,
    artist: String,
    album: String,
    seconds: u64,
) -> Option<Candidate> {
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let mut c = candidate(None, title, artist, album, seconds);
    c.id = Some(id);
    Some(c)
}

fn flatten_kugou<'a>(rows: &'a [Value], out: &mut Vec<&'a Value>) {
    for row in rows {
        out.push(row);
        for key in ["Grp", "grp", "group"] {
            if let Some(sub) = row[key].as_array() {
                flatten_kugou(sub, out);
            }
        }
    }
}

pub fn parse(data: &Value, source: &str) -> Result<Vec<Candidate>> {
    let rows = match source {
        RED => &data["hits"],
        "Unison" => &data["data"],
        "酷狗音乐" => &data["data"]["lists"],
        "QQ音乐" => return qq::parse(data),
        _ => bail!("未知平台"),
    };
    let arr = rows.as_array().context("搜索服务没有返回曲目")?;
    if source == "酷狗音乐" {
        let mut flat = Vec::new();
        flatten_kugou(arr, &mut flat);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for v in flat {
            let hash = text(&v["FileHash"]);
            if hash.is_empty() || !seen.insert(hash.clone()) {
                continue;
            }
            let singer = {
                let s = artists(&v["Singers"]);
                if s.is_empty() {
                    text(&v["SingerName"])
                } else {
                    s
                }
            };
            let secs = number(&v["Duration"]);
            let Some(mut c) = song(
                hash.clone(),
                text(&v["SongName"]),
                singer,
                text(&v["AlbumName"]),
                secs,
            ) else {
                continue;
            };
            c.external_ids.insert("kugouHash".into(), hash.clone());
            c.context.insert("hash".into(), hash);
            if secs > 0 {
                c.context.insert("durationMs".into(), (secs * 1000).to_string());
            }
            let audio_id = text(&v["ID"]);
            if !audio_id.is_empty() && audio_id != "0" {
                c.context.insert("albumAudioId".into(), audio_id);
            }
            let album_id = text(&v["AlbumID"]);
            if !album_id.is_empty() && album_id != "0" {
                c.context.insert("albumId".into(), album_id);
            }
            let date = text(&v["PublishDate"]);
            if !date.is_empty() {
                c.fields.insert("date".into(), date);
            }
            let lang = text(&v["trans_param"]["language"]);
            if !lang.is_empty() {
                c.fields.insert("language".into(), lang);
            }
            let union_cover = text(&v["trans_param"]["union_cover"]).replace("{size}", "800");
            c.image = cover_url(&union_cover);
            if c.image.is_empty() {
                c.image = ["AlbumImage", "Image"]
                    .iter()
                    .map(|key| cover_url(&text(&v[*key]).replace("{size}", "480")))
                    .find(|url| !url.is_empty())
                    .unwrap_or_default();
            }
            out.push(c);
            if out.len() >= 25 {
                break;
            }
        }
        return Ok(out);
    }

    Ok(arr
        .iter()
        .filter_map(|v| match source {
            RED => {
                let isrc = text(&v["isrc"]);
                let mut c = song(
                    isrc.clone(),
                    text(&v["title"]),
                    text(&v["artist"]),
                    text(&v["album"]),
                    number(&v["duration"]),
                )?;
                let upper = isrc.to_ascii_uppercase();
                if is_valid_isrc(&upper) {
                    c.external_ids.insert("isrc".into(), upper.clone());
                    c.context
                        .insert("sourceUrl".into(), format!("https://lrc.red/s/{upper}"));
                }
                let year = text(&v["year"]);
                if !year.is_empty() {
                    c.fields.insert("date".into(), year);
                }
                let explicit_cover = text(&v["cover"]);
                c.image = if !explicit_cover.is_empty() {
                    cover_url(&explicit_cover)
                } else if is_valid_isrc(&upper) {
                    cover_url(&format!("https://lrc.red/s/{upper}.webp"))
                } else {
                    String::new()
                };
                Some(c)
            }
            "Unison" => {
                let mut c = song(
                    text(&v["id"]),
                    text(&v["song"]),
                    text(&v["artist"]),
                    text(&v["album"]),
                    number(&v["duration"]),
                )?;
                let isrc = text(&v["isrc"]).to_ascii_uppercase();
                if is_valid_isrc(&isrc) {
                    c.external_ids.insert("isrc".into(), isrc);
                }
                let video = text(&v["videoId"]);
                let author = text(&v["submitter"]["displayName"]);
                let curator = text(&v["submitter"]["keyId"]);
                if !video.is_empty() {
                    c.context.insert("videoId".into(), video.clone());
                }
                if !author.is_empty() {
                    c.context.insert("submitterName".into(), author.clone());
                }
                if !curator.is_empty() {
                    c.context.insert("submitterKeyId".into(), curator.clone());
                }
                c.credit = Some(format!(
                    "Unison · {author} {UNISON}/song/{video} {UNISON}/curator/{curator}"
                ));
                let sync = text(&v["syncType"]).to_ascii_lowercase();
                c.quality_hint = match sync.as_str() {
                    "richsync" | "syllable" | "word" => Some("word".into()),
                    "linesync" | "line" | "synced" => Some("line".into()),
                    _ => None,
                };
                Some(c)
            }
            _ => None,
        })
        .take(25)
        .collect())
}

fn kugou_signed_search(http: &Client, query: &str) -> Result<Value> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    let mid = crate::codecs::md5_hex(now.as_bytes());
    let mut params = BTreeMap::from([
        ("appid", "3116".to_owned()),
        ("clienttime", now),
        ("clientver", "11070".to_owned()),
        ("dfid", "-".to_owned()),
        ("iscorrection", "1".to_owned()),
        ("keyword", query.to_owned()),
        ("mid", mid),
        ("page", "1".to_owned()),
        ("pagesize", "25".to_owned()),
        ("platform", "AndroidFilter".to_owned()),
        ("token", String::new()),
        ("userid", "0".to_owned()),
        ("uuid", "-".to_owned()),
    ]);
    let joined: String = params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let sig = crate::codecs::md5_hex(
        format!("{KUGOU_SEARCH_SALT}{joined}{KUGOU_SEARCH_SALT}").as_bytes(),
    );
    params.insert("signature", sig);
    let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let data = json(
        http.get("https://complexsearch.kugou.com/v2/search/song")
            .header("User-Agent", "Android14-1070-11070-201-0-SearchSong-wifi")
            .header("x-router", "complexsearch.kugou.com")
            .query(&pairs),
    )?;
    ensure!(
        data["status"] == 1 && data["error_code"].as_i64().unwrap_or(0) == 0,
        "酷狗搜索失败"
    );
    Ok(data)
}

pub(crate) fn soda(http: &Client, method: &str, id: &str) -> Result<Value> {
    let request = http
        .get(format!("https://beta-luna.douyin.com/luna/h5/{method}"))
        .query(&[("track_id", id), ("device_platform", "web")])
        .header("User-Agent", SODA_UA)
        .header("Accept", "application/json");
    let data = json(request)?;
    let status = data["status_code"]
        .as_i64()
        .or_else(|| data["status_info"]["status_code"].as_i64())
        .unwrap_or(0);
    ensure!(status == 0, "汽水音乐请求失败");
    Ok(data)
}

pub(crate) fn apply_soda_track_fields(v: &Value, c: &mut Candidate) {
    let date = epoch_to_date(
        v["publish_time"]
            .as_u64()
            .or_else(|| v["album"]["release_date"].as_u64()),
    );
    if !date.is_empty() {
        c.fields.insert("date".into(), date);
    }
    let team = if v["song_maker_team"].is_object() {
        &v["song_maker_team"]
    } else {
        &v["makerTeam"]
    };
    let composers = artists(&team["composers"]);
    if !composers.is_empty() {
        c.fields.insert("composer".into(), composers);
    }
    let lyricists = artists(&team["lyricists"]);
    if !lyricists.is_empty() {
        c.fields.insert("lyricist".into(), lyricists);
    }
    if let Some(tags) = v["tags"].as_array() {
        let mut by_cat: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for tag in tags {
            let cat = text(&tag["category"]["name"]).to_ascii_lowercase();
            let target = match cat.as_str() {
                "genre" => "genre",
                "language" => "language",
                "copyright" => "copyright",
                _ => continue,
            };
            for sub in ["first", "second"] {
                let name = text(&tag[sub]["name"]).trim().to_owned();
                if !name.is_empty() {
                    let entry = by_cat.entry(target).or_default();
                    if !entry.contains(&name) {
                        entry.push(name);
                    }
                }
            }
        }
        for (k, vals) in by_cat {
            if !vals.is_empty() {
                c.fields.insert(k.into(), vals.join("\n"));
            }
        }
    }
    let comment = {
        let a = text(&v["relation_media"]);
        if a.is_empty() {
            text(&v["relationMedia"])
        } else {
            a
        }
    };
    if !comment.is_empty() {
        c.fields.insert("comment".into(), comment);
    }
    let cover = &v["album"]["url_cover"];
    let base = text(&cover["urls"][0]);
    if !base.is_empty() {
        let raw_url = if !base.ends_with('/') {
            base
        } else {
            let uri = text(&cover["uri"]);
            let template = text(&cover["template_prefix"]);
            if !uri.is_empty()
                && !template.is_empty()
                && template
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                format!("{base}{uri}~{template}-resize:500:500.jpeg")
            } else {
                String::new()
            }
        };
        if !raw_url.is_empty() {
            let valid = cover_url(&raw_url);
            if !valid.is_empty() {
                c.image = valid;
            }
        }
    }
}

fn soda_search(http: &Client, q: &str) -> Result<Vec<Candidate>> {
    let search_id = uuid::Uuid::new_v4().to_string();
    let request = http
        .get("https://api.qishui.com/luna/pc/sug?aid=386088&device_platform=web&channel=pc_web&sug_scene=main")
        .header("User-Agent", SODA_UA)
        .header("Accept", "application/json")
        .query(&[("q", q), ("sug_search_id", search_id.as_str())]);
    let data = json(request)?;
    let mut seen = HashSet::new();
    let ids: Vec<String> = data["sugs"]
        .as_array()
        .context("汽水音乐没有返回曲目")?
        .iter()
        .filter(|v| v["content_type"] == "track")
        .map(|v| text(&v["entity"]["track"]["id"]))
        .filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .take(8)
        .collect();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = ids
            .into_iter()
            .map(|id| {
                scope.spawn(move || {
                    let data = soda(http, "track_v2", &id)?;
                    let v = &data["track"];
                    ensure!(text(&v["id"]) == id, "汽水音乐返回了其他版本");
                    let mut c = song(
                        id,
                        text(&v["name"]),
                        artists(&v["artists"]),
                        text(&v["album"]["name"]),
                        number(&v["duration"]) / 1000,
                    )
                    .context("无效曲目")?;
                    apply_soda_track_fields(v, &mut c);
                    Ok::<_, anyhow::Error>(c)
                })
            })
            .collect();
        let mut results = vec![];
        let mut failure = None;
        for job in jobs {
            match job.join().map_err(|_| anyhow::anyhow!("查询失败"))? {
                Ok(c) => results.push(c),
                Err(e) => failure = Some(e),
            }
        }
        if results.is_empty()
            && let Some(e) = failure
        {
            return Err(e);
        }
        Ok(results)
    })
}

pub fn parse_soda_share_html(html: &str) -> Result<String> {
    let marker = html.find("_ROUTER_DATA").context("未找到汽水分享页数据")?;
    let rest = &html[marker..];
    let brace_start = rest.find('{').context("未找到 JSON 起点")?;
    let bytes = rest[brace_start..].as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    let mut end = None;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let slice = &rest[brace_start..brace_start + end.context("JSON 未闭合")?];
    let data: Value = serde_json::from_str(slice)?;
    let sentences = data
        .pointer("/loaderData/track_page/audioWithLyricsOption/lyrics/sentences")
        .and_then(Value::as_array)
        .context("汽水分享页无歌词")?;
    let mut lines = Vec::new();
    for s in sentences {
        let start = s["startMs"].as_u64();
        let end_ms = s["endMs"].as_u64();
        let text_val: String = s["words"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|w| text(&w["text"]))
            .collect();
        if !text_val.trim().is_empty() {
            lines.push(crate::lyrics::Line {
                words: vec![crate::lyrics::Word {
                    text: text_val,
                    start,
                    end: end_ms,
                }],
                ..Default::default()
            });
        }
    }
    ensure!(!lines.is_empty(), "暂无可用歌词，请选择其他版本");
    crate::codecs::render_lossless(&lines, &[])
}

fn petit(http: &Client, pairs: &[(&str, &str)], lyrics_type: &str, max_count: &str) -> Result<String> {
    let mut form = vec![
        ("lyricsType", lyrics_type),
        ("sdkVer", "1.3.1"),
        ("userId", "0"),
        ("appName", "petitlyrics_android"),
        ("pkgName", "com.ca51.petitlyrics"),
        ("clientAppId", "p1110417"),
        ("terminalType", "10"),
        ("maxCount", max_count),
        ("index", "0"),
    ];
    form.extend_from_slice(pairs);
    get(http
        .post("https://p1.petitlyrics.com/api/GetPetitLyricsData.php")
        .form(&form))
}

fn child(node: roxmltree::Node, key: &str) -> String {
    node.children()
        .find(|n| n.has_tag_name(key))
        .and_then(|n| n.text())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub fn petit_search(xml: &str) -> Result<Vec<Candidate>> {
    let doc = roxmltree::Document::parse(xml)?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("song"))
        .filter_map(|n| {
            let mut c = song(
                child(n, "lyricsId"),
                child(n, "title"),
                child(n, "artist"),
                child(n, "album"),
                child(n, "duration").parse::<u64>().unwrap_or_default() / 1000,
            )?;
            let composer = child(n, "composer");
            if !composer.is_empty() {
                c.fields.insert("composer".into(), composer);
            }
            let writer = child(n, "writer");
            if !writer.is_empty() {
                c.fields.insert("lyricist".into(), writer);
            }
            let isrc = child(n, "isrc").to_ascii_uppercase();
            if is_valid_isrc(&isrc) {
                c.external_ids.insert("isrc".into(), isrc);
            }
            c.quality_hint = match child(n, "availableLyricsType").as_str() {
                "3" => Some("word".into()),
                "2" => Some("line".into()),
                "1" => Some("plain".into()),
                _ => None,
            };
            Some(c)
        })
        .take(20)
        .collect())
}

pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    let http = client()?;
    match source {
        "汽水音乐" => return soda_search(&http, query),
        "PetitLyrics" => {
            return petit_search(&petit(&http, &[("key_title", query)], "1", "20")?);
        }
        "QQ音乐" => return qq::search(&http, query),
        "酷狗音乐" => {
            if let Ok(data) = kugou_signed_search(&http, query)
                && let Ok(rows) = parse(&data, source)
                && !rows.is_empty()
            {
                return Ok(rows);
            }
            let request = http
                .get("https://songsearch.kugou.com/song_search_v2?page=1&pagesize=25")
                .query(&[("keyword", query)]);
            return parse(&json(request)?, source);
        }
        RED => {
            let primary = json(
                http.get("https://lrc.red/search.json")
                    .header("Accept", "application/json")
                    .query(&[("q", query)]),
            )
            .and_then(|d| parse(&d, RED));
            if let Ok(rows) = primary
                && !rows.is_empty()
            {
                return Ok(rows);
            }
            let itunes = json(
                http.get("https://itunes.apple.com/search").query(&[
                    ("term", query),
                    ("media", "music"),
                    ("entity", "song"),
                    ("country", "us"),
                    ("limit", "25"),
                ]),
            )?;
            return parse_itunes_results(&itunes, Some("itunes:"));
        }
        "Unison" => {
            let request = http
                .get(format!("{UNISON}/lyrics/search"))
                .header("Accept", "application/json")
                .query(&[("q", query)]);
            return parse(&json(request)?, source);
        }
        _ => bail!("未知平台"),
    }
}

fn decode(data: &str) -> Result<String> {
    let bytes = STANDARD.decode(data.split_whitespace().collect::<String>())?;
    Ok(String::from_utf8(bytes)?)
}

pub fn ttml(raw: String) -> Result<String> {
    let doc = roxmltree::Document::parse(&raw)?;
    ensure!(
        doc.root_element().has_tag_name("tt")
            && doc.descendants().any(|node| node.has_tag_name("p")),
        "无效 TTML"
    );
    Ok(raw)
}

pub fn parse_paxsenix_ttml(raw: &str) -> Result<String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed)?;
        ensure!(
            v["error"] != true && v["error"].as_str() != Some("true"),
            "暂无可用歌词，请选择其他版本"
        );
        let content = v["ttmlContent"]
            .as_str()
            .or_else(|| v["ttml"].as_str())
            .filter(|s| !s.trim().is_empty())
            .context("暂无可用歌词，请选择其他版本")?;
        return ttml(content.to_owned());
    }
    ttml(trimmed.to_owned())
}

pub fn parse_soda_seo_lyrics(v: &Value) -> Result<String> {
    let lyric_obj = if v
        .pointer("/seo_track/lyric/content")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
    {
        &v["seo_track"]["lyric"]
    } else {
        &v["lyric"]
    };
    let content = text(&lyric_obj["content"]);
    ensure!(!content.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    let mut lines = crate::codecs::parse_soda_lyrics(&content)?;
    ensure!(
        !crate::codecs::is_instrumental_lines(&lines),
        "这首歌是纯音乐"
    );
    let trans_raw = text(&lyric_obj["translations"]["cn"]);
    let trans_lines = (!trans_raw.trim().is_empty())
        .then(|| crate::codecs::parse_auto(&trans_raw).ok())
        .flatten();
    crate::codecs::merge_secondary_tracks(&mut lines, trans_lines.as_deref(), None);
    crate::codecs::render_lossless(&lines, &[])
}

pub fn parse_petit_lyrics_xml(raw: &str, id: &str, expect_sync: bool) -> Result<String> {
    let doc = roxmltree::Document::parse(raw)?;
    let row = doc
        .descendants()
        .find(|n| n.has_tag_name("song") && child(*n, "lyricsId") == id)
        .context("未找到匹配版本")?;
    let data = child(row, "lyricsData");
    ensure!(!data.is_empty(), "暂无可用歌词，请选择其他版本");
    let bytes = crate::codecs::decode_petitlyrics_bytes(&data)?;
    let text_utf8 = String::from_utf8(bytes).context("PetitLyrics 编码无效")?;
    if expect_sync {
        let lines = crate::codecs::parse_petitlyrics_wsy(&text_utf8)?;
        return crate::codecs::render_lossless(&lines, &[]);
    }
    ensure!(!text_utf8.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(text_utf8)
}

#[allow(dead_code)]
pub fn fetch(id: &str, source: &str) -> Result<String> {
    fetch_with_context(id, source, None)
}

pub fn fetch_with_context(
    id: &str,
    source: &str,
    context: Option<&BTreeMap<String, String>>,
) -> Result<String> {
    ensure!(
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':')),
        "无效曲目编号"
    );
    let http = client()?;
    let lyrics = match source {
        RED => {
            if let Some(track_id) = id.strip_prefix("itunes:") {
                ensure!(
                    !track_id.is_empty() && track_id.bytes().all(|b| b.is_ascii_digit()),
                    "无效曲目编号"
                );
                let cache_url = format!("https://lyrics.paxsenix.org/apple-music/cache/{track_id}");
                if let Ok(raw) = get(http
                    .get(&cache_url)
                    .header("Accept", "application/ttml+xml, application/xml, application/json"))
                    && let Ok(parsed) = parse_paxsenix_ttml(&raw)
                {
                    return Ok(parsed);
                }
                let live = get(http
                    .get("https://lyrics.paxsenix.org/apple-music/lyrics")
                    .header("Accept", "application/ttml+xml, application/xml, application/json")
                    .query(&[("id", track_id), ("ttml", "true")]))?;
                return parse_paxsenix_ttml(&live);
            }
            ensure!(!id.contains(':'), "无效曲目编号");
            return ttml(get(http
                .get(format!("https://lrc.red/s/{id}.ttml"))
                .header("Accept", "application/ttml+xml, application/xml"))?);
        }
        "Unison" => {
            ensure!(!id.contains(':'), "无效曲目编号");
            let data = json(
                http.get(format!("{UNISON}/lyrics/{id}"))
                    .header("Accept", "application/json"),
            )?;
            ensure!(data["success"] != false, "Unison 请求失败");
            let raw = text(&data["data"]["lyrics"]);
            let fmt = text(&data["data"]["format"]).to_ascii_lowercase();
            if fmt == "ttml" || raw.trim_start().starts_with("<tt") {
                return ttml(raw);
            }
            raw
        }
        "汽水音乐" => {
            ensure!(!id.contains(':'), "无效曲目编号");
            if let Ok(v) = soda(&http, "seo_track", id)
                && let Ok(parsed) = parse_soda_seo_lyrics(&v)
            {
                return Ok(parsed);
            }
            let html = get(http
                .get("https://music.douyin.com/qishui/share/track")
                .header("User-Agent", SODA_UA)
                .query(&[("track_id", id)]))?;
            return parse_soda_share_html(&html);
        }
        "PetitLyrics" => {
            ensure!(id.bytes().all(|b| b.is_ascii_digit()), "无效曲目编号");
            if let Ok(raw_sync) = petit(&http, &[("key_lyricsId", id)], "3", "1")
                && let Ok(parsed) = parse_petit_lyrics_xml(&raw_sync, id, true)
            {
                return Ok(parsed);
            }
            let raw_plain = petit(&http, &[("key_lyricsId", id)], "1", "1")?;
            return parse_petit_lyrics_xml(&raw_plain, id, false);
        }
        "QQ音乐" => {
            ensure!(!id.contains(':'), "无效曲目编号");
            return qq::fetch_lyrics(&http, id, context);
        }
        "酷狗音乐" => {
            ensure!(!id.contains(':'), "无效曲目编号");
            let mut query_params: Vec<(&str, &str)> = vec![("hash", id)];
            if let Some(dur) = context.and_then(|c| c.get("durationMs")) {
                query_params.push(("duration", dur.as_str()));
            }
            let data = json(
                http.get("https://lyrics.kugou.com/search?ver=1&man=yes&client=pc")
                    .query(&query_params),
            )?;
            let row = &data["candidates"][0];
            let key = row["accesskey"].as_str().context("没有匹配歌词")?;
            let lid = text(&row["id"]);
            if let Ok(krc_json) = json(
                http.get("https://lyrics.kugou.com/download?ver=1&client=pc&fmt=krc&charset=utf8")
                    .query(&[("id", lid.as_str()), ("accesskey", key)]),
            ) && let Ok(decoded) = crate::codecs::decode_krc_base64(&text(&krc_json["content"]))
                && let Ok(lines) = crate::codecs::parse_krc(&decoded)
            {
                ensure!(
                    !crate::codecs::is_instrumental_lines(&lines),
                    "这首歌是纯音乐"
                );
                if let Ok(rendered) = crate::codecs::render_lossless(&lines, &[]) {
                    return Ok(rendered);
                }
            }
            let data = json(
                http.get("https://lyrics.kugou.com/download?ver=1&client=pc&fmt=lrc&charset=utf8")
                    .query(&[("id", lid.as_str()), ("accesskey", key)]),
            )?;
            decode(&text(&data["content"]))?
        }
        _ => bail!("未知平台"),
    };
    ensure!(!lyrics.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(lyrics)
}
