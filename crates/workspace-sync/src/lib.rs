//! Verified personal-device membership. Profile contents are encrypted by the
//! caller. This module never receives workspace credentials or device secrets.

use iroh_base::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod admission;
pub mod client;
pub mod personal;
pub mod policy;
pub mod profile;

pub const MAX_MEMBERS: usize = 128;
pub const MAX_EVENTS: usize = 4096;
pub const MAX_PROFILE_BYTES: usize = 8192;
const SIGNING_CONTEXT: &[u8] = b"fastdesk/device-group/event/v1\0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// The device key authorizing changes to its membership.
    pub identity: PublicKey,
    /// The canonical iroh media endpoint. Mobile controllers have one too.
    pub endpoint: PublicKey,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub grant: String,
    pub profile_ciphertext: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Create {
        nonce: String,
        owner: Member,
    },
    Admit {
        member: Member,
    },
    SetProfile {
        identity: PublicKey,
        ciphertext: String,
    },
    Reject {
        request: String,
    },
    RecoveryKey {
        key: PublicKey,
    },
    Recover {
        member: Member,
    },
    Remove {
        identity: PublicKey,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u8,
    pub sequence: u64,
    pub previous: String,
    pub author: PublicKey,
    pub change: Change,
    pub signature: Signature,
}

#[derive(Serialize)]
struct SignedContent<'a> {
    version: u8,
    sequence: u64,
    previous: &'a str,
    author: PublicKey,
    change: &'a Change,
}

impl Event {
    fn content(&self) -> Result<Vec<u8>, String> {
        let value = SignedContent {
            version: self.version,
            sequence: self.sequence,
            previous: &self.previous,
            author: self.author,
            change: &self.change,
        };
        let mut bytes = SIGNING_CONTEXT.to_vec();
        bytes.extend(serde_json::to_vec(&value).map_err(|_| "encode event")?);
        Ok(bytes)
    }

    pub fn id(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "encode signed event")?;
        Ok(blake3::hash(&bytes).to_hex().to_string())
    }

    fn authenticate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("unsupported membership version".into());
        }
        self.author
            .verify(&self.content()?, &self.signature)
            .map_err(|_| "invalid membership signature".into())
    }
}

/// The only authority accepted by a client is the chain rooted at its pinned
/// group ID. A server's cached roster is never an independent grant.
#[derive(Debug, Clone)]
pub struct Directory {
    pub id: String,
    pub sequence: u64,
    pub head: String,
    pub members: BTreeMap<PublicKey, Member>,
    pub rejected: std::collections::BTreeSet<String>,
    pub recovery: Option<PublicKey>,
}

impl Directory {
    pub fn create(key: &SecretKey, nonce: String, profile: String) -> Result<Event, String> {
        Self::create_for_endpoint(key, nonce, profile, key.public())
    }

    pub fn create_for_endpoint(
        key: &SecretKey,
        nonce: String,
        profile: String,
        endpoint: PublicKey,
    ) -> Result<Event, String> {
        let mut event = Event {
            version: 1,
            sequence: 1,
            previous: String::new(),
            author: key.public(),
            change: Change::Create {
                nonce,
                owner: Member {
                    identity: key.public(),
                    endpoint,
                    grant: String::new(),
                    profile_ciphertext: profile,
                },
            },
            signature: key.sign(&[]),
        };
        event.signature = key.sign(&event.content()?);
        let id = event.id()?;
        Self::verify(&id, std::slice::from_ref(&event), None)?;
        Ok(event)
    }

