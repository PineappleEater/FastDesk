//! Native iOS/Android group management. Native callers keep identity and
//! workspace credentials in secure storage and persist only returned replicas.
use fastdesk_workspace_sync::{
    client::{Client, Replica},
    personal::{self, Edit, Invitation, Settings},
    profile::Profile,
};
use iroh::SecretKey;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::RwLock;

static DEVICE_IDENTITY: RwLock<Option<[u8; 32]>> = RwLock::new(None);

pub fn configure_identity(raw: &str) -> bool {
    let key = hex::decode(raw)
        .ok()
        .and_then(|v| <[u8; 32]>::try_from(v).ok());
    let Some(key) = key else {
        return false;
    };
    let Ok(mut slot) = DEVICE_IDENTITY.write() else {
        return false;
    };
    *slot = Some(key);
    true
}

pub fn identity_bytes() -> Option<[u8; 32]> {
    DEVICE_IDENTITY.read().ok().and_then(|v| *v)
}

fn nonce() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn new_identity() -> String {
    nonce()
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Action {
    action: String,
    settings: Settings,
    uri: String,
    replica: Option<Replica>,
    profile: Profile,
    edit: Edit,
    request_id: String,
}
fn client(s: &Settings) -> Result<Client, String> {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "create device sync client")?;
    Client::new(
        http,
        crate::resolve_default_rendezvous_url(&s.rendezvous_url),
        &s.invite_code,
    )
}
async fn execute(a: Action) -> Result<Value, String> {
    let key = SecretKey::from_bytes(&identity_bytes().ok_or("device identity unavailable")?);
    let ep = key.public();
    let mut cfg = a.settings;
    let mut out = json!({});
    let op = a.action.as_str();
    let mut rep = match op {
        "join" | "poll" => {
            let inv = Invitation::parse(&a.uri)?;
            let service = client(&Settings {
                rendezvous_url: inv.rendezvous_url.clone(),
                invite_code: inv.invite_code.clone(),
                ..Default::default()
            })?;
            let rep = service.load(&inv.device_group_id).await?;
            if !a.request_id.is_empty() && rep.directory()?.rejected.contains(&a.request_id) {
                return Err("加入请求已被拒绝".into());
            }
            if cfg.device_group_id != rep.group_id || !rep.directory()?.members.contains_key(&ep) {
                if let Some(grant) = personal::receive(&rep, &key, ep)? {
                    cfg = grant;
                } else if op == "join" {
                    let req = inv.request(&key, ep, &a.profile)?;
                    service.request_admission(&req).await?;
                    return Ok(json!({"pending":true,"request_id":req.proof.id()?}));
                } else {
                    return Ok(json!({"pending":true,"request_id":a.request_id}));
                }
            }
            rep
        }
        "recover" => {
            let (cred, token) = personal::restore(&a.uri)?;
            cfg = cred;
            let service = client(&cfg)?;
            let old = service.load(&cfg.device_group_id).await?;
            let keys = crate::crypto::derive_workspace_keys(&cfg.passphrase)?;
            service
                .change(
                    &old,
                    &token,
                    personal::recover(&key, ep, keys.meta_key(), &a.profile)?,
                )
                .await?
        }
        "create" if cfg.device_group_id.is_empty() => {
            if cfg.passphrase.is_empty() {
                cfg.passphrase = personal::random_id()
            }
            let keys = crate::crypto::derive_workspace_keys(&cfg.passphrase)?;
            let rep = client(&cfg)?
                .create(personal::root(&key, ep, keys.meta_key(), &a.profile)?)
                .await?;
            cfg.device_group_id = rep.group_id.clone();
            rep
        }
        _ => {
            let service = client(&cfg)?;
            match a.replica {
                Some(local) if local.group_id == cfg.device_group_id => {
                    match service.refresh(&local).await {
                        Err(_) if op == "refresh" => {
                            out["offline"] = json!(true);
                            local
                        }
                        other => other?,
                    }
                }
                Some(_) => return Err("device group changed".into()),
                None => service.load(&cfg.device_group_id).await?,
            }
        }
    };
    let service = client(&cfg)?;
    let keys = crate::crypto::derive_workspace_keys(&cfg.passphrase)?;
    let meta = keys.meta_key();
    match op {
        "invite" | "backup" => {
            if !rep.directory()?.members.contains_key(&ep) {
                return Err("设备已移除".into());
            }
            if op == "invite" {
                out["link"] = json!(Invitation::create(&cfg, meta)?);
            } else {
                let (code, update) = personal::backup(&cfg)?;
                rep = service.change(&rep, &key, update).await?;
                out["link"] = json!(code);
            }
        }
        "refresh" | "join" | "poll" | "recover" | "create" => {}
        _ => {
            rep = personal::edit(&service, &rep, &key, &cfg, meta, op, a.edit).await?;
        }
    }
    let pending = if out["offline"] == true {
        vec![]
    } else {
        service.pending(&rep.group_id).await.unwrap_or_default()
    };
    let mut view = personal::view(&rep, &key, meta, &pending)?;
    view.offline = out["offline"] == true;
    if matches!(op, "join" | "poll" | "recover" | "create") {
        out["settings"] = json!(cfg);
    }
    out["view"] = json!(view);
    out["replica"] = json!(rep);
    Ok(out)
}
pub fn run_json(raw: &str) -> Result<Value, String> {
    let a: Action = serde_json::from_str(raw).map_err(|_| "invalid device group request")?;
    crate::shared_runtime().block_on(execute(a))
}
