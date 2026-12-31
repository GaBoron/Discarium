use crate::tags::{Fields, artwork};
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Read,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Candidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub fields: Fields,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub seconds: u64,
    #[serde(rename = "externalIds", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub context: BTreeMap<String, String>,
    #[serde(rename = "qualityHint", default, skip_serializing_if = "Option::is_none")]
    pub quality_hint: Option<String>,
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(14))
        .user_agent("Discarium/0.1 (https://github.com/GaBoron/Discarium)")
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub(crate) fn text(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .or_else(|| v.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}

pub(crate) fn epoch_to_date(raw: Option<u64>) -> String {
    let Some(val) = raw.filter(|&v| v > 0) else {
        return String::new();
    };
    let secs = if val < 100_000_000_000 {
        val as i64
    } else {
        (val / 1000) as i64
    };
    // Civil date from Unix days (Howard Hinnant's algorithm, UTC)
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    if !(1900..=2100).contains(&year) {
        return String::new();
    }
    format!("{year:04}-{m:02}-{d:02}")
}

pub(crate) fn clean_number(raw: &str) -> String {
    raw.trim()
        .parse::<u32>()
        .ok()
        .filter(|&n| (1..=999).contains(&n))
        .map(|n| n.to_string())
        .unwrap_or_default()
}

pub(crate) fn is_valid_isrc(raw: &str) -> bool {
    let b = raw.as_bytes();
    b.len() == 12
        && b[0..2].iter().all(u8::is_ascii_uppercase)
        && b[2..5].iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && b[5..12].iter().all(u8::is_ascii_digit)
}

pub(crate) fn unescape_html(raw: &str) -> String {
    crate::codecs::unescape_xml(raw).replace("&nbsp;", " ")
}

fn parse_netease_search(json: &Value) -> Result<Vec<Candidate>> {
    ensure!(json["code"] == 200, "网易云音乐暂不可用");
    if json["result"]["songCount"] == 0 {
        return Ok(vec![]);
    }
    let mut list = vec![];
    for v in json["result"]["songs"]
        .as_array()
        .context("网易云音乐没有返回曲目")?
    {
        let artist_arr = v["ar"].as_array().or_else(|| v["artists"].as_array());
        let artists = artist_arr
            .into_iter()
            .flatten()
            .map(|a| text(&a["name"]))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        let album_obj = if v["al"].is_object() { &v["al"] } else { &v["album"] };
        let id = v["id"].as_u64().map(|n| n.to_string());
        let mut fields = Fields::from([
            ("title".into(), text(&v["name"])),
            ("artist".into(), artists),
            ("album".into(), text(&album_obj["name"])),
        ]);
        let track = clean_number(&text(&v["no"]));
        if !track.is_empty() {
            fields.insert("track".into(), track);
        }
        let disc = clean_number(&text(&v["cd"]));
        if !disc.is_empty() {
            fields.insert("disc".into(), disc);
        }
        let date = epoch_to_date(
            v["publishTime"]
                .as_u64()
                .or_else(|| album_obj["publishTime"].as_u64()),
        );
        if !date.is_empty() {
            fields.insert("date".into(), date);
        }
        let mut external_ids = BTreeMap::new();
        if let Some(ref sid) = id {
            external_ids.insert("ncmMusicId".into(), sid.clone());
        }
        let mut context = BTreeMap::new();
        if let Some(album_id) = album_obj["id"].as_u64().filter(|&n| n > 0) {
            context.insert("albumId".into(), album_id.to_string());
        }
        let duration_ms = v["dt"]
            .as_u64()
            .or_else(|| v["duration"].as_u64())
            .unwrap_or_default();
        list.push(Candidate {
            credit: None,
            id,
            fields,
            image: text(&album_obj["picUrl"]).replacen("http:", "https:", 1),
            seconds: duration_ms / 1000,
            external_ids,
            context,
            quality_hint: None,
        });
    }
    Ok(list)
}

pub(crate) fn parse_itunes_results(json: &Value, prefix_id: Option<&str>) -> Result<Vec<Candidate>> {
    let mut list = vec![];
    for v in json["results"].as_array().context("搜索服务没有返回曲目")? {
        let mut fields: Fields = [
            ("title", "trackName"),
            ("artist", "artistName"),
            ("album", "collectionName"),
            ("genre", "primaryGenreName"),
            ("track", "trackNumber"),
            ("disc", "discNumber"),
            ("albumArtist", "collectionArtistName"),
            ("composer", "composerName"),
        ]
        .into_iter()
        .filter_map(|(k, n)| {
            let val = text(&v[n]);
            if val.is_empty() {
                None
            } else {
                Some((k.into(), val))
            }
        })
        .collect();
        let date: String = text(&v["releaseDate"]).chars().take(10).collect();
        if !date.is_empty() {
            fields.insert("date".into(), date);
        }
        let raw_id = text(&v["trackId"]);
        let id = if raw_id.is_empty() {
            None
        } else if let Some(prefix) = prefix_id {
            Some(format!("{prefix}{raw_id}"))
        } else {
            Some(raw_id.clone())
        };
        let mut external_ids = BTreeMap::new();
        if !raw_id.is_empty() {
            external_ids.insert("appleMusicId".into(), raw_id);
        }
        list.push(Candidate {
            credit: None,
            id,
            fields,
            image: text(&v["artworkUrl100"]).replace("100x100bb", "1200x1200bb"),
            seconds: v["trackTimeMillis"].as_u64().unwrap_or_default() / 1000,
            external_ids,
            context: BTreeMap::new(),
            quality_hint: None,
        });
    }
    Ok(list)
}

#[derive(Serialize)]
pub struct ArtistImage {
    pub name: String,
    pub image: String,
}

pub fn artist_images(query: &str, source: &str) -> Result<Vec<ArtistImage>> {
    let query = query.trim();
    ensure!(!query.is_empty(), "请输入艺术家名称");
    let http = client()?;
    let (request, pointer, keys): (_, _, &[&str]) = match source {
        "网易云音乐" => (
            http.get("https://music.163.com/api/cloudsearch/pc")
                .header("Referer", "https://music.163.com/")
                .query(&[
                    ("s", query),
                    ("type", "100"),
                    ("limit", "10"),
                    ("offset", "0"),
                    ("total", "true"),
                ]),
            "/result/artists",
            &["img1v1Url", "picUrl"],
        ),
        "QQ 音乐" => (
            http.get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
                .header("Referer", "https://y.qq.com/")
                .query(&[("key", query), ("format", "json")]),
            "/data/singer/itemlist",
            &["pic"],
        ),
        _ => anyhow::bail!("不支持的图片来源"),
    };
    let response = request.send()?.error_for_status()?;
    let json: Value = serde_json::from_reader(response.take(2 * 1024 * 1024))?;
    let mut images = Vec::new();
    for artist in json
        .pointer(pointer)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(10)
    {
        let name = text(&artist["name"]);
        if name.is_empty() {
            continue;
        }
        for &key in keys {
            let image = text(&artist[key])
                .replacen("http://", "https://", 1)
                .replace("T001R150x150", "T001R800x800");
            if reqwest::Url::parse(&image).is_ok_and(|u| allowed_cover(&u))
                && !images.iter().any(|row: &ArtistImage| row.image == image)
            {
                images.push(ArtistImage {
                    name: name.clone(),
                    image,
                });
            }
        }
    }
    Ok(images)
}

pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    if !matches!(
        source,
        "网易云音乐" | "Apple Music · 香港" | "Apple Music · 美国" | "Apple Music · 日本"
    ) {
        return crate::catalogs::search(query, source);
    }
    let client = client()?;
    if source == "网易云音乐" {
        let primary = client
            .get("https://music.163.com/api/cloudsearch/pc")
            .header("Referer", "https://music.163.com/")
            .query(&[
                ("s", query),
                ("type", "1"),
                ("limit", "25"),
                ("offset", "0"),
                ("total", "true"),
            ])
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(anyhow::Error::from)
            .and_then(|r| parse_netease_search(&r.json::<Value>()?));
        if let Ok(rows) = primary
            && !rows.is_empty()
        {
            return Ok(rows);
        }
        let fallback_json: Value = client
            .get("https://music.163.com/api/search/get")
            .header("Referer", "https://music.163.com/")
            .query(&[
                ("s", query),
                ("type", "1"),
                ("limit", "25"),
                ("offset", "0"),
                ("total", "true"),
            ])
            .send()?
            .error_for_status()?
            .json()?;
        return parse_netease_search(&fallback_json);
    }
    let country = if source == "Apple Music · 香港" {
        "hk"
    } else if source == "Apple Music · 日本" {
        "jp"
    } else {
        "us"
    };
    let json: Value = client
        .get("https://itunes.apple.com/search")
        .query(&[
            ("term", query),
            ("media", "music"),
            ("entity", "song"),
            ("country", country),
            ("limit", "25"),
        ])
        .send()?
        .error_for_status()?
        .json()?;
    parse_itunes_results(&json, None)
}

