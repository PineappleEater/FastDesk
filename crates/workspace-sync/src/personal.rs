//! Personal invitations contain only a short-lived request capability.
//! A confirmed device gets a separate sealed copy of connection settings.
use crate::{
    admission::Request,
    client::{Client, Replica},
    profile::Profile,
    Change, Directory, Member,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chacha20poly1305::{aead::Aead, ChaCha20Poly1305, KeyInit};
use iroh_base::{PublicKey, SecretKey};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn random_id() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub passphrase: String,
    pub rendezvous_url: String,
    pub relay_url: String,
    pub invite_code: String,
    pub device_group_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct Invitation {
    pub v: u8,
    pub device_group_id: String,
    pub rendezvous_url: String,
    pub invite_code: String,
    pub expires_at: u64,
    pub nonce: String,
    token: String,
}
#[derive(Serialize, Deserialize)]
struct Application {
    name: String,
    platform: String,
    can_host: bool,
    box_key: [u8; 32],
    identity: PublicKey,
    endpoint: PublicKey,
}
#[derive(Serialize, Deserialize)]
struct Sealed {
    settings: Settings,
    identity: PublicKey,
    endpoint: PublicKey,
}
#[derive(Serialize, Deserialize)]
struct Backup {
    settings: Settings,
    recovery: String,
}
#[derive(Serialize)]
pub struct Row {
    pub identity: String,
    pub endpoint: String,
    pub profile: Profile,
    pub is_self: bool,
    pub request_id: String,
}
#[derive(Serialize, Default)]
pub struct View {
    pub enabled: bool,
    pub admitted: bool,
    pub group_id: String,
    pub members: Vec<Row>,
    pub requests: Vec<Row>,
    pub offline: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub target: String,
    pub note: Option<String>,
    pub group: Option<String>,
    pub favorite: Option<bool>,
    pub request_id: String,
}
pub fn encode<T: Serialize>(data: &T) -> Result<String, String> {
    Ok(format!(
        "fastdesk://join?data={}",
        B64.encode(serde_json::to_vec(data).map_err(|_| "encode invitation")?)
    ))
}
pub fn decode<T: serde::de::DeserializeOwned>(uri: &str) -> Result<T, String> {
    let s = uri
        .trim()
        .strip_prefix("fastdesk://join?data=")
        .ok_or("invalid invitation")?;
    if s.len() > 16384 {
        return Err("invitation too large".into());
    }
    let b = B64
        .decode(s.trim_end_matches('='))
        .map_err(|_| "invalid invitation")?;
    serde_json::from_slice(&b).map_err(|_| "invalid invitation".into())
}
fn exact_key(s: &str) -> Result<[u8; 32], String> {
    let mut b = [0u8; 32];
    hex::decode_to_slice(s, &mut b).map_err(|_| "invalid key")?;
    Ok(b)
}
fn cipher(k: &[u8; 32]) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(k.into())
}
fn seal<T: Serialize>(key: &[u8; 32], value: &T) -> Result<String, String> {
    let mut n = [0; 12];
    OsRng.fill_bytes(&mut n);
    let data = serde_json::to_vec(value).map_err(|_| "invalid document")?;
    let bytes = cipher(key)
        .encrypt((&n).into(), data.as_slice())
        .map_err(|_| "could not seal document")?;
    Ok(B64.encode([n.as_slice(), &bytes].concat()))
}
fn open<T: serde::de::DeserializeOwned>(key: &[u8; 32], value: &str) -> Result<T, String> {
    let raw = B64.decode(value).map_err(|_| "invalid document")?;
    if raw.len() < 28 {
        return Err("invalid document".into());
    }
    let bytes = cipher(key)
        .decrypt(raw[..12].into(), &raw[12..])
        .map_err(|_| "document authentication failed")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid document".into())
}
fn box_key(key: &SecretKey) -> crypto_box::SecretKey {
    crypto_box::SecretKey::from(blake3::derive_key(
        "fastdesk/personal/device-grant/v1",
        &key.to_bytes(),
    ))
}
fn invitation_key(meta: &[u8; 32], group: &str, nonce: &str, expires: u64) -> [u8; 32] {
    *blake3::keyed_hash(
        meta,
        format!("fastdesk/invite/v1/{group}/{nonce}/{expires}").as_bytes(),
    )
    .as_bytes()
}
fn profile_key(meta: &[u8; 32]) -> [u8; 32] {
    blake3::derive_key("fastdesk/personal/directory/v1", meta)
}
pub fn profile(meta: &[u8; 32], member: &Member) -> Result<Profile, String> {
    let p: Profile = open(&profile_key(meta), &member.profile_ciphertext)?;
    p.validate()?;
    Ok(p)
}
fn encrypted(meta: &[u8; 32], p: &Profile) -> Result<String, String> {
    p.validate()?;
    seal(&profile_key(meta), p)
}
pub fn root(
    key: &SecretKey,
    endpoint: PublicKey,
    meta: &[u8; 32],
    p: &Profile,
) -> Result<crate::Event, String> {
    Directory::create_for_endpoint(key, random_id(), encrypted(meta, p)?, endpoint)
}
impl Invitation {
    pub fn create(settings: &Settings, meta: &[u8; 32]) -> Result<String, String> {
        let nonce = random_id();
        let expires_at = now() + 300;
        encode(&Self {
            v: 2,
            token: hex::encode(invitation_key(
                meta,
                &settings.device_group_id,
                &nonce,
                expires_at,
            )),
            nonce,
            expires_at,
            device_group_id: settings.device_group_id.clone(),
            rendezvous_url: settings.rendezvous_url.clone(),
            invite_code: settings.invite_code.clone(),
        })
    }
    pub fn parse(raw: &str) -> Result<Self, String> {
        let value: Self = decode(raw)?;
        let at = now();
        if value.v != 2 || value.expires_at <= at || value.expires_at > at + 300 {
            return Err("设备邀请已过期，请重新扫码".into());
        }
        exact_key(&value.nonce)?;
        exact_key(&value.device_group_id)?;
        exact_key(&value.token)?;
        Ok(value)
    }
    pub fn request(
        &self,
        key: &SecretKey,
        endpoint: PublicKey,
        p: &Profile,
    ) -> Result<Request, String> {
        p.validate()?;
        let data = Application {
            name: p.name.clone(),
            platform: p.platform.clone(),
            can_host: p.can_host,
            box_key: box_key(key).public_key().to_bytes(),
            identity: key.public(),
            endpoint,
        };
        let ct = seal(&exact_key(&self.token)?, &data)?;
        Request::create(
            &self.device_group_id,
            key,
            endpoint,
            ct,
            self.expires_at
                .checked_sub(300)
                .ok_or("invalid timestamp")?,
            self.nonce.clone(),
        )
    }
}
fn application(
    req: &Request,
    group: &str,
    meta: &[u8; 32],
) -> Result<(Member, Application), String> {
    let m = req.validate(now())?;
    let Change::Create { nonce, .. } = &req.proof.change else {
        return Err("invalid request".into());
    };
    if req.group_id != group {
        return Err("wrong group".into());
    }
    let data: Application = open(
        &invitation_key(meta, group, nonce, req.expires_at),
        &m.profile_ciphertext,
    )?;
    if data.identity != m.identity || data.endpoint != m.endpoint {
        return Err("request identity changed".into());
    }
    Ok((m.clone(), data))
}
fn applicant(data: &Application) -> Profile {
    Profile {
        name: data.name.clone(),
        platform: data.platform.clone(),
        can_host: data.can_host,
        membership_enforced: true,
        ..Default::default()
    }
}
pub fn view(
    replica: &Replica,
    key: &SecretKey,
    meta: &[u8; 32],
    requests: &[Request],
) -> Result<View, String> {
    let d = replica.directory()?;
    let mut v = View {
        enabled: true,
        admitted: d.members.contains_key(&key.public()),
        group_id: d.id.clone(),
        ..Default::default()
    };
    if !v.admitted {
        return Ok(v);
    }
    for m in d.members.values() {
        let profile = profile(meta, m)?;
        v.members.push(Row {
            identity: m.identity.to_string(),
            endpoint: m.endpoint.to_string(),
            is_self: m.identity == key.public(),
            profile,
            request_id: String::new(),
        });
    }
    v.members.sort_by(|a, b| {
        b.profile
            .favorite
            .cmp(&a.profile.favorite)
            .then(a.profile.group.cmp(&b.profile.group))
            .then(a.profile.name.cmp(&b.profile.name))
    });
    for req in requests {
        if let Ok((m, info)) = application(req, &d.id, meta) {
            let request_id = req.proof.id()?;
            if d.rejected.contains(&request_id) || d.members.contains_key(&m.identity) {
                continue;
            }
            let profile = applicant(&info);
            if profile.validate().is_err() {
                continue;
            }
            v.requests.push(Row {
                identity: m.identity.to_string(),
                endpoint: m.endpoint.to_string(),
                is_self: false,
                profile,
                request_id,
            });
        }
    }
    Ok(v)
}
pub fn approve(req: &Request, settings: &Settings, meta: &[u8; 32]) -> Result<Change, String> {
    let (mut member, data) = application(req, &settings.device_group_id, meta)?;
    let payload = serde_json::to_vec(&Sealed {
        settings: settings.clone(),
        identity: member.identity,
        endpoint: member.endpoint,
    })
    .map_err(|_| "encode grant")?;
    let recipient = crypto_box::PublicKey::from(data.box_key);
    member.grant = B64.encode(
        recipient
            .seal(&mut OsRng, &payload)
            .map_err(|_| "issue grant")?,
    );
    member.profile_ciphertext = encrypted(meta, &applicant(&data))?;
    Ok(Change::Admit { member })
}
pub fn receive(
    replica: &Replica,
    key: &SecretKey,
    endpoint: PublicKey,
) -> Result<Option<Settings>, String> {
    let d = replica.directory()?;
    let Some(m) = d.members.get(&key.public()) else {
        return Ok(None);
    };
    let bytes = B64.decode(&m.grant).map_err(|_| "invalid approval")?;
    let payload = box_key(key)
        .unseal(&bytes)
        .map_err(|_| "invalid approval")?;
    let data: Sealed = serde_json::from_slice(&payload).map_err(|_| "invalid approval")?;
    if data.identity != key.public()
        || data.endpoint != endpoint
        || data.settings.device_group_id != d.id
    {
        return Err("wrong recipient".into());
    }
    Ok(Some(data.settings))
}
pub async fn edit(
    client: &Client,
    replica: &Replica,
    key: &SecretKey,
    settings: &Settings,
    meta: &[u8; 32],
    action: &str,
    edit: Edit,
) -> Result<Replica, String> {
    let d = replica.directory()?;
    if !d.members.contains_key(&key.public()) || d.id != settings.device_group_id {
        return Err("当前设备未加入".into());
    }
    let identity = edit.target.parse().map_err(|_| "无效设备")?;
    let change = match action {
        "approve" | "reject" => {
            let requests = client.pending(&d.id).await?;
            let req = requests
                .iter()
                .find(|r| {
                    r.proof.author == identity
                        && r.proof.id().ok().as_ref() == Some(&edit.request_id)
                })
                .ok_or("加入请求已变化，请刷新")?;
            if d.rejected.contains(&edit.request_id) {
                return Err("已拒绝该请求".into());
            }
            if action == "approve" {
                approve(req, settings, meta)?
            } else {
                Change::Reject {
                    request: edit.request_id,
                }
            }
        }
        "remove" => Change::Remove { identity },
        "profile" => {
            let mut p = profile(meta, d.members.get(&identity).ok_or("设备已移除")?)?;
            if let Some(x) = edit.note {
                p.note = x.trim().into()
            }
            if let Some(x) = edit.group {
                p.group = x.trim().into()
            }
            if let Some(x) = edit.favorite {
                p.favorite = x
            }
            Change::SetProfile {
                identity,
                ciphertext: encrypted(meta, &p)?,
            }
        }
        _ => return Err("unknown action".into()),
    };
    client.change(replica, key, change).await
}
pub fn backup(settings: &Settings) -> Result<(String, Change), String> {
    let recovery = random_id();
    let key = SecretKey::from_bytes(&exact_key(&recovery)?);
    Ok((
        format!(
            "FD-RECOVER-{}",
            B64.encode(
                serde_json::to_vec(&Backup {
                    recovery,
                    settings: settings.clone()
                })
                .map_err(|_| "encode recovery")?
            )
        ),
        Change::RecoveryKey { key: key.public() },
    ))
}
pub fn restore(raw: &str) -> Result<(Settings, SecretKey), String> {
    let bytes = B64
        .decode(
            raw.trim()
                .strip_prefix("FD-RECOVER-")
                .ok_or("invalid recovery code")?,
        )
        .map_err(|_| "invalid recovery code")?;
    let data: Backup = serde_json::from_slice(&bytes).map_err(|_| "invalid recovery code")?;
    Ok((
        data.settings,
        SecretKey::from_bytes(&exact_key(&data.recovery)?),
    ))
}
pub fn recover(
    key: &SecretKey,
    endpoint: PublicKey,
    meta: &[u8; 32],
    p: &Profile,
) -> Result<Change, String> {
    Ok(Change::Recover {
        member: Member {
            identity: key.public(),
            endpoint,
            grant: String::new(),
            profile_ciphertext: encrypted(meta, p)?,
        },
    })
}
