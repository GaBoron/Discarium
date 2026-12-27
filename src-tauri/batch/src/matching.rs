use super::*;
use serde_json::json;
use std::{path::Path, time::Duration};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Candidate {
    pub fields: Fields,
    pub seconds: u64,
    pub id: Option<String>,
    pub image: String,
    pub source: String,
}

pub trait Provider: Send + Sync + 'static {
    fn current(&self, song: &Song) -> bool;
    fn search(&self, source: &str, query: &str) -> Response<Vec<Candidate>>;
    fn lyrics(&self, c: &Candidate) -> Response<String>;
    fn render(&self, raw: &str, options: &Options) -> Response<String>;
    fn cover(&self, c: &Candidate) -> Response<String>;
    fn rate_group<'a>(&self, source: &'a str) -> &'a str {
        source
    }
    fn interval(&self, source: &str) -> Duration;
    // The adapter can supply the shared recording matcher when available.
    fn conflicts(&self, song: &Song, c: &Candidate) -> Vec<String> {
        strict_conflicts(song, c)
    }
}

fn field<'a>(f: &'a Fields, key: &str) -> &'a str {
    f.get(key).map(|s| s.trim()).unwrap_or_default()
}
fn artists(s: &str) -> BTreeSet<String> {
    s.split(['/', '、', ';', '\n', '&', '；'])
        .map(|a| a.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

// Until the shared scorer lands, only exact recording evidence can qualify.
// Never strip edition markers or infer a match from lyric completeness.
fn strict_conflicts(song: &Song, c: &Candidate) -> Vec<String> {
    let mut reasons = Vec::new();
    let local = &song.fields;
    let remote = &c.fields;
    for key in ["isrc", "platform_id", "title", "album"] {
        let a = field(local, key).to_lowercase();
        let b = field(remote, key).to_lowercase();
        if (key == "title" && a.is_empty())
            || (!a.is_empty() && a != b && (key == "title" || key == "album" || !b.is_empty()))
        {
            reasons.push(key.into());
        }
    }
    let names = artists(field(local, "artist"));
    if names.is_empty() || names != artists(field(remote, "artist")) {
        reasons.push("artist".into())
    }
    if song.seconds == 0 || c.seconds == 0 || song.seconds.abs_diff(c.seconds) > 2 {
        reasons.push("duration".into())
    }
    reasons
}

#[derive(Serialize)]
struct Choice {
    candidate: Candidate,
    conflicts: Vec<String>,
}

pub struct Matcher<P>(pub P);
impl<P: Provider> Matcher<P> {
    fn draft(&self, c: &Claim, r: &Requests) -> Report {
        let song = &c.song;
        let o = &c.options;
        let title = field(&song.fields, "title");
        let query = if title.is_empty() {
            Path::new(&song.path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string()
        } else {
            format!("{} {}", title, field(&song.fields, "artist"))
                .trim()
                .to_string()
        };
        if query.is_empty() {
            return (Outcome::Permanent, json!({"error":"empty_query"}));
        }
        let mut errors = Vec::new();
        let mut choices = Vec::new();
        for source in &o.sources {
            let found = r.fetch(
                c,
                self.0.rate_group(source),
                format!("search:{source}:{query}"),
                self.0.interval(source),
                || self.0.search(source, &query),
            );
            match found {
                Err(Failure::Cancelled) => return (Outcome::Expired, json!({})),
                Err(e) => errors.push((source.as_str(), "search", e)),
                Ok(list) => {
                    for mut candidate in list.into_iter().take(25) {
                        candidate.source = source.clone();
                        if candidate.fields.values().any(|v| v.len() > 2048)
                            || candidate.image.len() > 2048
                        {
                            errors.push((source.as_str(), "search", Failure::Invalid));
                            continue;
                        }
                        choices.push(Choice {
                            conflicts: self.0.conflicts(song, &candidate),
                            candidate,
                        });
                    }
                }
            }
        }
        choices.sort_by_key(|v| v.conflicts.len());
        let exact = choices
            .iter()
            .take_while(|v| v.conflicts.is_empty())
            .count();
        choices.truncate(5);
        let mut changes = Fields::new();
        let mut missing = Vec::new();
        for k in &o.fields {
            if song.missing(k) {
                missing.push(k)
            }
        }
        if exact == 1 {
            let best = &choices[0].candidate;
            let source = &best.source;
            for k in &o.fields {
                if !song.wants(o, k) {
                    continue;
                }
                let value = match k.as_str() {
                    "lyrics" => match &best.id {
                        Some(id) => r
                            .fetch(
                                c,
                                self.0.rate_group(source),
                                format!("lyrics:{source}:{id}"),
                                self.0.interval(source),
                                || self.0.lyrics(best),
                            )
                            .and_then(|raw| self.0.render(&raw, o)),
                        None => Err(Failure::Unavailable),
                    },
                    "cover" if !best.image.is_empty() => r.fetch(
                        c,
                        self.0.rate_group(source),
                        format!("cover:{}", best.image),
                        self.0.interval(source),
                        || self.0.cover(best),
                    ),
                    "cover" => Err(Failure::Unavailable),
                    _ => Ok(field(&best.fields, k).to_string()),
                };
                match value {
                    Ok(v) if v.len() > 320 * 1024 => {
                        errors.push((source, k.as_str(), Failure::Invalid))
                    }
                    Ok(v) if !v.trim().is_empty() && v != field(&song.fields, k) => {
                        changes.insert(k.clone(), v);
                    }
                    Err(e) => errors.push((source, k.as_str(), e)),
                    _ => {}
                }
            }
        }
        let outcome = if !choices.is_empty() && (exact != 1 || o.review_all) {
            Outcome::Ambiguous
        } else if !changes.is_empty() {
            Outcome::Review
        } else if errors.iter().any(|(_, _, e)| e.transient()) {
            Outcome::Temporary
        } else if errors.iter().any(|(_, _, e)| *e != Failure::Unavailable) {
            Outcome::Permanent
        } else {
            Outcome::Unmatched
        };
        (
            outcome,
            json!({"choices":choices,"exact":exact,"changes":changes,"missing":missing,"errors":errors}),
        )
    }
}
impl<P: Provider> Processor for Matcher<P> {
    fn process(&self, c: &Claim, r: &Requests) -> Report {
        if !self.0.current(&c.song) {
            return (Outcome::Expired, json!({"error":"snapshot"}));
        }
        let report = self.draft(c, r);
        if self.0.current(&c.song) {
            report
        } else {
            (Outcome::Expired, json!({"error":"snapshot"}))
        }
    }
}