fn fetch_netease_eapi(client: &Client, id: u64) -> Result<Value> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let header = json!({
        "__csrf": "",
        "appver": "8.0.0",
        "buildver": now.as_secs().to_string(),
        "channel": "",
        "deviceId": "",
        "mobilename": "",
        "resolution": "1920x1080",
        "os": "android",
        "osver": "",
        "requestId": format!("{}_0001", now.as_millis()),
        "versioncode": "140",
        "MUSIC_U": ""
    })
    .to_string();
    let payload = json!({
        "id": id.to_string(),
        "cp": "false",
        "lv": "-1",
        "kv": "-1",
        "tv": "-1",
        "rv": "-1",
        "yv": "-1",
        "ytv": "-1",
        "yrv": "-1",
        "csrf_token": "",
        "header": header
    })
    .to_string();
    let params = crate::codecs::netease_eapi_params("/api/song/lyric/v1", &payload);
    let response = client
        .post("https://interface3.music.163.com/eapi/song/lyric/v1")
        .header("Referer", "https://music.163.com/")
        .form(&[("params", params)])
        .send()?
        .error_for_status()?;
    Ok(serde_json::from_reader(response.take(2 * 1024 * 1024))?)
}

pub fn lyrics(id: u64) -> Result<String> {
    let http = client()?;
    if let Ok(json) = fetch_netease_eapi(&http, id)
        && let Ok(text) = extract_lyrics(&json)
    {
        return Ok(text);
    }
    let response = http
        .get("https://music.163.com/api/song/lyric")
        .header("Referer", "https://music.163.com/")
        .query(&[
            ("id", id.to_string()),
            ("lv", "-1".into()),
            ("kv", "-1".into()),
            ("tv", "-1".into()),
            ("yv", "-1".into()),
            ("rv", "-1".into()),
            ("ytv", "-1".into()),
            ("yrv", "-1".into()),
        ])
        .send()?
        .error_for_status()?;
    let json: Value = serde_json::from_reader(response.take(2 * 1024 * 1024))?;
    extract_lyrics(&json)
}

