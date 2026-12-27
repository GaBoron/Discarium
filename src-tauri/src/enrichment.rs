use crate::catalogs::{cover_url, get, musicbrainz_limiter};
use crate::online::{Candidate, clean_number, client, epoch_to_date, text};
use anyhow::{Context, Result, anyhow, ensure};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(604_800); // 7 days
pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(120); // 2 minutes
pub const DEFAULT_CACHE_CAP: usize = 128;

const KUGOU_DETAIL_SALT: &str = "OIlwieks28dk2k092lksi2UIkp";
const NOTICE_COOLDOWN: &str = "详情补充暂不可用，已保留基础信息。";
const NOTICE_FAILED: &str = "详情补充未完成，已保留基础信息；可稍后重试。";

#[derive(Serialize, Clone, Debug)]
pub struct EnrichedCandidate {
    pub candidate: Candidate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[derive(Default, Clone, Debug)]
pub struct DetailPatch {
    pub fields: BTreeMap<String, String>,
    pub image: Option<String>,
    pub partial: bool,
}

impl DetailPatch {
    fn result(&self, base: &Candidate) -> EnrichedCandidate {
        EnrichedCandidate {
            candidate: self.apply_to(base),
            notice: self.partial.then(|| NOTICE_FAILED.into()),
        }
    }

    fn apply_to(&self, base: &Candidate) -> Candidate {
        let mut out = base.clone();
        for (k, v) in &self.fields {
            if !v.trim().is_empty() {
                out.fields.insert(k.clone(), v.clone());
            }
        }
        if let Some(ref img) = self.image
            && !img.is_empty()
        {
            out.image = img.clone();
        }
        out
    }
}

pub struct EnrichmentCache {
    state: Mutex<CacheState>,
    active: Mutex<BTreeMap<String, Weak<Mutex<()>>>>,
    ttl: Duration,
    cooldown: Duration,
    cap: usize,
}

#[derive(Default)]
struct CacheState {
    entries: VecDeque<(String, Instant, DetailPatch)>,
    failures: VecDeque<(String, Instant)>,
}

impl EnrichmentCache {
    pub fn new(ttl: Duration, cooldown: Duration, cap: usize) -> Self {
        Self {
            state: Mutex::new(CacheState::default()),
            ttl,
            cooldown,
            cap: cap.max(1),
            active: Mutex::default(),
        }
    }

    pub fn enrich_with<N, L>(
        &self,
        key: &str,
        base: &Candidate,
        now: N,
        loader: L,
    ) -> EnrichedCandidate
    where
        N: Fn() -> Instant,
        L: FnOnce() -> Result<DetailPatch>,
    {
        // Serialize requests for one edition only. Recheck the TTL after waiting
        // so concurrent callers share both successful patches and failure cooldowns.
        let gate = {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            active.retain(|_, weak| weak.strong_count() > 0);
            let slot = active.entry(key.to_owned()).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let gate = Arc::new(Mutex::new(()));
                *slot = Arc::downgrade(&gate);
                gate
            })
        };
        let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
        let current = now();
        {
            if let Ok(mut st) = self.state.lock() {
                if let Some(pos) = st.entries.iter().position(|(k, _, _)| k == key) {
                    if st.entries[pos].1 > current {
                        let item = st.entries.remove(pos).unwrap();
                        let patch = item.2.clone();
                        st.entries.push_back(item);
                        return patch.result(base);
                    }
                    st.entries.remove(pos);
                }
                if let Some(pos) = st.failures.iter().position(|(k, _)| k == key) {
                    if st.failures[pos].1 > current {
                        return EnrichedCandidate {
                            candidate: base.clone(),
                            notice: Some(NOTICE_COOLDOWN.into()),
                        };
                    }
                    st.failures.remove(pos);
                }
            }
        }

