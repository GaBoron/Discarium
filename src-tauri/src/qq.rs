use super::{Candidate, artists, decode, get, json, number, song, text};
use crate::online::clean_number;
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

const MOBILE: &str = "music.search.SearchCgiService.DoSearchForQQMusicMobile";

pub(super) fn parse(root: &Value) -> Result<Vec<Candidate>> {
    let success = |code: &Value| code == 0 || code == "0";
    ensure!(root.get("code").is_none_or(success), "QQ 音乐请求失败");
    let rows = if let Some(legacy) = root
        .pointer("/data/song/list")
        .or_else(|| root.pointer("/data/song/itemlist"))
    {
        Some(legacy)
    } else {
        let request = root.get(MOBILE).unwrap_or(&root["req_1"]);
        ensure!(
            success(&request["code"]) && request["data"].get("code").is_none_or(success),
            "QQ 音乐请求失败"
        );
        let body = &request["data"]["body"];
        body.pointer("/song/list").or_else(|| body.get("item_song"))
    }
    .and_then(Value::as_array)
    .context("QQ 音乐未返回曲目")?;
    let mut seen = HashSet::new();
    let mut results = vec![];
    for row in rows {
        let group = row.get("grp").unwrap_or(&row["group"]).as_array();
        for v in std::iter::once(row).chain(group.into_iter().flatten()) {
            let field = |keys: &[&str]| {
                keys.iter()
                    .filter_map(|k| v.pointer(k))
                    .map(text)
                    .find(|s| !s.trim().is_empty())
                    .unwrap_or_default()
            };
            let clean = |s: String| s.replace("<em>", "").replace("</em>", "");
            let mid = field(&["/mid", "/songmid"]);
            let music_id = field(&["/id", "/songid"]);
            let id = if !mid.is_empty() {
                mid.clone()
            } else {
                music_id.clone()
            };
            if let Some(mut c) = song(
                id.clone(),
                clean(field(&["/title", "/name", "/songname"])),
                clean(
                    v["singer"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| artists(&v["singer"])),
                ),
                clean(field(&["/album/name", "/albumname"])),
                number(&v["interval"]),
            ) && seen.insert(id)
            {
                if !mid.is_empty() {
                    c.external_ids.insert("qqMusicMid".into(), mid);
                }
                if !music_id.is_empty() && music_id.bytes().all(|b| b.is_ascii_digit()) {
                    c.external_ids.insert("qqMusicId".into(), music_id.clone());
                    c.context.insert("musicId".into(), music_id);
                }
                let album_mid = field(&["/album/mid", "/albummid"]);
                if !album_mid.is_empty() {
                    c.context.insert("albumMid".into(), album_mid.clone());
                    c.image = album_image(&album_mid);
                }
                let date = field(&["/time_public"]);
                if !date.is_empty() {
                    c.fields.insert("date".into(), date);
                }
                let track = clean_number(&field(&["/index_album"]));
                if !track.is_empty() {
                    c.fields.insert("track".into(), track);
                }
                if let Some(cd) = v["index_cd"].as_u64() {
                    let disc = clean_number(&(cd + 1).to_string());
                    if !disc.is_empty() {
                        c.fields.insert("disc".into(), disc);
                    }
                }
                results.push(c);
            }
        }
    }
    ensure!(
        rows.is_empty() || !results.is_empty(),
        "QQ 音乐未返回有效曲目"
    );
    Ok(results)
}

pub(crate) fn album_image(mid: &str) -> String {
    if mid.is_empty() || !mid.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return String::new();
    }
    format!("https://y.gtimg.cn/music/photo_new/T002R800x800M000{mid}.jpg")
}

