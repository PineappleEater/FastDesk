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

#[derive(Debug)]
pub struct Policy {
    pinned_id: String,
    freshness: Duration,
    local: String,
    accepted: RwLock<Option<Accepted>>,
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
        self.accepted.read().ok().is_some_and(|guard| {
            guard.as_ref().is_some_and(|state| {
                state.refreshed.elapsed() < self.freshness && state.allowed.contains(endpoint)
            })
        })
    }
}