        match loader() {
            Ok(patch) => {
                let finished = now();
                if let Ok(mut st) = self.state.lock() {
                    if let Some(pos) = st.failures.iter().position(|(k, _)| k == key) {
                        st.failures.remove(pos);
                    }
                    if let Some(pos) = st.entries.iter().position(|(k, _, _)| k == key) {
                        st.entries.remove(pos);
                    }
                    while st.entries.len() >= self.cap {
                        st.entries.pop_front();
                    }
                    let ttl = if patch.partial {
                        self.cooldown
                    } else {
                        self.ttl
                    };
                    st.entries
                        .push_back((key.to_owned(), finished + ttl, patch.clone()));
                }
                patch.result(base)
            }
            Err(_) => {
                let finished = now();
                if let Ok(mut st) = self.state.lock() {
                    if let Some(pos) = st.failures.iter().position(|(k, _)| k == key) {
                        st.failures.remove(pos);
                    }
                    while st.failures.len() >= self.cap {
                        st.failures.pop_front();
                    }
                    st.failures
                        .push_back((key.to_owned(), finished + self.cooldown));
                }
                EnrichedCandidate {
                    candidate: base.clone(),
                    notice: Some(NOTICE_FAILED.into()),
                }
            }
        }
    }
}

static CACHE: OnceLock<EnrichmentCache> = OnceLock::new();

fn shared_cache() -> &'static EnrichmentCache {
    CACHE.get_or_init(|| {
        EnrichmentCache::new(DEFAULT_CACHE_TTL, DEFAULT_COOLDOWN, DEFAULT_CACHE_CAP)
    })
}

