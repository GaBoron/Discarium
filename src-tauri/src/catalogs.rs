#[path = "indexes.rs"]
pub mod indexes;
#[path = "providers.rs"]
pub mod providers;
use crate::online::{Candidate, client, text, unescape_html};
use crate::tags::Fields;
use anyhow::{Context, Result, anyhow, ensure};
use reqwest::StatusCode;
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    io::Read,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

pub(crate) fn cover_url(raw: &str) -> String {
    reqwest::Url::parse(&raw.replacen("http:", "https:", 1))
        .ok()
        .filter(crate::online::allowed_cover)
        .map(String::from)
        .unwrap_or_default()
}

pub(crate) fn candidate(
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
        external_ids: BTreeMap::new(),
        context: BTreeMap::new(),
        quality_hint: None,
    }
}

pub(crate) fn get(request: reqwest::blocking::RequestBuilder) -> Result<String> {
    let mut raw = String::new();
    request
        .send()?
        .error_for_status()?
        .take(8 * 1024 * 1024)
        .read_to_string(&mut raw)?;
    Ok(raw)
}

pub(crate) fn get_bytes(request: reqwest::blocking::RequestBuilder) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    request
        .send()?
        .error_for_status()?
        .take(8 * 1024 * 1024)
        .read_to_end(&mut raw)?;
    Ok(raw)
}

// --- Polite rate limiter & retry/backoff for LRCLIB and MusicBrainz ---

pub(crate) struct RateLimiter {
    state: Mutex<RateState>,
    min_interval: Duration,
    max_cooldown: Duration,
}

struct RateState {
    last_request: Option<Instant>,
    cooldown_until: Option<Instant>,
}

impl RateLimiter {
    pub(crate) fn new(min_interval: Duration, max_cooldown: Duration) -> Self {
        Self {
            state: Mutex::new(RateState {
                last_request: None,
                cooldown_until: None,
            }),
            min_interval,
            max_cooldown,
        }
    }

    pub(crate) fn get_with_backoff(
        &self,
        max_attempts: usize,
        retry_budget: Duration,
        mut build: impl FnMut() -> reqwest::blocking::RequestBuilder,
    ) -> Result<String> {
        let start = Instant::now();
        let mut last_err = None;
        for attempt in 1..=max_attempts {
            self.wait_slot(start, retry_budget)?;
            let resp = build().send();
            match resp {
                Ok(r) if r.status().is_success() => {
                    let mut body = String::new();
                    r.take(8 * 1024 * 1024).read_to_string(&mut body)?;
                    return Ok(body);
                }
                Ok(r)
                    if matches!(
                        r.status(),
                        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
                    ) =>
                {
                    let status = r.status();
                    let retry_after = r
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .map(Duration::from_secs);
                    let backoff = retry_after.unwrap_or_else(|| {
                        Duration::from_millis(1_000u64.saturating_mul(1u64 << (attempt - 1)))
                    });
                    let clamped = backoff.max(self.min_interval).min(self.max_cooldown);
                    self.record_cooldown(clamped);
                    last_err = Some(anyhow!("HTTP {}", status.as_u16()));
                    if attempt == max_attempts
                        || start.elapsed() + clamped + Duration::from_millis(500) > retry_budget
                    {
                        break;
                    }
                    std::thread::sleep(clamped);
                }
                Ok(r) => {
                    return Err(anyhow!("HTTP {}", r.status().as_u16()));
                }
                Err(e) => {
                    last_err = Some(e.into());
                    break;
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("请求失败")))
    }

    fn wait_slot(&self, start: Instant, budget: Duration) -> Result<()> {
        let wait = {
            let mut st = self.state.lock().map_err(|_| anyhow!("限流器不可用"))?;
            let now = Instant::now();
            let target = [
                st.cooldown_until,
                st.last_request.map(|t| t + self.min_interval),
            ]
            .into_iter()
            .flatten()
            .max();
            let wait = target.and_then(|t| t.checked_duration_since(now));
            if let Some(d) = wait {
                if start.elapsed() + d + Duration::from_millis(500) > budget {
                    return Err(anyhow!("请求过于频繁，请稍后重试"));
                }
                st.last_request = Some(now + d);
            } else {
                st.last_request = Some(now);
            }
            wait
        };
        if let Some(d) = wait {
            std::thread::sleep(d);
        }
        Ok(())
    }

    fn record_cooldown(&self, duration: Duration) {
        if let Ok(mut st) = self.state.lock() {
            let until = Instant::now() + duration;
            st.cooldown_until = Some(st.cooldown_until.map_or(until, |cur| cur.max(until)));
        }
    }
}

struct TimedSearchCache {
    entries: Mutex<VecDeque<(String, Instant, Vec<Candidate>)>>,
    ttl: Duration,
    cap: usize,
}

impl TimedSearchCache {
    fn new(ttl: Duration, cap: usize) -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            ttl,
            cap,
        }
    }

    fn get(&self, key: &str) -> Option<Vec<Candidate>> {
        let mut guard = self.entries.lock().ok()?;
        let now = Instant::now();
        let pos = guard.iter().position(|(k, _, _)| k == key)?;
        if guard[pos].1 <= now {
            guard.remove(pos);
            return None;
        }
        let item = guard.remove(pos)?;
        let out = item.2.clone();
        guard.push_back(item);
        Some(out)
    }

    fn put(&self, key: String, value: Vec<Candidate>) {
        if let Ok(mut guard) = self.entries.lock() {
            if let Some(pos) = guard.iter().position(|(k, _, _)| k == &key) {
                guard.remove(pos);
            }
            while guard.len() >= self.cap {
                guard.pop_front();
            }
            guard.push_back((key, Instant::now() + self.ttl, value));
        }
    }
}

