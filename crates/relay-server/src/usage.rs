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

// Upper bound on unsettled payload bytes that one active connection can accumulate
// between two consecutive `poll_next` calls (matches the WebSocket frame limit).
const MAX_UNSETTLED_BYTES_PER_CONN: u64 = 1024 * 1024;
const MAX_CHECKPOINT_ROLLOVER_RETRIES: usize = 3;

fn month() -> u32 {
    let now = OffsetDateTime::now_utc();
    now.year() as u32 * 100 + now.month() as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReserveError {
    UnknownInvite,
    LimitReached,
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
    /// Slot-indexed active cursors so `admit()` and `Drop` run in O(1).
    /// Total length is bounded by `max_conns_per_invite` because freed slots are reused.
    live: Vec<Option<Cursor>>,
    free_slots: Vec<usize>,
    active_conns: usize,
    /// Active plus pending-handshake connections holding a concurrency slot for this invite.
    reserved_conns: usize,
}

impl Balance {
    fn new(month: u32, used: u64) -> Self {
        Self {
            month,
            used,
            live: Vec::new(),
            free_slots: Vec::new(),
            active_conns: 0,
            reserved_conns: 0,
        }
    }

    fn settle_cursor(month: u32, used: &mut u64, cursor: &mut Cursor) {
        let total = cursor.metrics.bytes_recv.get();
        if cursor.admitted_month == month {
            *used = used.saturating_add(total.saturating_sub(cursor.offset));
        }
        cursor.offset = total;
    }

    // Settle previous increments across all live streams and return the account's
    // effective UTC month paired atomically with its settled byte count.
    // At rollover keep the offsets for open streams so old bytes never enter a new month.
    // If `now < self.month` (e.g. NTP stepped backwards), `self.month` remains monotonic.
    fn sample(&mut self, now: u32) -> (u32, u64) {
        if now > self.month {
            self.month = now;
            self.used = 0;
        }
        let month = self.month;
        let used = &mut self.used;
        for cursor in self.live.iter_mut().flatten() {
            Self::settle_cursor(month, used, cursor);
        }
        (self.month, self.used)
    }

    fn admit(&mut self, cursor_id: usize, now: u32, limit: u64) -> bool {
        // Perform a full sweep only on a UTC calendar month rollover.
        if now > self.month {
            self.sample(now);
        }
        let month = self.month;
        let Some(cursor) = self.live.get_mut(cursor_id).and_then(Option::as_mut) else {
            return false;
        };
        Self::settle_cursor(month, &mut self.used, cursor);
        if limit == 0 {
            // iroh updates bytes_recv after poll_next returns and before asking
            // for the next message. Label this frame here so a checkpoint between
            // admission and that increment cannot move bytes into the next month.
            cursor.admitted_month = month;
            return true;
        }
        if self.used >= limit {
            return false;
        }
        // Fast O(1) path: when remaining headroom exceeds the worst-case unsettled
        // in-flight frame across all other active connections, no scan is needed.
        let other_conns = self.active_conns.saturating_sub(1) as u64;
        let max_other_unsettled = other_conns.saturating_mul(MAX_UNSETTLED_BYTES_PER_CONN);
        if limit - self.used > max_other_unsettled {
            cursor.admitted_month = month;
            return true;
        }
        // Close to exhaustion (or tiny test quotas): reconcile exact live counters.
        let (effective_month, used) = self.sample(now);
        if used >= limit {
            return false;
        }
        let Some(cursor) = self.live.get_mut(cursor_id).and_then(Option::as_mut) else {
            return false;
        };
        cursor.admitted_month = effective_month;
        true
    }

    fn alloc_cursor(&mut self, metrics: Arc<Metrics>, now: u32) -> usize {
        if now > self.month {
            self.sample(now);
        }
        let cursor = Cursor {
            metrics,
            offset: 0,
            admitted_month: self.month,
        };
        self.active_conns += 1;
        if let Some(slot) = self.free_slots.pop() {
            self.live[slot] = Some(cursor);
            slot
        } else {
            let slot = self.live.len();
            self.live.push(Some(cursor));
            slot
        }
    }

    fn release_cursor(&mut self, cursor_id: usize, now: u32) {
        if now > self.month {
            self.sample(now);
        }
        if let Some(mut cursor) = self.live.get_mut(cursor_id).and_then(Option::take) {
            Self::settle_cursor(self.month, &mut self.used, &mut cursor);
            self.free_slots.push(cursor_id);
            self.active_conns = self.active_conns.saturating_sub(1);
        }
        self.reserved_conns = self.reserved_conns.saturating_sub(1);
    }
}

#[derive(Debug)]
pub(super) struct Usage {
    accounts: HashMap<String, Mutex<Balance>>,
    limit: u64,
    max_conns_per_invite: usize,
    healthy: AtomicBool,
}

impl Usage {
    pub(super) fn used(&self, code: &str) -> u64 {
        self.accounts
            .get(code)
            .map_or(0, |b| b.lock().unwrap().sample(month()).1)
    }

    pub(super) fn allowed(&self, code: &str) -> bool {
        if !self.healthy.load(Ordering::Acquire) {
            return false;
        }
        let Some(account) = self.accounts.get(code) else {
            return false;
        };
        let (_, used) = account.lock().unwrap().sample(month());
        self.limit == 0 || used < self.limit
    }

    pub(super) fn try_reserve_conn(
        self: &Arc<Self>,
        code: &str,
    ) -> Result<ConnReservation, ReserveError> {
        let Some(account) = self.accounts.get(code) else {
            return Err(ReserveError::UnknownInvite);
        };
        let mut balance = account.lock().unwrap();
        if balance.reserved_conns >= self.max_conns_per_invite {
            return Err(ReserveError::LimitReached);
        }
        balance.reserved_conns += 1;
        Ok(ConnReservation {
            usage: self.clone(),
            code: code.into(),
            active: true,
        })
    }

    pub(super) fn try_track(
        self: &Arc<Self>,
        code: &str,
        metrics: Arc<Metrics>,
    ) -> Option<ConnectionGuard> {
        self.try_reserve_conn(code)
            .ok()
            .map(|reservation| reservation.into_guard(metrics))
    }
}

pub(super) struct ConnReservation {
    usage: Arc<Usage>,
    code: String,
    active: bool,
}

// Avoid including the invitation token in transport debug output.
impl std::fmt::Debug for ConnReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConnReservation")
    }
}

