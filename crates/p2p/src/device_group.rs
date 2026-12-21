use crate::P2pRuntime;
use fastdesk_proto::WorkspaceConfig;
use fastdesk_workspace_sync::{
    client::{Client, Replica},
    policy::Policy,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

fn replica_path(id: &str) -> Result<PathBuf, String> {
    if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid device group ID".into());
    }
    Ok(dirs::config_dir()
        .ok_or("configuration directory unavailable")?
        .join("FastDesk")
        .join("device-groups")
        .join(format!("{id}.json")))
}

pub fn cached(id: &str) -> Result<Option<Replica>, String> {
    let path = replica_path(id)?;
    match std::fs::read(path) {
        Ok(bytes) => {
            if bytes.len() > 5 * 1024 * 1024 {
                return Err("local directory too large".into());
            }
            let replica: Replica =
                serde_json::from_slice(&bytes).map_err(|_| "invalid local directory")?;
            if replica.group_id != id {
                return Err("local directory belongs to another group".into());
            }
            replica.directory()?;
            Ok(Some(replica))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("local directory unavailable".into()),
    }
}

pub fn persist(replica: &Replica) -> Result<(), String> {
    use std::io::Write;
    replica.directory()?;
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _locked = WRITE.lock().map_err(|_| "directory cache unavailable")?;
    if let Some(old) = cached(&replica.group_id)? {
        old.accept(replica.events.clone())?;
        if old.events.len() == replica.events.len() {
            return Ok(());
        }
    }
    let path = replica_path(&replica.group_id)?;
    let parent = path.parent().unwrap();
    std::fs::create_dir_all(parent).map_err(|_| "create device group directory")?;
    let bytes = serde_json::to_vec(replica).map_err(|_| "encode device group cache")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "prepare directory cache")?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "write directory cache")?;
    temp.persist(path).map_err(|_| "save directory cache")?;
    Ok(())
}

impl P2pRuntime {
    pub fn membership_policy(&self) -> Option<Arc<Policy>> {
        self.device_group_policy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn group_client(&self, cfg: &WorkspaceConfig) -> Result<Client, String> {
        client_for(cfg, self.node.bypass_proxy_url())
    }

    pub async fn synchronize_device_group(&self) -> Result<Option<Replica>, String> {
        let cfg = self.cfg.lock().await.clone();
        let id = cfg.device_group_id.trim();
        if id.is_empty() {
            *self
                .device_group_policy
                .lock()
                .map_err(|_| "membership unavailable")? = None;
            return Ok(None);
        }
        let policy = {
            let mut slot = self
                .device_group_policy
                .lock()
                .map_err(|_| "membership unavailable")?;
            if slot.as_ref().is_none_or(|p| p.group_id() != id) {
                *slot = Some(Arc::new(Policy::new(
                    id.into(),
                    Duration::from_secs(90),
                    self.node.secret_key.public().to_string(),
                )));
            }
            slot.clone().unwrap()
        };
        let replica = refresh_policy(&cfg, &policy, self.node.bypass_proxy_url()).await?;
        Ok(Some(replica))
    }
}

pub fn client_for(cfg: &WorkspaceConfig, proxy: Option<&reqwest::Url>) -> Result<Client, String> {
    let mut builder = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
    if let Some(proxy) = proxy {
        builder =
            builder.proxy(reqwest::Proxy::all(proxy.as_str()).map_err(|_| "invalid local proxy")?);
    }
    let http = builder.build().map_err(|_| "create device sync client")?;
    Client::new(http, cfg.effective_rendezvous_url(), &cfg.invite_code)
}

pub async fn refresh_policy(
    cfg: &WorkspaceConfig,
    policy: &Policy,
    proxy: Option<&reqwest::Url>,
) -> Result<Replica, String> {
    if policy.group_id() != cfg.device_group_id {
        return Err("device group changed".into());
    }
    let cache_id = cfg.device_group_id.clone();
    let old = tokio::task::spawn_blocking(move || cached(&cache_id))
        .await
        .map_err(|_| "read device directory")??;
    let client = client_for(cfg, proxy)?;
    let replica = match old {
        Some(old) => client.refresh(&old).await?,
        None => client.load(&cfg.device_group_id).await?,
    };
    // Do not refresh the authorization lease if local persistence failed.
    let save = replica.clone();
    tokio::task::spawn_blocking(move || persist(&save))
        .await
        .map_err(|_| "save device directory")??;
    policy.accept(&replica)?;
    Ok(replica)
}
