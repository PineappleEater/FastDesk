//! Monthly ingress payload counters for the opt-in self-hosted relay.
//! Each Metrics belongs to one authenticated connection, even when an
//! endpoint reconnects with a different invite before the old stream closes.
use iroh_relay::server::Metrics;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use time::OffsetDateTime;
use tokio::sync::oneshot;

fn month() -> u32 {
    let now = OffsetDateTime::now_utc();
    now.year() as u32 * 100 + now.month() as u32
}

#[derive(Debug)]
struct Cursor {
    metrics: Arc<Metrics>,
    offset: u64,
    admitted_month: u32,
}

#[derive(Debug)]
struct Balance {
    month: u32,
    used: u64,
    live: Vec<Cursor>,
}

impl Balance {
    // Settle previous increments before admitting another frame. At rollover
    // keep the offsets for open streams so old bytes never enter a new month.
    fn sample(&mut self, now: u32) -> u64 {
        if now > self.month {
            self.month = now;
            self.used = 0;
        }
        for cursor in &mut self.live {
            let total = cursor.metrics.bytes_recv.get();
            if cursor.admitted_month == self.month {
                self.used = self
                    .used
                    .saturating_add(total.saturating_sub(cursor.offset));
            }
            cursor.offset = total;
        }
        self.used
    }

    fn admit(&mut self, metrics: &Arc<Metrics>, now: u32, limit: u64) -> bool {
        let used = self.sample(now);
        if limit != 0 && used >= limit {
            return false;
        }
        // iroh updates bytes_recv after poll_next returns and before asking
        // for the next message. Label this frame here so a checkpoint between
        // admission and that increment cannot move bytes into the next month.
        let Some(cursor) = self
            .live
            .iter_mut()
            .find(|c| Arc::ptr_eq(&c.metrics, metrics))
        else {
            return false;
        };
        cursor.admitted_month = self.month;
        true
    }
}

#[derive(Debug)]
pub(super) struct Usage {
    accounts: HashMap<String, Mutex<Balance>>,
    limit: u64,
    healthy: AtomicBool,
}

impl Usage {
    pub(super) fn used(&self, code: &str) -> u64 {
        self.accounts
            .get(code)
            .map_or(0, |b| b.lock().unwrap().sample(month()))
    }

    pub(super) fn allowed(&self, code: &str) -> bool {
        if !self.healthy.load(Ordering::Acquire) {
            return false;
        }
        let Some(account) = self.accounts.get(code) else {
            return false;
        };
        let used = account.lock().unwrap().sample(month());
        self.limit == 0 || used < self.limit
    }

    pub(super) fn track(self: &Arc<Self>, code: &str, metrics: Arc<Metrics>) -> ConnectionGuard {
        let mut balance = self.accounts[code].lock().unwrap();
        balance.sample(month());
        let admitted_month = balance.month;
        balance.live.push(Cursor {
            metrics: metrics.clone(),
            offset: 0,
            admitted_month,
        });
        ConnectionGuard {
            usage: self.clone(),
            code: code.into(),
            metrics,
        }
    }
}

pub(super) struct ConnectionGuard {
    usage: Arc<Usage>,
    code: String,
    metrics: Arc<Metrics>,
}

// Avoid including the invitation token in transport debug output.
impl std::fmt::Debug for ConnectionGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConnectionGuard")
    }
}

