#[path = "qq.rs"]
mod qq;
use super::{Candidate, candidate, client, cover_url, get, text};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::Value;

const RED: &str = "Apple Music / lrc.red";
const UNISON: &str = "https://unison.betterlyrics.org";
fn json(request: RequestBuilder) -> Result<Value> {
    Ok(serde_json::from_str(&get(request)?)?)
}
fn number(v: &Value) -> u64 {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .unwrap_or_default()
        .round() as u64
}
fn artists(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|a| text(&a["name"]))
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

pub fn parse(data: &Value, source: &str) -> Result<Vec<Candidate>> {
    let rows = match source {
        RED => &data["hits"],
        "Unison" => &data["data"],
        "酷狗音乐" => &data["data"]["lists"],
        "QQ音乐" => return qq::parse(data),
        _ => bail!("未知平台"),
    };
    Ok(rows
        .as_array()
        .context("搜索服务没有返回曲目")?
        .iter()
        .filter_map(|v| match source {
            RED => {
                let mut c = song(
                    text(&v["isrc"]),
                    text(&v["title"]),
                    text(&v["artist"]),
                    text(&v["album"]),
                    number(&v["duration"]),
                )?;
                c.image = cover_url(&text(&v["cover"]));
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
                let video = text(&v["videoId"]);
                let author = text(&v["submitter"]["displayName"]);
                let curator = text(&v["submitter"]["keyId"]);
                c.credit = Some(format!(
                    "Unison · {author} {UNISON}/song/{video} {UNISON}/curator/{curator}"
                ));
                Some(c)
            }
            "酷狗音乐" => {
                let mut c = song(
                    text(&v["FileHash"]),
                    text(&v["SongName"]),
                    text(&v["SingerName"]),
                    text(&v["AlbumName"]),
                    number(&v["Duration"]),
                )?;
                c.image = ["AlbumImage", "Image"]
                    .iter()
                    .map(|key| cover_url(&text(&v[*key]).replace("{size}", "480")))
                    .find(|url| !url.is_empty())
                    .unwrap_or_default();
                Some(c)
            }
            _ => None,
        })
        .take(25)
        .collect())
}

fn soda(http: &Client, method: &str, id: &str) -> Result<Value> {
    let agent =
        "Mozilla/5.0 (iPhone; CPU iPhone OS 16_6 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148";
    let request = http
        .get(format!("https://beta-luna.douyin.com/luna/h5/{method}"))
        .query(&[("track_id", id), ("device_platform", "web")])
        .header("User-Agent", agent);
    json(request)
}
fn soda_search(http: &Client, q: &str) -> Result<Vec<Candidate>> {
    let request = http.get("https://api.qishui.com/luna/pc/sug?aid=386088&device_platform=web&channel=pc_web&sug_scene=main");
    let data = json(request.query(&[("q", q)]))?;
    let ids = data["sugs"]
        .as_array()
        .context("汽水音乐没有返回曲目")?
        .iter()
        .filter(|v| v["content_type"] == "track")
        .map(|v| text(&v["entity"]["track"]["id"]))
        .filter(|id| !id.is_empty())
        .take(8);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = ids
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
                    let cover = &v["album"]["url_cover"];
                    let uri = text(&cover["uri"]);
                    let template = text(&cover["template_prefix"]);
                    if !uri.is_empty() && !template.is_empty() {
                        let base = text(&cover["urls"][0]);
                        c.image = cover_url(&format!("{base}{uri}~{template}-resize:500:500.jpeg"));
                    }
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
fn petit(http: &Client, key: &str, value: &str) -> Result<String> {
    get(http
        .post("https://p1.petitlyrics.com/api/GetPetitLyricsData.php")
        .form(&[
            (key, value),
            ("lyricsType", "1"),
            ("sdkVer", "1.3.1"),
            ("userId", "0"),
            ("appName", "petitlyrics_android"),
            ("pkgName", "com.ca51.petitlyrics"),
            ("clientAppId", "p1110417"),
            ("terminalType", "10"),
            ("maxCount", "20"),
            ("index", "0"),
        ]))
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
            c.fields.insert("composer".into(), child(n, "composer"));
            c.fields.insert("lyricist".into(), child(n, "writer"));
            Some(c)
        })
        .take(20)
        .collect())
}

pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    let http = client()?;
    let request = match source {
        "汽水音乐" => return soda_search(&http, query),
        "PetitLyrics" => return petit_search(&petit(&http, "key_title", query)?),
        "Unison" => http
            .get(format!("{UNISON}/lyrics/search"))
            .query(&[("q", query)]),
        RED => http
            .get("https://lrc.red/search.json")
            .query(&[("q", query)]),
        "酷狗音乐" => http
            .get("https://songsearch.kugou.com/song_search_v2?page=1&pagesize=25")
            .query(&[("keyword", query)]),
        "QQ音乐" => return qq::search(&http, query),
        _ => bail!("未知平台"),
    };
    parse(&json(request)?, source)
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
pub fn fetch(id: &str, source: &str) -> Result<String> {
    ensure!(
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "无效曲目编号"
    );
    let http = client()?;
    let lyrics = match source {
        RED => return ttml(get(http.get(format!("https://lrc.red/s/{id}.ttml")))?),
        "Unison" => text(&json(http.get(format!("{UNISON}/lyrics/{id}")))?["data"]["lyrics"]),
        "汽水音乐" => {
            let v = soda(&http, "seo_track", id)?;
            v.pointer("/seo_track/lyric/content")
                .or_else(|| v.pointer("/lyric/content"))
                .map(text)
                .unwrap_or_default()
        }
        "PetitLyrics" => {
            let raw = petit(&http, "key_lyricsId", id)?;
            let doc = roxmltree::Document::parse(&raw)?;
            let row = doc
                .descendants()
                .find(|n| n.has_tag_name("song") && child(*n, "lyricsId") == id)
                .context("未找到匹配版本")?;
            decode(&child(row, "lyricsData"))?
        }
        "QQ音乐" => {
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
            let original = decode(&text(&v["lyric"]))?;
            let translated = decode(&text(&v["trans"])).unwrap_or_default();
            crate::lyrics::with_translation(&original, &translated)
        }
        "酷狗音乐" => {
            let data = json(
                http.get("https://lyrics.kugou.com/search?ver=1&man=yes&client=pc")
                    .query(&[("hash", id)]),
            )?;
            let row = &data["candidates"][0];
            let key = row["accesskey"].as_str().context("没有匹配歌词")?;
            let data = json(
                http.get("https://lyrics.kugou.com/download?ver=1&client=pc&fmt=lrc&charset=utf8")
                    .query(&[("id", text(&row["id"]).as_str()), ("accesskey", key)]),
            )?;
            decode(&text(&data["content"]))?
        }
        _ => bail!("未知平台"),
    };
    ensure!(!lyrics.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(lyrics)
}