fn join_unique(values: impl IntoIterator<Item = String>) -> String {
    let mut out = Vec::new();
    for raw in values {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing: &String| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out.join("\n")
}

pub fn split_people(raw: &str) -> String {
    let mut people = Vec::new();
    for part in raw.split(|c| matches!(c, '、' | '/' | ',' | '，' | ';' | '；' | '&')) {
        let trimmed = part.trim();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.is_empty()
            || matches!(
                lower.as_str(),
                "未知" | "暂无" | "无" | "佚名" | "unknown" | "none"
            )
        {
            continue;
        }
        if !people.iter().any(|p: &String| p == trimmed) {
            people.push(trimmed.to_owned());
        }
    }
    people.join("\n")
}

// --- Pure parsers for each source's detail response ---

pub fn parse_musicbrainz_detail(recording: &Value) -> DetailPatch {
    let mut patch = DetailPatch::default();
    let genres = join_unique(
        recording["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| text(&g["name"])),
    );
    if !genres.is_empty() {
        patch.fields.insert("genre".into(), genres);
    }
    let works = recording["relations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|relation| relation.get("work"));
    let mut composers = Vec::new();
    let mut lyricists = Vec::new();
    for rel in works.flat_map(|work| work["relations"].as_array().into_iter().flatten()) {
        let kind = text(&rel["type"]).to_ascii_lowercase();
        let artist = text(&rel["artist"]["name"]);
        if artist.is_empty() {
            continue;
        }
        if matches!(kind.as_str(), "composer" | "writer") {
            composers.push(artist.clone());
        }
        if matches!(kind.as_str(), "lyricist" | "writer") {
            lyricists.push(artist);
        }
    }
    let c = join_unique(composers);
    if !c.is_empty() {
        patch.fields.insert("composer".into(), c);
    }
    let l = join_unique(lyricists);
    if !l.is_empty() {
        patch.fields.insert("lyricist".into(), l);
    }
    patch
}

pub fn parse_netease_album_detail(root: &Value, expected_album_id: &str) -> Result<DetailPatch> {
    ensure!(root["code"] == 200, "网易云专辑详情不可用");
    let album = &root["album"];
    let actual_id = text(&album["id"]);
    ensure!(actual_id == expected_album_id, "网易云专辑编号不匹配");
    let mut patch = DetailPatch::default();
    let mut album_artists = join_unique(
        album["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| text(&a["name"])),
    );
    if album_artists.is_empty() {
        album_artists = text(&album["artist"]["name"]).trim().to_owned();
    }
    if !album_artists.is_empty() {
        patch.fields.insert("albumArtist".into(), album_artists);
    }
    let date = epoch_to_date(album["publishTime"].as_u64());
    if !date.is_empty() {
        patch.fields.insert("date".into(), date);
    }
    let pic = cover_url(&text(&album["picUrl"]));
    if !pic.is_empty() {
        patch.image = Some(pic);
    }
    Ok(patch)
}

pub fn parse_qq_detail(root: &Value) -> Result<DetailPatch> {
    let ok_code = |v: &Value| v == 0 || v == "0";
    ensure!(
        ok_code(&root["code"]) && ok_code(&root["song"]["code"]),
        "QQ 详情不可用"
    );
    let mut patch = DetailPatch::default();
    let info = &root["song"]["data"]["info"];
    let genre = join_unique(
        info["genre"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| text(&v["value"])),
    );
    if !genre.is_empty() {
        patch.fields.insert("genre".into(), genre);
    }
    let lang = join_unique(
        info["lan"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| text(&v["value"])),
    );
    if !lang.is_empty() {
        patch.fields.insert("language".into(), lang);
    }
    if ok_code(&root["album"]["code"]) {
        let album_artist = join_unique(
            root["album"]["data"]["singer"]["singerList"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| text(&s["name"])),
        );
        if !album_artist.is_empty() {
            patch.fields.insert("albumArtist".into(), album_artist);
        }
    }
    Ok(patch)
}

pub fn parse_kugou_detail(
    audio_json: Option<&Value>,
    audio_id: Option<&str>,
    album_json: Option<&Value>,
    album_id: Option<&str>,
) -> DetailPatch {
    let mut patch = DetailPatch::default();
    if let (Some(data), Some(aid)) = (audio_json, audio_id)
        && data["error_code"].as_i64().unwrap_or(0) == 0
        && let Some(row) = data["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| text(&r["base"]["album_audio_id"]) == aid)
    {
        let lang = text(&row["base"]["language"]).trim().to_owned();
        if !lang.is_empty() {
            patch.fields.insert("language".into(), lang);
        }
        let track = clean_number(&text(&row["extra"]["sort"]));
        if !track.is_empty() {
            patch.fields.insert("track".into(), track);
        }
        let disc = clean_number(&text(&row["extra"]["disc"]));
        if !disc.is_empty() {
            patch.fields.insert("disc".into(), disc);
        }
        let composer = split_people(&text(&row["extra"]["composer"]));
        if !composer.is_empty() {
            patch.fields.insert("composer".into(), composer);
        }
        let lyricist = split_people(&text(&row["extra"]["lyrics"]));
        if !lyricist.is_empty() {
            patch.fields.insert("lyricist".into(), lyricist);
        }
    }
    if let (Some(data), Some(albid)) = (album_json, album_id)
        && data["error_code"].as_i64().unwrap_or(0) == 0
        && let Some(row) = data["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| text(&r["album_id"]) == albid)
    {
        let album_artist = join_unique(
            row["authors"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| text(&a["author_name"])),
        );
        if !album_artist.is_empty() {
            patch.fields.insert("albumArtist".into(), album_artist);
        }
        let img = cover_url(&text(&row["img"]).replace("{size}", "800"));
        if !img.is_empty() {
            patch.image = Some(img);
        }
    }
    patch
}

pub fn parse_soda_detail(root: &Value) -> DetailPatch {
    let track = if root["seo_track"]["track"].is_object() {
        &root["seo_track"]["track"]
    } else {
        &root["track"]
    };
    let mut temp = Candidate::default();
    crate::catalogs::providers::apply_soda_track_fields(track, &mut temp);
    let mut patch = DetailPatch::default();
    for (k, v) in temp.fields {
        if !v.trim().is_empty() {
            patch.fields.insert(k, v);
        }
    }
    if !temp.image.is_empty() {
        patch.image = Some(temp.image);
    }
    patch
}

// --- Network loaders ---

fn kugou_gateway_post(http: &Client, path: &str, tid: &str, body: &str) -> Result<Value> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    let mid = crate::codecs::md5_hex(now.as_bytes());
    let mut params = BTreeMap::from([
        ("appid", "1005".to_owned()),
        ("clienttime", now.clone()),
        ("clientver", "20489".to_owned()),
        ("dfid", "-".to_owned()),
        ("mid", mid.clone()),
        ("uuid", "-".to_owned()),
    ]);
    let joined: String = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let sig = crate::codecs::md5_hex(
        format!("{KUGOU_DETAIL_SALT}{joined}{body}{KUGOU_DETAIL_SALT}").as_bytes(),
    );
    params.insert("signature", sig);
    let pairs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let raw = get(http
        .post(format!("https://gateway.kugou.com/kmr/v2/{path}"))
        .header("x-router", "openapi.kugou.com")
        .header("KG-TID", tid)
        .header("dfid", "-")
        .header("mid", &mid)
        .header("clienttime", &now)
        .header(
            "User-Agent",
            "Android15-1070-11083-46-0-DiscoveryDRADProtocol-wifi",
        )
        .header("Content-Type", "application/json; charset=utf-8")
        .query(&pairs)
        .body(body.to_owned()))?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn release_fields(
    release: &Value,
    release_id: &str,
    recording_id: &str,
) -> Result<BTreeMap<String, String>> {
    ensure!(text(&release["id"]) == release_id, "发行编号不匹配");
    let mut tracks = release["media"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|disc| {
            disc["tracks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |track| (disc, track))
        })
        .filter(|(_, track)| track["recording"]["id"].as_str() == Some(recording_id));
    let (disc, track) = tracks.next().context("发行中未找到所选录音")?;
    let mut fields = BTreeMap::new();
    let artists = join_unique(
        release["artist-credit"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|credit| {
                let name = text(&credit["name"]);
                if name.trim().is_empty() {
                    text(&credit["artist"]["name"])
                } else {
                    name
                }
            }),
    );
    for (key, value) in [("albumArtist", artists), ("date", text(&release["date"]))] {
        if !value.trim().is_empty() {
            fields.insert(key.into(), value);
        }
    }
    // Bonus discs can repeat the same recording. Never guess which occurrence was selected.
    if tracks.next().is_none() {
        for (key, number) in [("track", &track["position"]), ("disc", &disc["position"])] {
            let value = clean_number(&text(number));
            if !value.is_empty() {
                fields.insert(key.into(), value);
            }
        }
    }
    Ok(fields)
}

fn mb_lookup(http: &Client, entity: &str, id: &str, include: &str) -> Result<Value> {
    ensure!(
        uuid::Uuid::try_parse(id)?.hyphenated().to_string() == id,
        "无效的 MusicBrainz 编号"
    );
    let raw = musicbrainz_limiter().get_with_backoff(4, Duration::from_millis(5_200), || {
        http.get(format!("https://musicbrainz.org/ws/2/{entity}/{id}"))
            .header("Accept", "application/json")
            .query(&[("fmt", "json"), ("inc", include)])
    })?;
    let data: Value = serde_json::from_str(&raw)?;
    ensure!(text(&data["id"]) == id, "MusicBrainz 编号不匹配");
    Ok(data)
}

fn load_detail(candidate: &Candidate, source: &str) -> Result<DetailPatch> {
    let http = client()?;
    match source {
        "MusicBrainz" => {
            let mbid = candidate
                .id
                .as_deref()
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
                .context("缺少 MusicBrainz 录音编号")?;
            let recording = mb_lookup(
                &http,
                "recording",
                mbid,
                "work-rels work-level-rels artist-rels genres",
            );
            let mut patch = match recording {
                Ok(data) => parse_musicbrainz_detail(&data),
                Err(_) => DetailPatch {
                    partial: true,
                    ..Default::default()
                },
            };
            if let Some(release_id) = candidate.context.get("releaseId") {
                match mb_lookup(&http, "release", release_id, "recordings artist-credits")
                    .and_then(|data| release_fields(&data, release_id, mbid))
                {
                    Ok(fields) => patch.fields.extend(fields),
                    Err(_) => patch.partial = true,
                }
            }
            Ok(patch)
        }
        "网易云音乐" => {
            let Some(album_id) = candidate
                .context
                .get("albumId")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            else {
                return Ok(DetailPatch::default());
            };
            let raw = get(http
                .get(format!("https://music.163.com/api/album/{album_id}"))
                .header("Referer", "https://music.163.com/"))?;
            let root: Value = serde_json::from_str(&raw)?;
            parse_netease_album_detail(&root, album_id)
        }
        "QQ音乐" => {
            let mid = candidate
                .id
                .as_deref()
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                .context("缺少 QQ 曲目编号")?;
            let mut body = json!({
                "comm": {"ct": 19, "cv": 1873},
                "song": {
                    "module": "music.pf_song_detail_svr",
                    "method": "get_song_detail_yqq",
                    "param": {"song_type": 0, "song_mid": mid}
                }
            });
            if let Some(album_mid) = candidate
                .context
                .get("albumMid")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            {
                body["album"] = json!({
                    "module": "music.musichallAlbum.AlbumInfoServer",
                    "method": "GetAlbumDetail",
                    "param": {"albumMid": album_mid}
                });
            }
            let raw = get(http
                .post("https://shu6.y.qq.com/cgi-bin/musicu.fcg")
                .header("Referer", "https://y.qq.com/")
                .header("Content-Type", "application/json; charset=utf-8")
                .json(&body))?;
            let root: Value = serde_json::from_str(&raw)?;
            parse_qq_detail(&root)
        }
        "酷狗音乐" => {
            let audio_id = candidate
                .context
                .get("albumAudioId")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
            let album_id = candidate
                .context
                .get("albumId")
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
            if audio_id.is_none() && album_id.is_none() {
                return Ok(DetailPatch::default());
            }
            let audio_json = if let Some(aid) = audio_id {
                let id_num: u64 = aid.parse()?;
                let body = json!({"data": [{"entity_id": id_num}], "fields": "base,extra,tags"})
                    .to_string();
                kugou_gateway_post(&http, "audio", "238", &body).ok()
            } else {
                None
            };
            let album_json = if let Some(albid) = album_id {
                let id_num: u64 = albid.parse()?;
                let body = json!({"data": [{"album_id": id_num}], "fields": "album_id,authors,img", "is_buy": 0})
                    .to_string();
                kugou_gateway_post(&http, "albums", "255", &body).ok()
            } else {
                None
            };
            if audio_json.is_none() && album_json.is_none() {
                return Err(anyhow!("酷狗详情不可用"));
            }
            Ok(parse_kugou_detail(
                audio_json.as_ref(),
                audio_id.map(String::as_str),
                album_json.as_ref(),
                album_id.map(String::as_str),
            ))
        }
        "汽水音乐" => {
            let id = candidate
                .id
                .as_deref()
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                .context("缺少汽水曲目编号")?;
            let data = crate::catalogs::providers::soda(&http, "seo_track", id)?;
            Ok(parse_soda_detail(&data))
        }
        _ => Ok(DetailPatch::default()),
    }
}

pub fn enrich(candidate: &Candidate, source: &str) -> EnrichedCandidate {
    if !matches!(
        source,
        "MusicBrainz" | "网易云音乐" | "QQ音乐" | "酷狗音乐" | "汽水音乐"
    ) {
        return EnrichedCandidate {
            candidate: candidate.clone(),
            notice: None,
        };
    }
    let Some(id) = candidate.id.as_deref().filter(|s| !s.is_empty()) else {
        return EnrichedCandidate {
            candidate: candidate.clone(),
            notice: None,
        };
    };
    let key = detail_key(source, id, candidate);
    shared_cache().enrich_with(&key, candidate, Instant::now, || {
        load_detail(candidate, source)
    })
}

pub fn detail_key(source: &str, id: &str, candidate: &Candidate) -> String {
    json!([source, id, candidate.context]).to_string()
}