impl ConnectionGuard {
    pub(super) fn allowed(&self) -> bool {
        if !self.usage.healthy.load(Ordering::Acquire) {
            return false;
        }
        self.usage.accounts[&self.code].lock().unwrap().admit(
            &self.metrics,
            month(),
            self.usage.limit,
        )
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut balance = self.usage.accounts[&self.code].lock().unwrap();
        balance.sample(month());
        balance
            .live
            .retain(|c| !Arc::ptr_eq(&c.metrics, &self.metrics));
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    utc_month: u32,
    ingress_bytes: BTreeMap<String, u64>,
}

fn key(code: &str) -> String {
    blake3::hash(code.as_bytes()).to_hex().to_string()
}

pub(super) struct Writer {
    _lock: File,
    path: PathBuf,
    ledger: Ledger,
    usage: Arc<Usage>,
}

impl Writer {
    pub(super) fn open(path: &Path, invites: &HashSet<String>, limit: u64) -> io::Result<Self> {
        if invites.is_empty() {
            return Err(io::Error::other(
                "metered relay requires configured invite_codes",
            ));
        }
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_added_extension("lock"))?;
        lock.try_lock()
            .map_err(|e| io::Error::other(format!("cannot lock ledger: {e}")))?;
        let now = month();
        let mut ledger: Ledger = match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ledger {
                version: 1,
                utc_month: now,
                ingress_bytes: BTreeMap::new(),
            },
            Err(e) => return Err(e),
        };
        if ledger.version != 1
            || ledger.utc_month > now
            || ledger.utc_month < 197001
            || !(1..=12).contains(&(ledger.utc_month % 100))
            || ledger
                .ingress_bytes
                .keys()
                .any(|k| blake3::Hash::from_hex(k).is_err())
        {
            return Err(io::Error::other(
                "invalid, future or unsupported relay ledger",
            ));
        }
        if ledger.utc_month < now {
            ledger.utc_month = now;
            ledger.ingress_bytes.clear();
        }
        let accounts = invites
            .iter()
            .map(|code| {
                let used = ledger
                    .ingress_bytes
                    .get(&key(code))
                    .copied()
                    .unwrap_or_default();
                (
                    code.clone(),
                    Mutex::new(Balance {
                        month: now,
                        used,
                        live: vec![],
                    }),
                )
            })
            .collect();
        let usage = Arc::new(Usage {
            accounts,
            limit,
            healthy: AtomicBool::new(true),
        });
        let result = Self {
            _lock: lock,
            path: path.into(),
            ledger,
            usage,
        };
        // Check that an atomic replacement is possible before accepting traffic.
        result.write(&result.ledger)?;
        Ok(result)
    }

    pub(super) fn usage(&self) -> Arc<Usage> {
        self.usage.clone()
    }

    fn write(&self, ledger: &Ledger) -> io::Result<()> {
        let dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, ledger)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        Ok(())
    }

    fn checkpoint(&mut self) -> io::Result<()> {
        let now = month();
        if now < self.ledger.utc_month {
            return Err(io::Error::other("clock moved to an earlier month"));
        }
        let mut next = Ledger {
            version: 1,
            utc_month: now,
            ingress_bytes: if now == self.ledger.utc_month {
                self.ledger.ingress_bytes.clone()
            } else {
                BTreeMap::new()
            },
        };
        for (code, account) in &self.usage.accounts {
            next.ingress_bytes
                .insert(key(code), account.lock().unwrap().sample(now));
        }
        if self.ledger != next {
            self.write(&next)?;
            self.ledger = next;
        }
        Ok(())
    }

    pub(super) fn start(mut self) -> Checkpoints {
        let (stop, mut rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            loop {
                let stopping = tokio::select! {
                    _ = &mut rx => true,
                    _ = tokio::time::sleep(Duration::from_secs(2)) => false,
                };
                let (writer, result) = tokio::task::spawn_blocking(move || {
                    let result = self.checkpoint();
                    (self, result)
                })
                .await
                .map_err(io::Error::other)?;
                self = writer;
                self.usage.healthy.store(result.is_ok(), Ordering::Release);
                if stopping {
                    return result;
                }
                if let Err(error) = result {
                    tracing::error!(%error, "relay quota checkpoint failed, suspending admission");
                }
            }
        });
        Checkpoints { stop, task }
    }
}

pub(super) struct Checkpoints {
    stop: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<io::Result<()>>,
}

