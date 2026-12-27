use super::*;
use anyhow::{Result, anyhow};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

pub const WORKERS: usize = 3;
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Timeout,
    RateLimited,
    Network,
    Invalid,
    Unavailable,
    Cancelled,
}
impl Failure {
    pub fn transient(self) -> bool {
        matches!(self, Self::Timeout | Self::RateLimited | Self::Network)
    }
}
pub type Response<T> = std::result::Result<T, Failure>;
pub type Report = (Outcome, Value);
pub trait Processor: Send + Sync + 'static {
    fn process(&self, claim: &Claim, requests: &Requests) -> Report;
}

struct Entry {
    key: String,
    expires: Instant,
    data: Response<Vec<u8>>,
}
#[derive(Default)]
struct Gate {
    next: Option<Instant>,
    cache: VecDeque<Entry>,
}

pub struct Requests {
    db: Mutex<Store>,
    gates: Mutex<HashMap<String, Arc<Mutex<Gate>>>>,
}

impl Requests {
    pub fn store(&self) -> Result<MutexGuard<'_, Store>> {
        self.db.lock().map_err(|_| anyhow!("任务库不可用"))
    }
    fn check(&self, c: &Claim) -> Response<()> {
        if self.store().and_then(|db| db.active(c)).unwrap_or(false) {
            Ok(())
        } else {
            Err(Failure::Cancelled)
        }
    }

    // Keep the source permit through the blocking call, including body reads.
    // A cancelled request still occupies its worker until the transport returns.
    pub fn fetch<T: Serialize + DeserializeOwned>(
        &self,
        c: &Claim,
        source: &str,
        key: String,
        interval: Duration,
        mut send: impl FnMut() -> Response<T>,
    ) -> Response<T> {
        self.check(c)?;
        let gate = self
            .gates
            .lock()
            .map_err(|_| Failure::Invalid)?
            .entry(source.into())
            .or_default()
            .clone();
        let mut gate = gate.lock().map_err(|_| Failure::Invalid)?;
        self.check(c)?;
        gate.cache.retain(|v| v.expires > Instant::now());
        if let Some(entry) = gate.cache.iter().find(|v| v.key == key) {
            return serde_json::from_slice(entry.data.as_ref().map_err(|e| *e)?)
                .map_err(|_| Failure::Invalid);
        }
        for attempt in 0..3 {
            while let Some(delay) = gate
                .next
                .and_then(|at| at.checked_duration_since(Instant::now()))
            {
                self.check(c)?;
                thread::sleep(delay.min(Duration::from_millis(50)));
            }
            self.check(c)?;
            let result = send();
            let mut wait = interval;
            if let Err(err) = &result {
                if err.transient() {
                    let base = if *err == Failure::RateLimited {
                        5000
                    } else {
                        250
                    };
                    wait = wait.max(Duration::from_millis(base << attempt));
                }
            }
            gate.next = Some(Instant::now() + wait);
            self.check(c)?;
            if result.as_ref().is_err_and(|e| e.transient()) && attempt < 2 {
                continue;
            }
            let data = result.as_ref().map(serde_json::to_vec).map_err(|e| *e);
            let data = match data {
                Ok(Ok(bytes)) if bytes.len() <= 256 * 1024 => Ok(bytes),
                Ok(_) => return result,
                Err(err) => Err(err),
            };
            let ttl = if data.is_ok() { 600 } else { 10 };
            if gate.cache.len() >= 32 {
                gate.cache.pop_front();
            }
            gate.cache.push_back(Entry {
                key,
                expires: Instant::now() + Duration::from_secs(ttl),
                data,
            });
            return result;
        }
        unreachable!()
    }

    fn drain(&self, processor: &dyn Processor) -> Result<()> {
        loop {
            let Some(c) = self.store()?.claim()? else {
                return Ok(());
            };
            let start = Instant::now();
            let (outcome, value) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                processor.process(&c, self)
            }))
            .unwrap_or_else(|_| (Outcome::Permanent, json!({"error":"processor"})));
            self.store()?
                .finish(&c, outcome, value, start.elapsed().as_millis() as i64)?;
        }
    }
}

pub struct Pool {
    requests: Arc<Requests>,
    wake: Vec<SyncSender<()>>,
    fault: Arc<Mutex<Option<String>>>,
}

impl Pool {
    pub fn new(db: Store, processor: impl Processor) -> Result<Self> {
        let requests = Arc::new(Requests {
            db: Mutex::new(db),
            gates: Default::default(),
        });
        let fault = Arc::new(Mutex::new(None));
        let processor = Arc::new(processor);
        let mut wake = Vec::new();
        for _ in 0..WORKERS {
            let (tx, rx) = sync_channel(1);
            let requests = requests.clone();
            let processor = processor.clone();
            let fault = fault.clone();
            thread::Builder::new().name("batch".into()).spawn(move || {
                while rx.recv().is_ok() {
                    if let Err(e) = requests.drain(processor.as_ref()) {
                        *fault.lock().unwrap() = Some(e.to_string());
                    }
                }
            })?;
            wake.push(tx);
        }
        Ok(Self {
            requests,
            wake,
            fault,
        })
    }
    pub fn store(&self) -> Result<MutexGuard<'_, Store>> {
        if let Some(e) = self.fault.lock().unwrap().as_ref() {
            anyhow::bail!("任务库出错，请重启：{e}")
        }
        self.requests.store()
    }
    pub fn control(&self, job: i64, action: Action) -> Result<()> {
        self.store()?.control(job, action)?;
        for tx in &self.wake {
            let _ = tx.try_send(());
        }
        Ok(())
    }
}
