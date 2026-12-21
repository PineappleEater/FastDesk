//! The shared directory deliberately excludes local stream preferences and
//! secrets. Serialize this type and encrypt it with the existing workspace
//! metadata encryption before publishing a member profile.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub platform: String,
    pub can_host: bool,
    pub membership_enforced: bool,
    pub note: String,
    pub group: String,
    pub favorite: bool,
    /// Last known connection addresses, never a liveness indication.
    pub direct_addrs: Vec<String>,
    pub relay_url: Option<String>,
    pub media_port: u16,
    pub sidecar_port: u16,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            platform: String::new(),
            can_host: false,
            membership_enforced: false,
            note: String::new(),
            group: String::new(),
            favorite: false,
            direct_addrs: Vec::new(),
            relay_url: None,
            media_port: 37989,
            sidecar_port: 27995,
        }
    }
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 64
            || self.platform.len() > 32
            || self.note.chars().count() > 256
            || self.group.chars().count() > 64
            || self.direct_addrs.len() > 32
            || self.direct_addrs.iter().any(|v| v.len() > 256)
            || self.relay_url.as_ref().is_some_and(|v| v.len() > 1024)
        {
            return Err("invalid device profile".into());
        }
        Ok(())
    }
}