impl Checkpoints {
    pub(super) async fn finish(self) -> io::Result<()> {
        let _ = self.stop.send(());
        self.task.await.map_err(io::Error::other)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_connections_share_a_limit_without_double_counting_and_roll_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let codes = HashSet::from(["friend".to_owned()]);
        let mut writer = Writer::open(&path, &codes, 100).unwrap();
        let usage = writer.usage();
        let a = Arc::new(Metrics::default());
        let b = Arc::new(Metrics::default());
        let first = usage.track("friend", a.clone());
        let second = usage.track("friend", b.clone());
        a.bytes_recv.inc_by(61);
        a.bytes_sent.inc_by(101);
        b.bytes_recv.inc_by(38);
        assert!(first.allowed());
        assert_eq!(usage.used("friend"), 99);
        b.bytes_recv.inc_by(1);
        assert!(!first.allowed());
        assert!(!second.allowed());
        drop(first);
        writer.checkpoint().unwrap();
        assert_eq!(writer.ledger.ingress_bytes[&key("friend")], 100);

        // Simulate the previous month while one transport remains active.
        usage.accounts["friend"].lock().unwrap().month = 200012;
        assert!(second.allowed());
        b.bytes_recv.inc_by(33);
        drop(second);
        assert_eq!(usage.used("friend"), 33);
        writer.checkpoint().unwrap();
        assert_eq!(writer.ledger.ingress_bytes[&key("friend")], 33);
    }

    #[test]
    fn unlimited_first_frame_after_midnight_is_included_before_the_next_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Writer::open(
            &dir.path().join("usage.json"),
            &HashSet::from(["friend".into()]),
            0,
        )
        .unwrap();
        let counters = Arc::new(Metrics::default());
        let guard = writer.usage.track("friend", counters.clone());
        // Previous frame was delivered to iroh before the calendar changed.
        counters.bytes_recv.inc_by(193);
        {
            let mut account = writer.usage.accounts["friend"].lock().unwrap();
            account.month = 200012;
            account.live[0].admitted_month = 200012;
        }
        // The real transport calls allowed immediately before passing a frame to iroh.
        assert!(guard.allowed());
        counters.bytes_recv.inc_by(311);
        writer.checkpoint().unwrap();
        assert_eq!(writer.ledger.ingress_bytes[&key("friend")], 311);
    }

    #[tokio::test]
    async fn shutdown_reports_an_unwritable_final_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.json");
        let mut writer = Writer::open(&path, &HashSet::from(["friend".into()]), 0).unwrap();
        let counters = Arc::new(Metrics::default());
        let guard = writer.usage.track("friend", counters.clone());
        counters.bytes_recv.inc_by(21);
        drop(guard);
        writer.path = dir.path().join("missing/ledger.json");
        let error = writer.start().finish().await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let previous: Ledger = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(previous.ingress_bytes.is_empty());
    }

    #[test]
    fn frame_admitted_before_a_rollover_cannot_be_charged_to_the_next_month() {
        let metrics = Arc::new(Metrics::default());
        let mut balance = Balance {
            month: 202612,
            used: 50,
            live: vec![Cursor {
                metrics: metrics.clone(),
                offset: 0,
                admitted_month: 202612,
            }],
        };
        assert!(balance.admit(&metrics, 202612, 100));
        // Another client or the periodic checkpoint observes January first.
        assert_eq!(balance.sample(202701), 0);
        metrics.bytes_recv.inc_by(50);
        assert!(balance.admit(&metrics, 202701, 100));
        metrics.bytes_recv.inc_by(67);
        assert_eq!(balance.sample(202701), 67);
    }

    #[test]
    fn ledger_refuses_invalid_data_and_concurrent_writers_and_expires_old_usage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let codes = HashSet::from(["friend".to_owned()]);
        assert!(Writer::open(&path, &HashSet::new(), 0).is_err());
        fs::write(&path, b"bad data").unwrap();
        assert!(Writer::open(&path, &codes, 0).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"bad data");
        let mut ledger = Ledger {
            version: 1,
            utc_month: 299912,
            ingress_bytes: BTreeMap::from([(key("friend"), 100)]),
        };
        fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        assert!(Writer::open(&path, &codes, 0).is_err());
        ledger.utc_month = 200012;
        fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let writer = Writer::open(&path, &codes, 0).unwrap();
        assert!(Writer::open(&path, &codes, 0).is_err());
        assert_eq!(writer.usage.used("friend"), 0);
        let metrics = Arc::new(Metrics::default());
        let guard = writer.usage.track("friend", metrics.clone());
        metrics.bytes_recv.inc_by(500);
        assert!(guard.allowed());
        writer.usage.healthy.store(false, Ordering::Release);
        assert!(!guard.allowed());
        drop(guard);
        assert_eq!(writer.usage.used("friend"), 500);
    }
}
