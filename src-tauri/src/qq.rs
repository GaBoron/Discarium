use super::{Candidate, artists, json, number, song, text};
use anyhow::{Context, Result, ensure};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::collections::HashSet;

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
            let id = field(&["/mid", "/songmid", "/id", "/songid"]);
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
                let mid = field(&["/album/mid", "/albummid"]);
                c.image = album_image(&mid);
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

fn album_image(mid: &str) -> String {
    if mid.is_empty() || !mid.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return String::new();
    }
    format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{mid}.jpg")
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
        song.image = album_image(&text(&track["album"]["mid"]));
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
