use crate::tags::{Fields, artwork};
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::Value;
use std::{io::Read, time::Duration};

#[derive(Serialize, Clone)]
pub struct Candidate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    pub id: Option<String>,
    pub fields: Fields,
    pub image: String,
    pub seconds: u64,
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
        .unwrap_or_default()
}
pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    if !matches!(
        source,
        "网易云音乐" | "Apple Music · 香港" | "Apple Music · 美国" | "Apple Music · 日本"
    ) {
        return crate::catalogs::search(query, source);
    }
    let client = client()?;
    let mut list = vec![];
    if source == "网易云音乐" {
        let json: Value = client
            .get("https://music.163.com/api/cloudsearch/pc")
            .header("Referer", "https://music.163.com/")
            .query(&[
                ("s", query),
                ("type", "1"),
                ("limit", "25"),
                ("offset", "0"),
            ])
            .send()?
            .error_for_status()?
            .json()?;
        ensure!(json["code"] == 200, "网易云音乐暂不可用");
        if json["result"]["songCount"] == 0 {
            return Ok(list);
        }
        for v in json["result"]["songs"]
            .as_array()
            .context("网易云音乐没有返回曲目")?
        {
            let artists = v["ar"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| text(&a["name"]))
                .collect::<Vec<_>>()
                .join(" / ");
            list.push(Candidate {
                credit: None,
                id: v["id"].as_u64().map(|n| n.to_string()),
                fields: Fields::from([
                    ("title".into(), text(&v["name"])),
                    ("artist".into(), artists),
                    ("album".into(), text(&v["al"]["name"])),
                    ("track".into(), text(&v["no"])),
                    ("disc".into(), text(&v["cd"])),
                ]),
                image: text(&v["al"]["picUrl"]).replacen("http:", "https:", 1),
                seconds: v["dt"].as_u64().unwrap_or_default() / 1000,
            });
        }
    } else {
        let json: Value = client
            .get("https://itunes.apple.com/search")
            .query(&[
                ("term", query),
                ("media", "music"),
                ("entity", "song"),
                (
                    "country",
                    if source == "Apple Music · 香港" {
                        "hk"
                    } else if source == "Apple Music · 日本" {
                        "jp"
                    } else {
                        "us"
                    },
                ),
                ("limit", "25"),
            ])
            .send()?
            .error_for_status()?
            .json()?;
        for v in json["results"].as_array().context("搜索服务没有返回曲目")? {
            let mut fields: Fields = [
                ("title", "trackName"),
                ("artist", "artistName"),
                ("album", "collectionName"),
                ("genre", "primaryGenreName"),
                ("track", "trackNumber"),
                ("disc", "discNumber"),
                ("albumArtist", "collectionArtistName"),
            ]
            .into_iter()
            .map(|(k, n)| (k.into(), text(&v[n])))
            .collect();
            fields.insert(
                "date".into(),
                text(&v["releaseDate"]).chars().take(10).collect(),
            );
            list.push(Candidate {
                credit: None,
                id: None,
                fields,
                image: text(&v["artworkUrl100"]).replace("100x100bb", "1000x1000bb"),
                seconds: v["trackTimeMillis"].as_u64().unwrap_or_default() / 1000,
            });
        }
    }
    Ok(list)
}
pub fn lyrics(id: u64) -> Result<String> {
    let response = client()?
        .get("https://music.163.com/api/song/lyric")
        .header("Referer", "https://music.163.com/")
        .query(&[
            ("id", id.to_string()),
            ("lv", "-1".into()),
            ("tv", "-1".into()),
        ])
        .send()?
        .error_for_status()?;
    let json: Value = serde_json::from_reader(response.take(2 * 1024 * 1024))?;
    extract_lyrics(&json)
}

pub fn extract_lyrics(json: &Value) -> Result<String> {
    ensure!(json["code"] == 200, "网易云音乐暂不可用");
    ensure!(json["nolyric"] != true, "这首歌是纯音乐");
    let lyrics = json["lrc"]["lyric"].as_str().unwrap_or_default();
    ensure!(!lyrics.trim().is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(crate::lyrics::with_translation(
        lyrics,
        json["tlyric"]["lyric"].as_str().unwrap_or_default(),
    ))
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
                _ => false,
            })
}

pub fn cover(url: &str) -> Result<String> {
    let u = reqwest::Url::parse(url)?;
    ensure!(allowed_cover(&u), "不支持的封面来源");
    let mut data = vec![];
    client()?
        .get(u)
        .send()?
        .error_for_status()?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    artwork(&data)
}