static LRCLIB_LIMITER: OnceLock<RateLimiter> = OnceLock::new();
static LRCLIB_CACHE: OnceLock<TimedSearchCache> = OnceLock::new();
static MB_LIMITER: OnceLock<RateLimiter> = OnceLock::new();
static MB_CACHE: OnceLock<TimedSearchCache> = OnceLock::new();

pub(crate) fn lrclib_limiter() -> &'static RateLimiter {
    LRCLIB_LIMITER.get_or_init(|| {
        RateLimiter::new(Duration::from_millis(300), Duration::from_secs(120))
    })
}

pub(crate) fn musicbrainz_limiter() -> &'static RateLimiter {
    MB_LIMITER.get_or_init(|| {
        RateLimiter::new(Duration::from_millis(1_100), Duration::from_secs(60))
    })
}

fn is_uuid36(s: &str) -> bool {
    s.len() == 36
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
}

pub fn search(query: &str, source: &str) -> Result<Vec<Candidate>> {
    match source {
        "AMLL" | "LunaBeat" => return indexes::search(query, source),
        "酷我音乐" | "MusicBrainz" | "LRCLIB" => {}
        _ => return providers::search(query, source),
    }
    let client = client()?;
    if source == "LRCLIB" {
        let key = query.trim().to_lowercase();
        let cache = LRCLIB_CACHE.get_or_init(|| TimedSearchCache::new(Duration::from_secs(300), 64));
        if let Some(hit) = cache.get(&key) {
            return Ok(hit);
        }
        let raw = lrclib_limiter()
            .get_with_backoff(3, Duration::from_secs(6), || {
                client
                    .get("https://lrclib.net/api/v2/search")
                    .header("Accept", "application/json")
                    .query(&[("q", query)])
            })
            .or_else(|_| {
                lrclib_limiter().get_with_backoff(2, Duration::from_secs(5), || {
                    client
                        .get("https://lrclib.net/api/search")
                        .header("Accept", "application/json")
                        .query(&[("q", query)])
                })
            })?;
        let rows = parse_search(&raw, source)?;
        cache.put(key, rows.clone());
        return Ok(rows);
    }
    if source == "MusicBrainz" {
        let key = query.trim().to_lowercase();
        let cache = MB_CACHE.get_or_init(|| TimedSearchCache::new(Duration::from_secs(300), 64));
        if let Some(hit) = cache.get(&key) {
            return Ok(hit);
        }
        let raw = musicbrainz_limiter().get_with_backoff(4, Duration::from_millis(5_200), || {
            client
                .get("https://musicbrainz.org/ws/2/recording")
                .header("Accept", "application/json")
                .query(&[("query", query), ("fmt", "json"), ("limit", "25")])
        })?;
        let rows = parse_search(&raw, source)?;
        cache.put(key, rows.clone());
        return Ok(rows);
    }
    let request = client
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
        ]);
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
                let rid = {
                    let primary = text(&item["MUSICRID"]);
                    if primary.is_empty() {
                        text(&item["DC_TARGETID"])
                    } else {
                        primary
                    }
                };
                let Some(id) = rid.trim_start_matches("MUSIC_").parse().ok() else {
                    continue;
                };
                let title = {
                    let s = unescape_html(&text(&item["SONGNAME"]));
                    if s.is_empty() {
                        unescape_html(&text(&item["NAME"]))
                    } else {
                        s
                    }
                };
                let mut c = candidate(
                    Some(id),
                    title,
                    unescape_html(&text(&item["ARTIST"])),
                    unescape_html(&text(&item["ALBUM"])),
                    text(&item["DURATION"]).parse().unwrap_or_default(),
                );
                c.external_ids.insert("kuwoId".into(), id.to_string());
                if let Some(path) = item["web_albumpic_short"].as_str() {
                    let suffix = path.strip_prefix("120/").unwrap_or(path);
                    if !suffix.is_empty() {
                        c.image = cover_url(&format!(
                            "https://img1.kuwo.cn/star/albumcover/500/{suffix}"
                        ));
                    }
                }
                if c.image.is_empty() {
                    c.image = cover_url(&text(&item["hts_MVPIC"]));
                }
                c
            }
            "MusicBrainz" => {
                let artist = item["artist-credit"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| {
                        let name = text(&a["name"]);
                        let base = if name.is_empty() {
                            text(&a["artist"]["name"])
                        } else {
                            name
                        };
                        base + &text(&a["joinphrase"])
                    })
                    .collect::<String>();
                let release = &item["releases"][0];
                let mbid = text(&item["id"]);
                let mut c = candidate(
                    None,
                    text(&item["title"]),
                    artist,
                    text(&release["title"]),
                    item["length"].as_u64().unwrap_or_default() / 1000,
                );
                if !mbid.is_empty() {
                    c.id = Some(mbid.clone());
                    c.external_ids.insert("mbRecordingId".into(), mbid);
                }
                if let Some([isrc]) = item["isrcs"].as_array().map(Vec::as_slice) {
                    c.external_ids.insert("isrc".into(), text(isrc));
                }
                let release_id = text(&release["id"]);
                if is_uuid36(&release_id) {
                    c.context.insert("releaseId".into(), release_id.clone());
                    c.image = cover_url(&format!(
                        "https://coverartarchive.org/release/{release_id}/front-500"
                    ));
                }
                let album_artist = release["artist-credit"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| {
                        let name = text(&a["name"]);
                        if name.is_empty() {
                            text(&a["artist"]["name"])
                        } else {
                            name
                        }
                    })
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ");
                if !album_artist.is_empty() {
                    c.fields.insert("albumArtist".into(), album_artist);
                }
                let date = {
                    let rd = text(&release["date"]);
                    if rd.is_empty() {
                        text(&item["first-release-date"])
                    } else {
                        rd
                    }
                };
                if !date.is_empty() {
                    c.fields.insert("date".into(), date);
                }
                let track_no = text(&release["media"][0]["track"][0]["number"]);
                if !track_no.is_empty() {
                    c.fields.insert("track".into(), track_no);
                }
                let disc_no = text(&release["media"][0]["position"]);
                if !disc_no.is_empty() {
                    c.fields.insert("disc".into(), disc_no);
                }
                c
            }
            _ => {
                // LRCLIB
                let title = {
                    let t = text(&item["trackName"]);
                    if t.is_empty() { text(&item["name"]) } else { t }
                };
                let secs = item["duration"]
                    .as_f64()
                    .filter(|&d| d.is_finite() && d > 0.0 && d < 86_400.0)
                    .unwrap_or_default()
                    .round() as u64;
                let mut c = candidate(
                    item["id"].as_u64(),
                    title,
                    text(&item["artistName"]),
                    text(&item["albumName"]),
                    secs,
                );
                let hint = if item["hasWordSync"].as_bool() == Some(true) {
                    Some("word")
                } else if item["hasSyncedLyrics"].as_bool() == Some(true)
                    || item["syncedLyrics"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                {
                    Some("line")
                } else if item["plainLyrics"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
                {
                    Some("plain")
                } else {
                    None
                };
                c.quality_hint = hint.map(str::to_owned);
                c
            }
        };
        if !result.fields["title"].is_empty() {
            list.push(result);
        }
    }
    Ok(list)
}