    /// Refuse a response shorter than the last accepted state, or a fork at
    /// that state. Pass the durable local checkpoint on every refresh.
    pub fn verify(
        pinned_id: &str,
        history: &[Event],
        checkpoint: Option<(u64, &str)>,
    ) -> Result<Self, String> {
        if history.is_empty() || history.len() > MAX_EVENTS {
            return Err("invalid membership history length".into());
        }
        let first = &history[0];
        first.authenticate()?;
        if first.sequence != 1 || !first.previous.is_empty() || first.id()? != pinned_id {
            return Err("membership root does not match this group".into());
        }
        let Change::Create { nonce, owner } = &first.change else {
            return Err("missing membership root".into());
        };
        // The caller uses random bytes for this public uniqueness value.
        if nonce.len() != 64 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid group nonce".into());
        }
        validate_member(owner)?;
        if owner.identity != first.author {
            return Err("invalid group owner".into());
        }
        let mut state = Self {
            id: pinned_id.to_string(),
            sequence: 1,
            head: first.id()?,
            rejected: Default::default(),
            recovery: None,
            members: BTreeMap::from([(owner.identity, owner.clone())]),
        };
        if let Some((sequence, head)) = checkpoint {
            let at = usize::try_from(sequence)
                .ok()
                .and_then(|v| v.checked_sub(1));
            let event = at
                .and_then(|v| history.get(v))
                .ok_or("membership rollback")?;
            if event.id()? != head {
                return Err("membership fork".into());
            }
        }
        for event in &history[1..] {
            state.apply(event)?;
        }
        Ok(state)
    }

    pub fn propose(&self, key: &SecretKey, change: Change) -> Result<Event, String> {
        if self.sequence >= MAX_EVENTS as u64 {
            return Err("membership history is full".into());
        }
        let mut event = Event {
            version: 1,
            sequence: self.sequence + 1,
            previous: self.head.clone(),
            author: key.public(),
            change,
            signature: key.sign(&[]),
        };
        event.signature = key.sign(&event.content()?);
        let mut preview = self.clone();
        preview.apply(&event)?;
        Ok(event)
    }

    pub fn apply(&mut self, event: &Event) -> Result<(), String> {
        event.authenticate()?;
        if self.sequence >= MAX_EVENTS as u64
            || event.sequence != self.sequence + 1
            || event.previous != self.head
        {
            return Err("membership head changed".into());
        }
        if matches!(&event.change, Change::Recover { .. }) {
            if self.recovery != Some(event.author) {
                return Err("recovery key not active".into());
            }
        } else if !self.members.contains_key(&event.author) {
            return Err("author is not a member".into());
        }
        let next_head = event.id()?;
        match &event.change {
            Change::Create { .. } => return Err("group already exists".into()),
            Change::Admit { member } => {
                validate_member(member)?;
                if self.members.contains_key(&member.identity)
                    || self.members.values().any(|m| {
                        m.endpoint == member.endpoint
                            || m.identity == member.endpoint
                            || m.endpoint == member.identity
                    })
                    || self.members.len() >= MAX_MEMBERS
                {
                    return Err("member already present or group full".into());
                }
                self.members.insert(member.identity, member.clone());
            }
            Change::SetProfile {
                identity,
                ciphertext,
            } => {
                validate_profile(ciphertext)?;
                self.members
                    .get_mut(identity)
                    .ok_or("member not found")?
                    .profile_ciphertext = ciphertext.clone();
            }
            Change::Reject { request } => {
                if request.len() != 64 || !request.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("invalid request".into());
                }
                self.rejected.insert(request.clone());
            }
            Change::RecoveryKey { key } => self.recovery = Some(*key),
            Change::Recover { member } => {
                validate_member(member)?;
                self.members.clear();
                self.members.insert(member.identity, member.clone());
                self.recovery = None;
            }
            Change::Remove { identity } => {
                if *identity == event.author {
                    return Err("use another device to remove this device".into());
                }
                self.members.remove(identity).ok_or("member not found")?;
                self.recovery = None;
            }
        }
        self.sequence = event.sequence;
        self.head = next_head;
        Ok(())
    }
}

fn validate_profile(value: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > MAX_PROFILE_BYTES {
        return Err("invalid encrypted profile size".into());
    }
    Ok(())
}

fn validate_member(member: &Member) -> Result<(), String> {
    if member.grant.len() > 8192 {
        return Err("admission grant too large".into());
    }
    validate_profile(&member.profile_ciphertext)
}

#[cfg(test)]
mod tests;