impl ConnReservation {
    pub(super) fn code(&self) -> &str {
        &self.code
    }

    pub(super) fn into_guard(mut self, metrics: Arc<Metrics>) -> ConnectionGuard {
        self.active = false;
        let code = std::mem::take(&mut self.code);
        let cursor_id = {
            let mut balance = self.usage.accounts[&code].lock().unwrap();
            balance.alloc_cursor(metrics, month())
        };
        ConnectionGuard {
            usage: self.usage.clone(),
            code,
            cursor_id,
        }
    }
}

impl Drop for ConnReservation {
    fn drop(&mut self) {
        if self.active {
            if let Some(account) = self.usage.accounts.get(&self.code) {
                let mut balance = account.lock().unwrap();
                balance.reserved_conns = balance.reserved_conns.saturating_sub(1);
            }
        }
    }
}

pub(super) struct ConnectionGuard {
    usage: Arc<Usage>,
    code: String,
    cursor_id: usize,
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
            self.cursor_id,
            month(),
            self.usage.limit,
        )
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut balance = self.usage.accounts[&self.code].lock().unwrap();
        balance.release_cursor(self.cursor_id, month());
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    utc_month: u32,
    ingress_bytes: BTreeMap<String, u64>,
}

fn key(code: &str) -> String {
    blake3::hash(code.as_bytes()).to_hex().to_string()
}

pub(super) fn validate_ledger_path(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage_ledger_path must be a file path, not a directory",
        ));
    }
    let raw = path.to_string_lossy();
    if raw.ends_with('/') || raw.ends_with(std::path::MAIN_SEPARATOR) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage_ledger_path must be a file path, not a directory",
        ));
    }
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage_ledger_path points to a directory",
            ));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(())
}