// Smartbox suggestions omit album IDs. Resolve the short list in one optional request.
fn enrich_suggestions(http: &Client, songs: &mut [Candidate]) {
    let mut batch = json!({});
    for (i, song) in songs.iter().take(8).enumerate() {
        batch[format!("req_{i}")] = json!({
            "module": "music.pf_song_detail_svr",
            "method": "get_song_detail_yqq",
            "param": {"song_mid": song.id}
        });
    }
    let request = http
        .get("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .query(&[("data", batch.to_string())])
        .timeout(std::time::Duration::from_secs(4));
    let Ok(data) = json(request) else { return };
    for (i, song) in songs.iter_mut().take(8).enumerate() {
        let track = &data[format!("req_{i}")]["data"]["track_info"];
        if track["mid"].as_str() != song.id.as_deref() {
            continue;
        }
        let album_mid = text(&track["album"]["mid"]);
        if !album_mid.is_empty() {
            song.context.insert("albumMid".into(), album_mid.clone());
            song.image = album_image(&album_mid);
        }
        let music_id = text(&track["id"]);
        if !music_id.is_empty() && music_id.bytes().all(|b| b.is_ascii_digit()) {
            song.external_ids
                .insert("qqMusicId".into(), music_id.clone());
            song.context.insert("musicId".into(), music_id);
        }
        song.fields
            .insert("album".into(), text(&track["album"]["name"]));
        song.seconds = number(&track["interval"]);
    }
}

pub(super) fn search(http: &Client, query: &str) -> Result<Vec<Candidate>> {
    let post = |host: &str| {
        let req = http.post(format!("https://{host}.y.qq.com/cgi-bin/musicu.fcg"));
        if host == "u6" {
            req
        } else {
            req.header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Discarium/0.1",
            )
            .header("Content-Type", "application/json; charset=utf-8")
        }
    };
    let params = json!({"query":query,"search_type":0,"num_per_page":30,"page_num":1});
    let module = "music.search.SearchCgiService";
    let lite = json!({
        "comm":{"ct":11,"cv":1003006,"v":1003006,"os_ver":"15","phonetype":"24122RKC7C",
                "tmeAppID":"qqmusiclight","nettype":"NETWORK_WIFI"},
        "req_1":{"module":module,"method":"DoSearchForQQMusicLite","param":params}
    });
    let mobile = json!({
        "comm":{"ct":"11","v":"20080508","tmeLoginType":"0","tmeLoginMethod":"0"},
        (MOBILE):{
            "module":module,"method":"DoSearchForQQMusicMobile",
            "param":{"query":query,"highlight":1,"searchid":"","sub_searchid":0,
                     "search_type":0,"nqc_flag":0,"sin":0,"ein":30,"page_num":1,
                     "num_per_page":30,"cat":2,"grp":1,"remoteplace":"","from":"",
                     "multi_zhida":1,"sem":0,"related_data":"","ambi_data":""}
        }
    });
    let desktop = json!({
        "comm":{"ct":19,"cv":1873,"uin":0},
        "req_1":{"module":module,"method":"DoSearchForQQMusicDesktop",
                 "param":{"query":query,"num_per_page":20,"page_num":1,"search_type":0}}
    });
    // Suggestions include usable song IDs but omit duration and album.
    let requests = [
        post("u").json(&lite),
        post("u6")
            .header("User-Agent", "QQMusic 20080508(android)")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(mobile.to_string()),
        post("shu6").json(&desktop),
        http.get("https://c.y.qq.com/soso/fcgi-bin/client_search_cp")
            .query(&[("format", "json"), ("w", query), ("n", "20"), ("p", "1")]),
        http.get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
            .query(&[("key", query), ("format", "json")]),
    ];
    let mut empty = false;
    let mut failure = None;
    for request in requests {
        let request = request
            .header("Origin", "https://y.qq.com")
            .header("Referer", "https://y.qq.com/")
            .timeout(std::time::Duration::from_secs(5));
        match json(request).and_then(|data| {
            let mut rows = parse(&data)?;
            if !rows.is_empty() && data.pointer("/data/song/itemlist").is_some() {
                enrich_suggestions(http, &mut rows);
            }
            Ok(rows)
        }) {
            Ok(rows) if !rows.is_empty() => return Ok(rows),
            Ok(_) => empty = true,
            Err(e) => failure = Some(e),
        }
    }
    if !empty && let Some(e) = failure {
        return Err(e);
    }
    Ok(vec![])
}

