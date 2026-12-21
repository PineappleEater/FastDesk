//! A join request proves which device is asking. It never grants membership.
use crate::{validate_member, Event, Member};
use iroh_base::SecretKey;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub group_id: String,
    pub expires_at: u64,
    pub proof: Event,
}

impl Request {
    pub fn create(
        group_id: &str,
        key: &SecretKey,
        endpoint: iroh_base::PublicKey,
        profile_ciphertext: String,
        now: u64,
        nonce: String,
    ) -> Result<Self, String> {
        let mut proof = crate::Directory::create(key, nonce, profile_ciphertext)?;
        if let crate::Change::Create { owner, .. } = &mut proof.change {
            owner.endpoint = endpoint;
        }
        // Include the target group and expiry in the signed request context.
        let expires_at = now.checked_add(300).ok_or("invalid request time")?;
        proof.previous = format!("admission:{group_id}:{expires_at}");
        proof.signature = key.sign(&proof.content()?);
        let request = Self {
            group_id: group_id.into(),
            expires_at,
            proof,
        };
        request.validate(now)?;
        Ok(request)
    }

    pub fn validate(&self, now: u64) -> Result<&Member, String> {
        if self.group_id.len() != 64 || !self.group_id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid target group".into());
        }
        if self.expires_at <= now || self.expires_at.saturating_sub(now) > 300 {
            return Err("admission request expired".into());
        }
        self.proof.authenticate()?;
        if self.proof.sequence != 1
            || self.proof.previous != format!("admission:{}:{}", self.group_id, self.expires_at)
        {
            return Err("invalid admission request".into());
        }
        let crate::Change::Create { nonce, owner } = &self.proof.change else {
            return Err("invalid admission request".into());
        };
        if nonce.len() != 64
            || !nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || owner.identity != self.proof.author
        {
            return Err("invalid admission identity".into());
        }
        validate_member(owner)?;
        Ok(owner)
    }
}
