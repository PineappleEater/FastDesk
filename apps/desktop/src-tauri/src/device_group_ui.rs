use super::*;
use fastdesk_p2p::{
    crypto::derive_workspace_keys,
    device_group::{cached, persist},
};
use fastdesk_workspace_sync::{
    client::Replica,
    personal::{self, Edit, Invitation, Settings, View},
    profile::Profile,
};
fn config(state: &AppState) -> WorkspaceConfig {
    state
        .workspace_cfg
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}
fn settings(cfg: &WorkspaceConfig) -> Settings {
    Settings {
        passphrase: cfg.passphrase.clone(),
        device_group_id: cfg.device_group_id.clone(),
        invite_code: cfg.invite_code.clone(),
        rendezvous_url: cfg.rendezvous_url.clone(),
        relay_url: cfg.relay_url.clone(),
    }
}
fn local_profile(cfg: &WorkspaceConfig) -> Profile {
    Profile {
        name: cfg.device_name.clone(),
        platform: std::env::consts::OS.into(),
        can_host: cfg.host_mode_enabled,
        membership_enforced: true,
        ..Default::default()
    }
}
async fn meta(cfg: &WorkspaceConfig) -> Result<[u8; 32], String> {
    // Deriving the key is slow on purpose. The last one stays in memory, where
    // the passphrase already is.
    static LAST: Mutex<Option<(String, [u8; 32])>> = Mutex::new(None);
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((pass, key)) = last().as_ref() {
        if *pass == cfg.passphrase {
            return Ok(*key);
        }
    }
    let pass = cfg.passphrase.clone();
    let key = tokio::task::spawn_blocking(move || derive_workspace_keys(&pass).map(|k| k.meta_key))
        .await
        .map_err(|_| "无法读取设备凭据")??;
    *last() = Some((cfg.passphrase.clone(), key));
    Ok(key)
}
async fn ready(state: &AppState, rt: &P2pRuntime) -> Result<(), String> {
    let active = state.meta.lock().map(|m| m.is_some()).unwrap_or(true);
    if active || rt.has_busy_host_conns().await {
        return Err("远控结束后再更换设备组".into());
    }
    Ok(())
}
pub async fn invitation(rt: &P2pRuntime, cfg: &WorkspaceConfig) -> Result<String, String> {
    // An invitation is made on this device. The saved directory is at most a few
    // seconds old, so opening the QR code does not wait for the server.
    let rep = match cached(&cfg.device_group_id) {
        Ok(Some(rep)) => rep,
        _ => current(rt, cfg).await?,
    };
    if !rep
        .directory()?
        .members
        .contains_key(&rt.node.secret_key.public())
    {
        return Err("这台设备已被移除".into());
    }
    Invitation::create(&settings(cfg), &meta(cfg).await?)
}
async fn current(rt: &P2pRuntime, cfg: &WorkspaceConfig) -> Result<Replica, String> {
    let rep = rt
        .synchronize_device_group()
        .await?
        .ok_or("尚未启用设备同步")?;
    if rep.group_id != cfg.device_group_id {
        return Err("设备组已变化，请刷新".into());
    }
    Ok(rep)
}
async fn display(
    rt: &P2pRuntime,
    cfg: &WorkspaceConfig,
    rep: &Replica,
    online: bool,
) -> Result<View, String> {
    let req = if online {
        rt.group_client(cfg)?.pending(&rep.group_id).await?
    } else {
        vec![]
    };
    let mut v = personal::view(rep, &rt.node.secret_key, &meta(cfg).await?, &req)?;
    v.offline = !online;
    Ok(v)
}
#[tauri::command]
pub async fn device_group_status(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<View, String> {
    let cfg = config(&state);
    if cfg.device_group_id.is_empty() {
        return Ok(View::default());
    }
    let rt = ensure_p2p_runtime(&state).await?;
    if refresh.unwrap_or(true) {
        if let Ok(rep) = current(&rt, &cfg).await {
            return display(&rt, &cfg, &rep, true).await;
        }
    }
    let rep = cached(&cfg.device_group_id)?.ok_or("设备目录暂时不可用")?;
    display(&rt, &cfg, &rep, false).await
}
#[tauri::command]
pub async fn create_device_group(state: State<'_, AppState>) -> Result<View, String> {
    let mut cfg = config(&state);
    if !cfg.device_group_id.is_empty() {
        return device_group_status(state, Some(true)).await;
    }
    let prior_passphrase = cfg.passphrase.clone();
    let rt = ensure_p2p_runtime(&state).await?;
    ready(&state, &rt).await?;
    // A freshly created set gets a new connection secret. Previously paired
    // clients must never be able to decrypt its directory via a v1 link.
    {
        cfg.passphrase = fastdesk_p2p::crypto::generate_random_passphrase();
        cfg.known_peers.clear();
        cfg.hidden_peers.clear();
        cfg.peer_aliases.clear();
    }
    let root = personal::root(
        &rt.node.secret_key,
        rt.canonical_host_endpoint_id()
            .parse()
            .map_err(|_| "设备身份不可用")?,
        &meta(&cfg).await?,
        &local_profile(&cfg),
    )?;
    let rep = rt
        .group_client(&cfg)?
        .create(root)
        .await
        .map_err(|_| "暂时无法启用同步，请检查发现服务。原有配对已保留。")?;
    let current = config(&state);
    if !current.device_group_id.is_empty()
        || current.rendezvous_url != cfg.rendezvous_url
        || prior_passphrase != current.passphrase
    {
        return Err("设备配置已更新，请重试".into());
    }
    persist(&rep)?;
    cfg.device_group_id = rep.group_id.clone();
    save_workspace_config_inner(state.clone(), cfg.clone(), true).await?;
    let rt = ensure_p2p_runtime(&state).await?;
    display(&rt, &cfg, &rep, true).await
}
#[tauri::command]
pub async fn device_group_action(
    state: State<'_, AppState>,
    action: String,
    edit: Edit,
) -> Result<View, String> {
    let cfg = config(&state);
    let rt = ensure_p2p_runtime(&state).await?;
    let rep = current(&rt, &cfg).await?;
    let client = rt.group_client(&cfg)?;
    let next = personal::edit(
        &client,
        &rep,
        &rt.node.secret_key,
        &settings(&cfg),
        &meta(&cfg).await?,
        &action,
        edit,
    )
    .await?;
    persist(&next)?;
    if let Some(p) = rt.membership_policy() {
        p.accept(&next)?;
    }
    display(&rt, &cfg, &next, true).await
}
#[tauri::command]
pub async fn device_group_recovery(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = config(&state);
    let rt = ensure_p2p_runtime(&state).await?;
    let rep = current(&rt, &cfg).await?;
    let (token, update) = personal::backup(&settings(&cfg))?;
    let next = rt
        .group_client(&cfg)?
        .change(&rep, &rt.node.secret_key, update)
        .await?;
    persist(&next)?;
    Ok(token)
}
// A poll returns an empty result until another device approves. No settings
// or peer caches are changed while a request is pending.
#[tauri::command]
pub fn pair_link_version(uri: String) -> Result<u64, String> {
    Ok(personal::decode::<Value>(&uri)?
        .get("v")
        .and_then(Value::as_u64)
        .unwrap_or(1))
}
#[tauri::command]
pub async fn join_device_group(
    state: State<'_, AppState>,
    uri: String,
    submit: bool,
    request_id: Option<String>,
) -> Result<Value, String> {
    let old = config(&state);
    let rt = ensure_p2p_runtime(&state).await?;
    let key = &rt.node.secret_key;
    let ep = rt
        .canonical_host_endpoint_id()
        .parse()
        .map_err(|_| "设备身份不可用")?;
    let mut cfg = old.clone();
    let (rep, credentials) = if uri.trim().starts_with("FD-RECOVER-") {
        if !submit {
            return Err("请确认恢复".into());
        }
        let (cred, recovery) = personal::restore(&uri)?;
        ready(&state, &rt).await?;
        cfg.rendezvous_url = cred.rendezvous_url.clone();
        cfg.invite_code = cred.invite_code.clone();
        cfg.passphrase = cred.passphrase.clone();
        let client = rt.group_client(&cfg)?;
        let prior = client.load(&cred.device_group_id).await?;
        let change = personal::recover(key, ep, &meta(&cfg).await?, &local_profile(&old))?;
        (client.change(&prior, &recovery, change).await?, cred)
    } else {
        let invite = Invitation::parse(&uri)?;
        cfg.rendezvous_url = invite.rendezvous_url.clone();
        cfg.invite_code = invite.invite_code.clone();
        let client = rt.group_client(&cfg)?;
        let rep = client.load(&invite.device_group_id).await?;
        if let Some(request) = request_id {
            if rep.directory()?.rejected.contains(&request) {
                return Err("加入请求已被拒绝".into());
            }
        }
        if old.device_group_id == invite.device_group_id
            && rep.directory()?.members.contains_key(&key.public())
        {
            return Ok(json!({"joined":true}));
        }
        if let Some(cred) = personal::receive(&rep, key, ep)? {
            (rep, cred)
        } else {
            if submit {
                ready(&state, &rt).await?;
                let req = invite.request(key, ep, &local_profile(&old))?;
                client.request_admission(&req).await?;
                return Ok(json!({"joined":false,"request_id":req.proof.id()?}));
            }
            return Ok(json!({"joined":false}));
        }
    };
    ready(&state, &rt).await?;
    if config(&state).device_group_id != old.device_group_id {
        return Err("设备组已变化，请重试".into());
    }
    cfg.device_group_id = credentials.device_group_id;
    cfg.passphrase = credentials.passphrase;
    cfg.invite_code = credentials.invite_code;
    cfg.rendezvous_url = credentials.rendezvous_url;
    cfg.relay_url = credentials.relay_url;
    personal::view(&rep, key, &meta(&cfg).await?, &[])?;
    if old.passphrase != cfg.passphrase {
        cfg.known_peers.clear();
        cfg.hidden_peers.clear();
        cfg.trusted_endpoint_ids.clear();
        cfg.peer_aliases.clear();
    }
    persist(&rep)?;
    save_workspace_config_inner(state, cfg, true).await?;
    Ok(json!({"joined":true}))
}
pub async fn watch(app: AppHandle) {
    let mut last = String::new();
    let mut announced = notice::Announced::default();
    let mut prepared = false;
    loop {
        tokio::time::sleep(Duration::from_secs(6)).await;
        let st = app.state::<AppState>();
        if st.exiting.load(Ordering::Acquire) {
            break;
        }
        let cfg = config(&st);
        if cfg.device_group_id.is_empty() {
            last.clear();
            continue;
        }
        let Ok(rt) = ensure_p2p_runtime(&st).await else {
            continue;
        };
        let Ok(rep) = current(&rt, &cfg).await else {
            continue;
        };
        let Ok(d) = rep.directory() else { continue };
        if !prepared {
            prepared = true;
            notice::prepare(&app);
        }

        if let Ok(mut v) = display(&rt, &cfg, &rep, true).await {
            let fingerprint = format!(
                "{}:{:?}",
                d.head,
                v.requests.iter().map(|r| &r.request_id).collect::<Vec<_>>()
            );
            if fingerprint != last {
                last = fingerprint;
                v.offline = false;
                let _ = app.emit_to("main", "fastdesk-device-group", &v);
                if v.requests.is_empty() {
                    notice::clear();
                }
            }
            if let Some(id) = announced.next(v.requests.iter().map(|r| r.request_id.as_str())) {
                if let Some(row) = v.requests.iter().find(|r| r.request_id == id) {
                    let code: String = id.chars().take(8).collect();
                    let english = cfg.language.starts_with("en");
                    notice::join_request(&app, &row.profile.name, &code, english).await;
                }
            }
        }
    }
}
pub fn merge_hosts(cfg: &WorkspaceConfig, list: &mut Vec<PeerDevice>, local_ep: Option<String>) {
    if cfg.device_group_id.is_empty() {
        return;
    }
    let Ok(Some(rep)) = cached(&cfg.device_group_id) else {
        list.retain(|d| d.is_self);
        return;
    };
    let Ok(dir) = rep.directory() else { return };
    let Ok(keys) = derive_workspace_keys(&cfg.passphrase) else {
        return;
    };
    let mine = dir
        .members
        .values()
        .any(|m| Some(m.endpoint.to_string()) == local_ep);
    list.retain(|dev| {
        dev.is_self
            || (mine
                && dev
                    .endpoint_id
                    .as_ref()
                    .is_some_and(|id| dir.members.values().any(|m| m.endpoint.to_string() == *id)))
    });
    if !mine {
        return;
    }
    for m in dir.members.values() {
        let Ok(p) = personal::profile(&keys.meta_key, m) else {
            continue;
        };
        let ep = m.endpoint.to_string();
        if local_ep.as_ref() == Some(&ep)
            || !p.can_host
            || list.iter().any(|x| x.endpoint_id.as_ref() == Some(&ep))
        {
            continue;
        }
        let os = match p.platform.as_str() {
            "windows" => OsKind::Windows,
            "macos" => OsKind::MacOS,
            _ => OsKind::Unknown,
        };
        list.push(PeerDevice {
            id: ep.clone(),
            name: p.name,
            os,
            ip: String::new(),
            media_port: p.media_port,
            sidecar_port: p.sidecar_port,
            online: false,
            is_self: false,
            host_ready: false,
            codec_summary: "离线".into(),
            transport_kind: "p2p".into(),
            link_mode: "offline".into(),
            relay_region: String::new(),
            rtt_ms: None,
            endpoint_id: Some(ep),
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        });
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct GuestInvite {
    pub v: u8,
    pub guest_secret: String,
    pub expires_at: u64,
    pub endpoint: String,
    pub name: String,
    pub os: OsKind,
    pub direct_addrs: Vec<String>,
    pub relay_url: Option<String>,
}
impl GuestInvite {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let g = personal::decode::<Self>(raw)?;
        let now = personal::now();
        if g.v != 3
            || g.expires_at <= now
            || g.expires_at > now + 300
            || g.guest_secret.len() != 64
            || !g.guest_secret.bytes().all(|b| b.is_ascii_hexdigit())
            || g.endpoint
                .parse::<fastdesk_p2p::iroh::EndpointId>()
                .is_err()
            || g.direct_addrs.len() > 32
            || g.name.len() > 256
        {
            return Err("临时分享无效或已过期".into());
        }
        Ok(g)
    }
}
#[tauri::command]
pub async fn temporary_share(state: State<'_, AppState>, cancel: bool) -> Result<String, String> {
    let cfg = config(&state);
    if !cancel && !cfg.host_mode_enabled {
        return Err("请先开启允许连入".into());
    }
    let rt = ensure_p2p_runtime(&state).await?;
    if !cancel {
        ready(&state, &rt).await?
    }
    let host = rt.local_announcement().await;
    let secret = personal::random_id();
    let password = secret.clone();
    let auth = if cancel {
        None
    } else {
        Some(
            tokio::task::spawn_blocking(move || {
                derive_workspace_keys(&password).map(|k| k.auth_key)
            })
            .await
            .map_err(|_| "生成分享失败")??,
        )
    };
    #[cfg(target_os = "windows")]
    {
        let token = local_sidecar_token_for_control(&state).ok_or("后台服务未就绪")?;
        sidecar_client::set_temporary_share(&token, &host.endpoint_id, auth).await?;
    }
    #[cfg(not(target_os = "windows"))]
    fastdesk_core_proto::guest::set(host.endpoint_id.clone(), auth)?;
    if cancel {
        return Ok(String::new());
    }
    let relay_url = host.relay_url.filter(|s| {
        reqwest::Url::parse(s).is_ok_and(|u| {
            u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
                && u.path() == "/"
        })
    });
    personal::encode(&GuestInvite {
        v: 3,
        guest_secret: secret,
        expires_at: personal::now() + 300,
        endpoint: host.endpoint_id,
        name: host.hostname,
        os: host.os,
        direct_addrs: host.direct_addrs,
        relay_url,
    })
}