pub(super) struct Writer {
    _lock: File,
    path: PathBuf,
    ledger: Ledger,
    usage: Arc<Usage>,
}

impl Writer {
    pub(super) fn open(
        path: &Path,
        invites: &HashSet<String>,
        limit: u64,
        max_conns_per_invite: usize,
    ) -> io::Result<Self> {
        if invites.is_empty() {
            return Err(io::Error::other(
                "metered relay requires configured invite_codes",
            ));
        }
        if max_conns_per_invite == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "max_conns_per_invite must be at least 1",
            ));
        }
        validate_ledger_path(path)?;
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
                (code.clone(), Mutex::new(Balance::new(now, used)))
            })
            .collect();
        let usage = Arc::new(Usage {
            accounts,
            limit,
            max_conns_per_invite,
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
        self.checkpoint_with_clock(month)
    }

    fn checkpoint_with_clock(&mut self, mut now_fn: impl FnMut() -> u32) -> io::Result<()> {
        let mut target_month = now_fn();
        if target_month < self.ledger.utc_month {
            return Err(io::Error::other("clock moved to an earlier month"));
        }

        for _ in 0..MAX_CHECKPOINT_ROLLOVER_RETRIES {
            let mut next = Ledger {
                version: 1,
                utc_month: target_month,
                ingress_bytes: if target_month == self.ledger.utc_month {
                    self.ledger.ingress_bytes.clone()
                } else {
                    BTreeMap::new()
                },
            };
            let mut rollover_month = None;
            for (code, account) in &self.usage.accounts {
                let (effective_month, used) = account.lock().unwrap().sample(target_month);
                if effective_month < self.ledger.utc_month {
                    return Err(io::Error::other("clock moved to an earlier month"));
                }
                if effective_month > target_month {
                    // Either UTC midnight rolled over mid-sweep, or the wall clock
                    // stepped backwards after an account already observed a newer month.
                    rollover_month = Some(effective_month);
                    break;
                }
                next.ingress_bytes.insert(key(code), used);
            }

            if let Some(account_month) = rollover_month {
                let fresh_now = now_fn();
                if fresh_now < account_month || fresh_now < self.ledger.utc_month {
                    return Err(io::Error::other("clock moved to an earlier month"));
                }
                target_month = fresh_now;
                continue;
            }

            if self.ledger != next {
                self.write(&next)?;
                self.ledger = next;
            }
            return Ok(());
        }

        Err(io::Error::other(
            "relay clock advanced repeatedly during checkpoint sweep",
        ))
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
    use crate::DEFAULT_MAX_CONNS_PER_INVITE;

    #[test]
    fn active_connections_share_a_limit_without_double_counting_and_roll_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let codes = HashSet::from(["friend".to_owned()]);
        let mut writer = Writer::open(&path, &codes, 100, DEFAULT_MAX_CONNS_PER_INVITE).unwrap();
        let usage = writer.usage();
        let a = Arc::new(Metrics::default());
        let b = Arc::new(Metrics::default());
        let first = usage.try_track("friend", a.clone()).unwrap();
        let second = usage.try_track("friend", b.clone()).unwrap();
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
            DEFAULT_MAX_CONNS_PER_INVITE,
        )
        .unwrap();
        let counters = Arc::new(Metrics::default());
        let guard = writer.usage.try_track("friend", counters.clone()).unwrap();
        // Previous frame was delivered to iroh before the calendar changed.
        counters.bytes_recv.inc_by(193);
        {
            let mut account = writer.usage.accounts["friend"].lock().unwrap();
            account.month = 200012;
            account.live[0].as_mut().unwrap().admitted_month = 200012;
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
        let mut writer = Writer::open(
            &path,
            &HashSet::from(["friend".into()]),
            0,
            DEFAULT_MAX_CONNS_PER_INVITE,
        )
        .unwrap();
        let counters = Arc::new(Metrics::default());
        let guard = writer.usage.try_track("friend", counters.clone()).unwrap();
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
        let mut balance = Balance::new(202612, 50);
        let slot = balance.alloc_cursor(metrics.clone(), 202612);
        assert!(balance.admit(slot, 202612, 100));
        // Another client or the periodic checkpoint observes January first.
        assert_eq!(balance.sample(202701), (202701, 0));
        metrics.bytes_recv.inc_by(50);
        assert!(balance.admit(slot, 202701, 100));
        metrics.bytes_recv.inc_by(67);
        assert_eq!(balance.sample(202701), (202701, 67));
    }

    #[test]
    fn ledger_refuses_invalid_data_and_concurrent_writers_and_expires_old_usage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let codes = HashSet::from(["friend".to_owned()]);
        assert!(Writer::open(&path, &HashSet::new(), 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        assert!(Writer::open(&path, &codes, 0, 0).is_err());
        fs::write(&path, b"bad data").unwrap();
        assert!(Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"bad data");
        let mut ledger = Ledger {
            version: 1,
            utc_month: 299912,
            ingress_bytes: BTreeMap::from([(key("friend"), 100)]),
        };
        fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        assert!(Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        ledger.utc_month = 200012;
        fs::write(&path, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let writer = Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).unwrap();
        assert!(Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        assert_eq!(writer.usage.used("friend"), 0);
        let metrics = Arc::new(Metrics::default());
        let guard = writer.usage.try_track("friend", metrics.clone()).unwrap();
        metrics.bytes_recv.inc_by(500);
        assert!(guard.allowed());
        writer.usage.healthy.store(false, Ordering::Release);
        assert!(!guard.allowed());
        drop(guard);
        assert_eq!(writer.usage.used("friend"), 500);
    }

    #[test]
    fn checkpoint_resamples_cleanly_on_mid_sweep_utc_month_rollover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollover.json");
        let codes = HashSet::from(["alpha".to_owned(), "beta".to_owned()]);
        let mut writer = Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).unwrap();

        // Pretend the previous month was 202611, with an old retired invite still in the ledger.
        writer.ledger = Ledger {
            version: 1,
            utc_month: 202611,
            ingress_bytes: BTreeMap::from([
                (key("alpha"), 500),
                (key("beta"), 900),
                (key("retired"), 777),
            ]),
        };
        writer.write(&writer.ledger).unwrap();
        {
            let mut alpha = writer.usage.accounts["alpha"].lock().unwrap();
            alpha.month = 202611;
            alpha.used = 500;
        }
        {
            // Simulate beta already having rolled over to 202612 mid-sweep.
            let mut beta = writer.usage.accounts["beta"].lock().unwrap();
            beta.month = 202612;
            beta.used = 123;
        }

        // First clock read observes 202611; once beta reports 202612, the second read observes 202612.
        let mut ticks = [202611u32, 202612u32].into_iter();
        writer
            .checkpoint_with_clock(|| ticks.next().unwrap_or(202612))
            .unwrap();

        assert_eq!(writer.ledger.utc_month, 202612);
        assert_eq!(writer.ledger.ingress_bytes.get(&key("alpha")), Some(&0));
        assert_eq!(writer.ledger.ingress_bytes.get(&key("beta")), Some(&123));
        assert!(!writer.ledger.ingress_bytes.contains_key(&key("retired")));

        let saved: Ledger = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, writer.ledger);
    }

    #[test]
    fn checkpoint_rejects_ntp_clock_back_and_preserves_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clockback.json");
        let codes = HashSet::from(["alpha".to_owned(), "beta".to_owned()]);
        let mut writer = Writer::open(&path, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).unwrap();

        // Case 1: Clock steps back to an earlier month before the sweep begins.
        writer.ledger = Ledger {
            version: 1,
            utc_month: 202612,
            ingress_bytes: BTreeMap::from([(key("alpha"), 420), (key("beta"), 80)]),
        };
        writer.write(&writer.ledger).unwrap();
        assert!(writer.checkpoint_with_clock(|| 202611).is_err());
        let saved: Ledger = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.utc_month, 202612);
        assert_eq!(saved.ingress_bytes[&key("alpha")], 420);

        // Case 2: One account already rolled forward (202612) while ledger is 202611,
        // then NTP stepped the wall clock back to 202611. Must refuse rather than
        // write 202612's count under 202611 or advance disk ledger ahead of wall clock.
        writer.ledger = Ledger {
            version: 1,
            utc_month: 202611,
            ingress_bytes: BTreeMap::from([(key("alpha"), 420), (key("beta"), 80)]),
        };
        writer.write(&writer.ledger).unwrap();
        {
            let mut alpha = writer.usage.accounts["alpha"].lock().unwrap();
            alpha.month = 202611;
            alpha.used = 420;
        }
        {
            let mut beta = writer.usage.accounts["beta"].lock().unwrap();
            beta.month = 202612;
            beta.used = 77;
        }
        assert!(writer.checkpoint_with_clock(|| 202611).is_err());
        let saved_after: Ledger = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved_after.utc_month, 202611);
        assert_eq!(saved_after.ingress_bytes[&key("alpha")], 420);
        assert_eq!(saved_after.ingress_bytes[&key("beta")], 80);

        // Case 3: Balance::sample stays monotonic if given an earlier month.
        let mut balance = Balance::new(202612, 99);
        assert_eq!(balance.sample(202611), (202612, 99));
        assert_eq!(balance.month, 202612);
    }

    #[test]
    fn admit_fast_path_reuses_slots_and_enforces_concurrency_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slots.json");
        let codes = HashSet::from(["friend".to_owned()]);
        let limit = 100 * 1024 * 1024;
        let writer = Writer::open(&path, &codes, limit, 2).unwrap();
        let usage = writer.usage();

        assert_eq!(
            usage.try_reserve_conn("unknown").unwrap_err(),
            ReserveError::UnknownInvite
        );

        let r1 = usage.try_reserve_conn("friend").unwrap();
        let r2 = usage.try_reserve_conn("friend").unwrap();
        assert_eq!(
            usage.try_reserve_conn("friend").unwrap_err(),
            ReserveError::LimitReached
        );

        // Dropping an un-promoted reservation releases its slot immediately.
        drop(r2);
        let r2 = usage.try_reserve_conn("friend").unwrap();
        assert_eq!(
            usage.try_reserve_conn("friend").unwrap_err(),
            ReserveError::LimitReached
        );

        let m1 = Arc::new(Metrics::default());
        let m2 = Arc::new(Metrics::default());
        let g1 = r1.into_guard(m1.clone());
        let g2 = r2.into_guard(m2.clone());

        m1.bytes_recv.inc_by(4096);
        m2.bytes_recv.inc_by(8192);
        assert!(g1.allowed());
        assert!(g2.allowed());
        m1.bytes_recv.inc_by(1024);
        assert!(g1.allowed());
        assert_eq!(usage.used("friend"), 4096 + 8192 + 1024);

        drop(g1);
        let m3 = Arc::new(Metrics::default());
        let g3 = usage.try_track("friend", m3.clone()).unwrap();
        m3.bytes_recv.inc_by(512);
        assert!(g3.allowed());
        {
            let balance = usage.accounts["friend"].lock().unwrap();
            assert_eq!(balance.active_conns, 2);
            assert_eq!(balance.reserved_conns, 2);
            assert_eq!(balance.live.len(), 2);
        }
        drop(g2);
        drop(g3);
        assert_eq!(usage.used("friend"), 4096 + 8192 + 1024 + 512);
    }

    #[test]
    fn open_rejects_directory_path_without_creating_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("ledger-dir");
        fs::create_dir(&sub).unwrap();
        let codes = HashSet::from(["friend".to_owned()]);

        assert!(Writer::open(&sub, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        assert!(!sub.with_added_extension("lock").exists());

        let trailing = PathBuf::from(format!("{}/", dir.path().join("missing-dir").display()));
        assert!(Writer::open(&trailing, &codes, 0, DEFAULT_MAX_CONNS_PER_INVITE).is_err());
        assert!(!dir.path().join("missing-dir.lock").exists());
    }
}