#[allow(dead_code)]
pub fn lyrics(id: &str, source: &str) -> Result<String> {
    lyrics_with_context(id, source, None)
}

pub fn lyrics_with_context(
    id: &str,
    source: &str,
    context: Option<&BTreeMap<String, String>>,
) -> Result<String> {
    match source {
        "AMLL" | "LunaBeat" => return indexes::fetch(id, source),
        "网易云音乐" => return crate::online::lyrics(id.parse()?),
        "酷我音乐" | "LRCLIB" => {}
        _ => return providers::fetch_with_context(id, source, context),
    }
    let id: u64 = id.parse()?;
    let client = client()?;
    if source == "酷我音乐" {
        let encrypted = crate::codecs::kuwo_encrypt_params(&id.to_string());
        if let Ok(raw_bytes) = get_bytes(
            client
                .get(format!("https://newlyric.kuwo.cn/newlyric.lrc?{encrypted}"))
                .header("Referer", "https://www.kuwo.cn/"),
        ) && let Ok(decoded) = crate::codecs::decode_kuwo_lrcx(&raw_bytes)
            && let Ok(lines) = crate::codecs::parse_kuwo_lrcx(&decoded)
            && !lines.is_empty()
        {
            ensure!(
                !crate::codecs::is_instrumental_lines(&lines),
                "这首歌是纯音乐"
            );
            if let Ok(rendered) = crate::codecs::render_lossless(&lines, &[]) {
                return Ok(rendered);
            }
        }
        let raw = get(client
            .get("https://m.kuwo.cn/newh5/singles/songinfoandlrc")
            .header("Referer", "https://www.kuwo.cn/")
            .query(&[("musicId", id), ("httpsStatus", 1)]))?;
        return parse_lyrics(&serde_json::from_str(&raw)?, source);
    }
    let raw = lrclib_limiter().get_with_backoff(3, Duration::from_secs(6), || {
        client
            .get(format!("https://lrclib.net/api/get/{id}"))
            .header("Accept", "application/json")
    })?;
    parse_lyrics(&serde_json::from_str(&raw)?, source)
}