fn extract_xml_tag(raw: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let after_name = raw.match_indices(&open).find_map(|(index, _)| {
        let rest = &raw[index + open.len()..];
        rest.starts_with(|c: char| c == '>' || c.is_whitespace()).then_some(rest)
    })?;
    let raw = after_name.split_once('>')?.1;
    let inner = raw.split_once(&close)?.0.trim();
    let unwrapped = inner
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(inner)
        .trim();
    if unwrapped.is_empty() {
        None
    } else {
        Some(unwrapped.to_owned())
    }
}

fn decode_qrc_track(payload: &str) -> Option<Vec<crate::lyrics::Line>> {
    let trimmed = payload.trim();
    if trimmed.is_empty() {
        return None;
    }
    let decoded = if trimmed.len() >= 16
        && trimmed.len() % 2 == 0
        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        crate::codecs::decode_qrc_hex(trimmed).ok()?
    } else {
        trimmed.to_owned()
    };
    crate::codecs::parse_qrc(&decoded).ok()
}

pub fn parse_qrc_xml(raw: &str) -> Result<String> {
    let content = extract_xml_tag(raw, "content").context("暂无可用歌词，请选择其他版本")?;
    let mut orig = decode_qrc_track(&content).context("QRC 解析失败")?;
    ensure!(!orig.is_empty(), "暂无可用歌词，请选择其他版本");
    ensure!(
        !crate::codecs::is_instrumental_lines(&orig),
        "这首歌是纯音乐"
    );
    let trans = extract_xml_tag(raw, "contentts").and_then(|s| decode_qrc_track(&s));
    let roma = extract_xml_tag(raw, "contentroma").and_then(|s| decode_qrc_track(&s));
    crate::codecs::merge_secondary_tracks(&mut orig, trans.as_deref(), roma.as_deref());
    crate::codecs::render_lossless(&orig, &[])
}

pub(super) fn fetch_lyrics(
    http: &Client,
    id: &str,
    context: Option<&BTreeMap<String, String>>,
) -> Result<String> {
    let music_id = context
        .and_then(|c| c.get("musicId"))
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .map(String::as_str)
        .or_else(|| {
            if id.bytes().all(|b| b.is_ascii_digit()) {
                Some(id)
            } else {
                None
            }
        });

    if let Some(mid_num) = music_id
        && let Ok(xml) = get(http
            .get("https://c.y.qq.com/qqmusic/fcgi-bin/lyric_download.fcg")
            .header("Referer", "https://y.qq.com/")
            .query(&[
                ("version", "15"),
                ("miniversion", "82"),
                ("lrctype", "4"),
                ("musicid", mid_num),
            ]))
        && let Ok(rendered) = parse_qrc_xml(&xml)
    {
        return Ok(rendered);
    }

    let v = json(
        http.get("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
            .header("Referer", "https://y.qq.com/")
            .query(&[
                (
                    if id.bytes().all(|b| b.is_ascii_digit()) {
                        "musicid"
                    } else {
                        "songmid"
                    },
                    id,
                ),
                ("format", "json"),
                ("g_tk", "5381"),
            ]),
    )?;
    parse_lrc_response(&v)
}

pub(crate) fn parse_lrc_response(v: &Value) -> Result<String> {
    let original = decode(&text(&v["lyric"]))?;
    ensure!(!original.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    let translated = decode(&text(&v["trans"])).unwrap_or_default();
    if let Ok(doc) = crate::lyrics::parse(&original) {
        ensure!(
            !crate::codecs::is_instrumental_lines(&doc.lines),
            "这首歌是纯音乐"
        );
        let mut lines = doc.lines;
        let trans_lines = (!translated.trim().is_empty())
            .then(|| crate::codecs::parse_auto(&translated).ok())
            .flatten();
        let roman = decode(&text(&v["roma"])).unwrap_or_default();
        let roman_lines = crate::codecs::parse_auto(&roman).ok();
        if crate::codecs::merge_secondary_tracks(
            &mut lines,
            trans_lines.as_deref(),
            roman_lines.as_deref(),
        ) {
            return crate::codecs::render_lossless(&lines, &[]);
        }
    }
    Ok(original)
}