fn netease_track(json: &Value, key: &str) -> Option<String> {
    let raw = json[key]["lyric"].as_str()?.trim_start_matches('\u{feff}');
    // NetEase interleaves JSON credit records with timed lyric rows.
    let mut text = String::new();
    for row in raw.split_inclusive('\n') {
        if row.trim_start().starts_with('{')
            && let Ok(record) = serde_json::from_str::<Value>(row)
            && record["t"].is_number()
            && record["c"].is_array()
        {
            continue;
        }
        text.push_str(row);
    }
    (!text.trim().is_empty()).then_some(text)
}

pub fn extract_lyrics(json: &Value) -> Result<String> {
    ensure!(json["code"] == 200, "网易云音乐暂不可用");
    ensure!(json["nolyric"] != true, "这首歌是纯音乐");
    let secondary = |keys: [&str; 2]| {
        keys.into_iter().find_map(|key| {
            let text = netease_track(json, key)?;
            crate::codecs::parse_auto(&text).ok()
        })
    };
    for key in ["yrc", "lrc"] {
        let Some(raw) = netease_track(json, key) else {
            continue;
        };
        let Ok(doc) = crate::lyrics::parse(&raw) else {
            if key == "lrc" {
                return Ok(raw);
            }
            continue;
        };
        let word_timed = key == "yrc";
        if word_timed && doc.format != "YRC" {
            continue;
        }
        let mut lines = doc.lines;
        ensure!(!crate::codecs::is_instrumental_lines(&lines), "这首歌是纯音乐");
        let (translations, roman) = if word_timed {
            (["ytlrc", "tlyric"], ["yromalrc", "romalrc"])
        } else {
            (["tlyric", "ytlrc"], ["romalrc", "yromalrc"])
        };
        let merged = crate::codecs::merge_secondary_tracks(
            &mut lines,
            secondary(translations).as_deref(),
            secondary(roman).as_deref(),
        );
        if !word_timed && !merged {
            return Ok(raw);
        }
        match crate::codecs::render_lossless(&lines, &[]) {
            Err(_) if word_timed && json["lrc"]["lyric"].is_string() => continue,
            result => return result,
        }
    }
    anyhow::bail!("暂无可用歌词，请选择其他版本")
}