fn granularity_rank(g: &str) -> u8 {
    match g {
        "word" => 2,
        "line" => 1,
        _ => 0,
    }
}

pub fn parse_lyrics(json: &Value, source: &str) -> Result<String> {
    if source == "LRCLIB" {
        let from_file = json["lyricsfile"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| crate::codecs::parse_lyricsfile(s).ok());
        if let Some(ref lf) = from_file
            && !lf.lines.is_empty()
            && crate::codecs::classify_granularity(&lf.lines) == "word"
        {
            ensure!(
                !crate::codecs::is_instrumental_lines(&lf.lines),
                "这首歌是纯音乐"
            );
            return crate::codecs::render_lossless(&lf.lines, &[]);
        }

        let synced_raw = json["syncedLyrics"]
            .as_str()
            .filter(|v| !v.trim().is_empty());
        if let Some(synced) = synced_raw {
            let synced_lines = crate::codecs::parse_auto(synced).ok();
            let synced_rank = synced_lines
                .as_deref()
                .map(|l| granularity_rank(crate::codecs::classify_granularity(l)))
                .unwrap_or(1);
            let file_rank = from_file
                .as_ref()
                .filter(|lf| !lf.lines.is_empty())
                .map(|lf| granularity_rank(crate::codecs::classify_granularity(&lf.lines)))
                .unwrap_or(0);
            if synced_rank >= file_rank {
                if let Some(ref lines) = synced_lines {
                    ensure!(!crate::codecs::is_instrumental_lines(lines), "这首歌是纯音乐");
                }
                return Ok(synced.to_owned());
            }
        }

        if let Some(lf) = from_file {
            if !lf.lines.is_empty() {
                ensure!(
                    !crate::codecs::is_instrumental_lines(&lf.lines),
                    "这首歌是纯音乐"
                );
                return crate::codecs::render_lossless(&lf.lines, &[]);
            }
            if lf.instrumental {
                anyhow::bail!("这首歌是纯音乐");
            }
        }

        if json["instrumental"].as_bool() == Some(true) {
            anyhow::bail!("这首歌是纯音乐");
        }

        let plain = json["plainLyrics"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .context("暂无可用歌词，请选择其他版本")?;
        return Ok(plain.to_owned());
    }

    let lyrics = json["data"]["lrclist"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let seconds = row["time"]
                .as_f64()
                .or_else(|| row["time"].as_str()?.parse().ok())?;
            let words = unescape_html(row["lineLyric"].as_str()?).trim().to_owned();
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
        .join("\n");
    ensure!(!lyrics.is_empty(), "暂无可用歌词，请选择其他版本");
    Ok(lyrics)
}
