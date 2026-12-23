//! A host in managed mode must obtain a fresh, verified roster before
//! admitting input. Cached directory entries can still be shown while offline.
use crate::{client::Replica, Directory};
use std::{
    collections::HashSet,
    sync::RwLock,
    time::{Duration, Instant},
};

#[derive(Debug)]
struct Accepted {
    directory: Directory,
    allowed: HashSet<String>,
    refreshed: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Member,
    /// A fresh roster does not list the device.
    Removed,
    /// There is no fresh roster, for example right after start or while the
    /// discovery server is out of reach. Asking again later may work.
    Unverified,
}

#[derive(Debug)]
pub struct Policy {
    pinned_id: String,
    freshness: Duration,
    local: String,
    accepted: RwLock<Option<Accepted>>,
    wanted: tokio::sync::Notify,
}

impl Policy {
    pub fn group_id(&self) -> &str {
        &self.pinned_id
    }

    pub fn new(pinned_id: String, freshness: Duration, local: String) -> Self {
        Self {
            pinned_id,
            freshness,
            local,
            accepted: RwLock::new(None),
            wanted: tokio::sync::Notify::new(),
        }
    }

    pub fn accept(&self, replica: &Replica) -> Result<(), String> {
        if replica.group_id != self.pinned_id {
            return Err("device group changed".into());
        }
        let mut accepted = self
            .accepted
            .write()
            .map_err(|_| "membership state unavailable")?;
        let checkpoint = accepted
            .as_ref()
            .map(|a| (a.directory.sequence, a.directory.head.as_str()));
        let directory = Directory::verify(&self.pinned_id, &replica.events, checkpoint)?;
        let local_member = directory
            .members
            .values()
            .any(|m| m.endpoint.to_string() == self.local || m.identity.to_string() == self.local);
        let allowed = if local_member {
            directory
                .members
                .values()
                .map(|m| m.identity.to_string())
                .collect()
        } else {
            HashSet::new()
        };
        *accepted = Some(Accepted {
            directory,
            allowed,
            refreshed: Instant::now(),
        });
        Ok(())
    }

    pub fn permits(&self, endpoint: &str) -> bool {
        self.standing(endpoint) == Standing::Member
    }

    pub fn standing(&self, endpoint: &str) -> Standing {
        let accepted = self.accepted.read().unwrap_or_else(|e| e.into_inner());
        match accepted.as_ref().filter(|a| a.refreshed.elapsed() < self.freshness) {
            Some(a) if a.allowed.contains(endpoint) => Standing::Member,
            Some(_) => Standing::Removed,
            None => Standing::Unverified,
        }
    }

    /// Without a fresh roster, asks for one now and waits up to `patience` for it.
    pub async fn verify(&self, endpoint: &str, patience: Duration) -> Standing {
        let deadline = tokio::time::Instant::now() + patience;
        loop {
            let standing = self.standing(endpoint);
            if standing != Standing::Unverified || tokio::time::Instant::now() >= deadline {
                return standing;
            }
            self.wanted.notify_one();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Completes when `verify` needs a fresh roster.
    pub async fn wanted(&self) {
        self.wanted.notified().await;
    }
}
