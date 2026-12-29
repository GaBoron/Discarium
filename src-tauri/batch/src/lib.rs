mod store;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub use store::*;

pub type Fields = BTreeMap<String, String>;

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub fields: BTreeSet<String>,
    pub sources: Vec<String>,
    pub replace_existing: bool,
    pub missing_any: BTreeSet<String>,
    pub format: Option<String>,
    pub translation: bool,
    pub roman: bool,
    pub word_timing: bool,
    pub review_all: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Song {
    pub path: String,
    pub stamp: String,
    pub seconds: u64,
    pub fields: Fields,
    pub occupied: BTreeSet<String>,
}
impl Song {
    pub fn missing(&self, key: &str) -> bool {
        !self.occupied.contains(key) && self.fields.get(key).is_none_or(|s| s.trim().is_empty())
    }
    pub fn eligible(&self, o: &Options) -> bool {
        (o.missing_any.is_empty() || o.missing_any.iter().any(|k| self.missing(k)))
            && o.fields.iter().any(|k| self.wants(o, k))
    }
    pub fn wants(&self, o: &Options, key: &str) -> bool {
        o.fields.contains(key) && (o.replace_existing || self.missing(key))
    }
}

#[derive(Clone, Debug)]
pub enum NewItem {
    Ready(Song),
    Failed { path: String, detail: String },
}
impl NewItem {
    pub fn path(&self) -> &str {
        match self {
            Self::Ready(song) => &song.path,
            Self::Failed { path, .. } => path,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Start,
    Pause,
    Resume,
    Cancel,
    Retry(i64),
    Clear,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Review,
    Ambiguous,
    Unmatched,
    Temporary,
    Permanent,
    Expired,
}

#[derive(Debug)]
pub struct Claim {
    pub job: i64,
    pub item: i64,
    pub generation: i64,
    pub song: Song,
    pub options: Options,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Job {
    pub id: i64,
    pub state: String,
    pub options: Options,
    pub counts: BTreeMap<String, i64>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Item {
    pub id: i64,
    pub state: String,
    pub song: Song,
    pub result: Option<serde_json::Value>,
    pub elapsed_ms: i64,
}
mod scheduler;
pub use scheduler::*;
mod matching;
pub use matching::*;
