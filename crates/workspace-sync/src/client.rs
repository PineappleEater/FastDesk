//! Shared native client. A successful HTTP response is still untrusted until
//! verified against the local root and checkpoint.

use crate::{Change, Directory, Event};
use iroh_base::SecretKey;
use serde::{Deserialize, Serialize};

const MAX_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replica {
    pub group_id: String,
    pub events: Vec<Event>,
}

impl Replica {
    pub fn from_root(root: Event) -> Result<Self, String> {
        let group_id = root.id()?;
        let replica = Self {
            group_id,
            events: vec![root],
        };
        replica.directory()?;
        Ok(replica)
    }

    pub fn directory(&self) -> Result<Directory, String> {
        Directory::verify(&self.group_id, &self.events, None)
    }

    pub fn accept(&self, events: Vec<Event>) -> Result<Self, String> {
        let prior = self.directory()?;
        Directory::verify(&self.group_id, &events, Some((prior.sequence, &prior.head)))?;
        Ok(Self {
            group_id: self.group_id.clone(),
            events,
        })
    }
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: reqwest::Url,
    invite: String,
}

impl Client {
    /// The device-group ID is a pinned root hash. Workspace and private device
    /// keys must never be passed as the service invite.
    pub fn new(http: reqwest::Client, base: &str, service_invite: &str) -> Result<Self, String> {
        let mut base = reqwest::Url::parse(base).map_err(|_| "invalid directory service URL")?;
        if !matches!(base.scheme(), "https" | "http")
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("invalid directory service URL".into());
        }
        let path = format!("{}/", base.path().trim_end_matches('/'));
        base.set_path(&path);
        Ok(Self {
            http,
            base,
            invite: service_invite.into(),
        })
    }

    fn url(&self, id: &str) -> Result<reqwest::Url, String> {
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid device group ID".into());
        }
        self.base
            .join(&format!("v2/device-groups/{id}"))
            .map_err(|_| "invalid group URL".into())
    }

    fn request(
        &self,
        method: reqwest::Method,
        id: &str,
    ) -> Result<reqwest::RequestBuilder, String> {
        Ok(self
            .http
            .request(method, self.url(id)?)
            .header("X-Invite-Code", &self.invite)
            .timeout(std::time::Duration::from_secs(6)))
    }

    pub async fn create(&self, root: Event) -> Result<Replica, String> {
        let replica = Replica::from_root(root.clone())?;
        self.send(&replica.group_id, &root).await?;
        Ok(replica)
    }

    /// Fetch a newly invited group from an independently pinned root ID.
    /// Call refresh with the returned replica for subsequent requests.
    pub async fn load(&self, pinned_id: &str) -> Result<Replica, String> {
        let events = self.fetch(pinned_id).await?;
        let replica = Replica {
            group_id: pinned_id.to_string(),
            events,
        };
        replica.directory()?;
        Ok(replica)
    }

    pub async fn refresh(&self, replica: &Replica) -> Result<Replica, String> {
        replica.accept(self.fetch(&replica.group_id).await?)
    }

    pub async fn request_admission(
        &self,
        request: &crate::admission::Request,
    ) -> Result<(), String> {
        let url = self
            .url(&request.group_id)?
            .join(&format!("{}/requests", request.group_id))
            .map_err(|_| "invalid admission URL")?;
        let response = self
            .http
            .post(url)
            .header("X-Invite-Code", &self.invite)
            .timeout(std::time::Duration::from_secs(6))
            .json(request)
            .send()
            .await
            .map_err(|_| "device sync service unreachable")?;
        if response.status() != reqwest::StatusCode::OK {
            return Err("admission request was not accepted".into());
        }
        Ok(())
    }

    pub async fn pending(&self, group_id: &str) -> Result<Vec<crate::admission::Request>, String> {
        let url = self
            .url(group_id)?
            .join(&format!("{group_id}/requests"))
            .map_err(|_| "invalid admission URL")?;
        let mut response = self
            .http
            .get(url)
            .header("X-Invite-Code", &self.invite)
            .timeout(std::time::Duration::from_secs(6))
            .send()
            .await
            .map_err(|_| "device sync service unreachable")?;
        if response.status() != reqwest::StatusCode::OK {
            return Err("admission requests unavailable".into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "incomplete admission response")?
        {
            if bytes.len().saturating_add(chunk.len()) > 2 * 1024 * 1024 {
                return Err("admission response too large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| "invalid admission response".into())
    }

    pub async fn change(
        &self,
        replica: &Replica,
        key: &SecretKey,
        change: Change,
    ) -> Result<Replica, String> {
        // Callers surface conflicts and refresh before retrying the user action.
        // Replaying a previously authorized operation after a roster change
        // without asking its current policy would be incorrect.
        let event = replica.directory()?.propose(key, change)?;
        self.send(&replica.group_id, &event).await?;
        let mut events = replica.events.clone();
        events.push(event);
        replica.accept(events)
    }

    async fn send(&self, id: &str, event: &Event) -> Result<(), String> {
        let response = self
            .request(reqwest::Method::POST, id)?
            .json(event)
            .send()
            .await
            .map_err(|_| "device sync service unreachable")?;
        match response.status() {
            reqwest::StatusCode::OK => Ok(()),
            reqwest::StatusCode::CONFLICT => Err("device group changed; refresh and retry".into()),
            reqwest::StatusCode::SERVICE_UNAVAILABLE => {
                Err("device sync unavailable on this server".into())
            }
            _ => Err("device sync change was not accepted".into()),
        }
    }

    async fn fetch(&self, id: &str) -> Result<Vec<Event>, String> {
        let mut response = self
            .request(reqwest::Method::GET, id)?
            .send()
            .await
            .map_err(|_| "device sync service unreachable")?;
        if !response.status().is_success() {
            return Err("device sync unavailable; retained local directory".into());
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE_BYTES as u64)
        {
            return Err("device directory response too large".into());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "incomplete directory response")?
        {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                return Err("device directory response too large".into());
            }
            body.extend_from_slice(&chunk);
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Response {
            events: Vec<Event>,
        }
        let response: Response =
            serde_json::from_slice(&body).map_err(|_| "invalid directory response")?;
        Ok(response.events)
    }
}
