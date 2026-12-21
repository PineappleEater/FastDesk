//! One outstanding invitation per host process. A successful handshake
//! consumes it before starting media. No ticket is written to disk.
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

struct Pass {
    host: String,
    secret: Option<[u8; 32]>,
    generation: u64,
    until: Instant,
}
static SLOT: Mutex<Option<Pass>> = Mutex::new(None);
static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn set(host: String, auth: Option<[u8; 32]>) -> Result<(), String> {
    let mut slot = SLOT.lock().map_err(|_| "guest authorization unavailable")?;
    *slot = auth.map(|secret| Pass {
        host,
        secret: Some(secret),
        generation: SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        until: Instant::now() + Duration::from_secs(300),
    });
    Ok(())
}

pub(crate) fn consume(host: &str, verify: impl FnOnce(&[u8; 32]) -> bool) -> Option<u64> {
    let mut slot = SLOT.lock().ok()?;
    let pass = slot.as_mut()?;
    if pass.host != host || Instant::now() >= pass.until || !verify(pass.secret.as_ref()?) {
        return None;
    }
    pass.secret = None;
    pass.until = Instant::now() + Duration::from_secs(3600);
    Some(pass.generation)
}

pub(crate) fn live(id: u64) -> bool {
    SLOT.lock().ok().is_some_and(|s| {
        s.as_ref()
            .is_some_and(|p| p.generation == id && p.secret.is_none() && Instant::now() < p.until)
    })
}