pub(crate) fn allowed_cover(u: &reqwest::Url) -> bool {
    let host = u.host_str().unwrap_or_default();
    u.scheme() == "https"
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && (host.ends_with(".music.126.net")
            || host.ends_with(".mzstatic.com")
            || match host {
                "y.gtimg.cn" => u.path().starts_with("/music/photo_new/"),
                "img1.kuwo.cn" => u.path().starts_with("/star/albumcover/"),
                "imge.kugou.com" | "imgessl.kugou.com" => u.path().starts_with("/stdmusic/"),
                "lrc.red" => u.path().starts_with("/s/"),
                "p3-luna.douyinpic.com" | "p6-luna.douyinpic.com" => u.path().starts_with("/img/"),
                "coverartarchive.org" => u.path().starts_with("/release/"),
                _ => false,
            })
}

pub(crate) fn is_caa_or_archive_host(host: &str) -> bool {
    host == "coverartarchive.org" || host == "archive.org" || host.ends_with(".archive.org")
}

pub(crate) fn allowed_cover_redirect(u: &reqwest::Url) -> bool {
    let host = u.host_str().unwrap_or_default();
    u.scheme() == "https"
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && (allowed_cover(u) || is_caa_or_archive_host(host))
}

pub fn cover(url: &str) -> Result<String> {
    let mut current = reqwest::Url::parse(url)?;
    ensure!(allowed_cover(&current), "不支持的封面来源");
    let http = client()?;
    for _ in 0..6 {
        let mut req = http
            .get(current.clone())
            .header("Accept", "image/jpeg,image/png,image/webp");
        if current
            .host_str()
            .is_some_and(|h| h.ends_with("qq.com") || h.ends_with("gtimg.cn"))
        {
            req = req.header("Referer", "https://y.qq.com/");
        }
        let resp = req.send()?;
        let status = resp.status();
        if status.is_redirection() {
            let host = current.host_str().unwrap_or_default();
            ensure!(is_caa_or_archive_host(host), "不支持的封面重定向来源");
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .context("封面重定向地址缺失")?;
            let next = current.join(location).context("封面重定向地址无效")?;
            ensure!(allowed_cover_redirect(&next), "不支持的封面重定向目标");
            current = next;
            continue;
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            anyhow::bail!("此候选没有可用封面");
        }
        ensure!(
            status.is_success(),
            "封面下载失败（HTTP {}）",
            status.as_u16()
        );
        let mut data = vec![];
        resp.take(16 * 1024 * 1024 + 1).read_to_end(&mut data)?;
        return artwork(&data);
    }
    anyhow::bail!("封面重定向次数过多")
}
