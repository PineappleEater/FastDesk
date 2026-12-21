//! Durable opaque profiles and verified membership history. Disabled unless
//! an operator configures a persistent ledger. No temporary in-memory fallback.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use fastdesk_workspace_sync::admission::Request;
use fastdesk_workspace_sync::{Directory, Event};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path as FilePath,
    sync::Mutex,
};

use crate::{extract_invite, is_valid_hex_id, ServerState};

const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_LEDGER_BYTES: usize = 8 * 1024 * 1024;
const MAX_GROUPS: usize = 128;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    groups: BTreeMap<String, Vec<Event>>,
}

pub(crate) struct Store {
    path: std::path::PathBuf,
    ledger: Mutex<Ledger>,
    admissions: Mutex<BTreeMap<String, BTreeMap<String, Request>>>,
    _lock: File,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceGroupStore").finish_non_exhaustive()
    }
}

impl Store {
    pub(crate) fn open(path: &FilePath) -> Result<Self, String> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or("ledger requires a parent directory")?;
        if !path.is_absolute() {
            return Err("device group ledger path must be absolute".into());
        }
        fs::create_dir_all(parent).map_err(|_| "create device group ledger directory")?;
        if path
            .symlink_metadata()
            .is_ok_and(|m| !m.file_type().is_file())
        {
            return Err("device group ledger must be a regular file".into());
        }
        let mut lock_path = path.as_os_str().to_owned();
        lock_path.push(".lock");
        let lock_path = std::path::PathBuf::from(lock_path);
        if lock_path
            .symlink_metadata()
            .is_ok_and(|m| !m.file_type().is_file())
        {
            return Err("device group lock must be a regular file".into());
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(lock_path)
            .map_err(|_| "open device group lock")?;
        lock.try_lock()
            .map_err(|_| "device group ledger already in use")?;
        let ledger = if path.exists() {
            let mut bytes = Vec::new();
            File::open(path)
                .map_err(|_| "open device group ledger")?
                .take(MAX_LEDGER_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "read device group ledger")?;
            if bytes.len() > MAX_LEDGER_BYTES {
                return Err("device group ledger too large".into());
            }
            let ledger: Ledger =
                serde_json::from_slice(&bytes).map_err(|_| "invalid device group ledger")?;
            if ledger.groups.len() > MAX_GROUPS {
                return Err("too many device groups".into());
            }
            for (id, events) in &ledger.groups {
                check_history_size(events)?;
                Directory::verify(id, events, None)
                    .map_err(|_| "invalid saved device group history")?;
            }
            ledger
        } else {
            Ledger::default()
        };
        Ok(Self {
            path: path.to_path_buf(),
            ledger: Mutex::new(ledger),
            admissions: Mutex::new(BTreeMap::new()),
            _lock: lock,
        })
    }

    fn read(&self, id: &str) -> Result<Option<Vec<Event>>, String> {
        let data = self
            .ledger
            .lock()
            .map_err(|_| "device group store unavailable")?;
        Ok(data.groups.get(id).cloned())
    }

    fn append(&self, id: &str, event: Event) -> Result<(), (StatusCode, &'static str)> {
        let mut data = self
            .ledger
            .lock()
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "store_unavailable"))?;
        let mut history = data.groups.get(id).cloned().unwrap_or_default();
        if let Some(prior) = event
            .sequence
            .checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| history.get(i))
        {
            return if prior.id().ok() == event.id().ok() {
                Ok(())
            } else {
                Err((StatusCode::CONFLICT, "membership_head_changed"))
            };
        }
        if history.is_empty() && data.groups.len() >= MAX_GROUPS {
            return Err((StatusCode::TOO_MANY_REQUESTS, "group_capacity_reached"));
        }
        let creating = history.is_empty();
        if !creating {
            let mut state = Directory::verify(id, &history, None)
                .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "saved_history_invalid"))?;
            state
                .apply(&event)
                .map_err(|_| (StatusCode::CONFLICT, "event_not_authorized_or_stale"))?;
        }
        history.push(event);
        if creating {
            Directory::verify(id, &history, None)
                .map_err(|_| (StatusCode::BAD_REQUEST, "invalid_group_root"))?;
        }
        check_history_size(&history)
            .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "group_history_full"))?;
        // Keep the accepted map unchanged until the replacement is durably written.
        let mut groups = data.groups.clone();
        groups.insert(id.to_string(), history);
        let proposed = Ledger { groups };
        let bytes = serde_json::to_vec(&proposed)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "encode_ledger"))?;
        if bytes.len() > MAX_LEDGER_BYTES {
            return Err((StatusCode::TOO_MANY_REQUESTS, "ledger_full"));
        }
        let parent = self.path.parent().unwrap();
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "prepare_ledger"))?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "write_ledger"))?;
        temp.persist(&self.path)
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "commit_ledger"))?;
        *data = proposed;
        #[cfg(unix)]
        File::open(parent)
            .and_then(|folder| folder.sync_all())
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "sync_ledger_directory"))?;
        Ok(())
    }
}

fn check_history_size(history: &[Event]) -> Result<(), String> {
    let encoded = serde_json::to_vec(history).map_err(|_| "encode history")?;
    if encoded.len() > MAX_HISTORY_BYTES {
        return Err("group history too large".into());
    }
    Ok(())
}

pub(crate) fn router() -> Router<ServerState> {
    Router::new()
        .route("/v2/device-groups/{id}", get(read).post(append))
        .route(
            "/v2/device-groups/{id}/requests",
            get(pending).post(request_admission),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
}

async fn request_admission(
    State(state): State<ServerState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<Request>,
) -> (StatusCode, Json<Value>) {
    if !allowed(&state, &headers, &id) || request.group_id != id {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"group_not_available"})),
        );
    }
    let Some(store) = state.device_groups else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"device_sync_not_configured"})),
        );
    };
    let result = tokio::task::spawn_blocking(move || {
        let now = crate::now_unix_secs();
        let member = request
            .validate(now)
            .map_err(|_| "invalid_or_expired_request")?;
        if !member.grant.is_empty() || member.profile_ciphertext.len() > 2048 {
            return Err("invalid_request".to_string());
        }
        let author = member.identity.to_string();
        let history = store.read(&id)?.ok_or("group_not_found")?;
        let directory = Directory::verify(&id, &history, None)?;
        if directory.members.contains_key(&member.identity) {
            return Ok(());
        }
        let mut groups = store.admissions.lock().map_err(|_| "store_unavailable")?;
        for queue in groups.values_mut() {
            queue.retain(|_, r| r.expires_at > now);
        }
        if groups.values().map(BTreeMap::len).sum::<usize>() >= 256 {
            return Err("queue_full".to_string());
        }
        let pending = groups.entry(id).or_default();
        if pending.len() >= 32 && !pending.contains_key(&author) {
            return Err("too_many_pending_requests".to_string());
        }
        pending.insert(author, request);
        Ok::<_, String>(())
    })
    .await;
    match result {
        Ok(Ok(())) => (StatusCode::OK, Json(json!({"ok":true}))),
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"admission_request_unavailable"})),
        ),
    }
}

async fn pending(
    State(state): State<ServerState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if !allowed(&state, &headers, &id) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"group_not_available"})),
        );
    }
    let Some(store) = state.device_groups else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"device_sync_not_configured"})),
        );
    };
    let result = tokio::task::spawn_blocking(move || {
        let now = crate::now_unix_secs();
        let history = store.read(&id)?.ok_or("group_not_found")?;
        let directory = Directory::verify(&id, &history, None)?;
        let mut groups = store.admissions.lock().map_err(|_| "store_unavailable")?;
        let pending = groups.entry(id).or_default();
        pending.retain(|_, r| {
            r.expires_at > now
                && !directory.members.contains_key(&r.proof.author)
                && r.proof
                    .id()
                    .is_ok_and(|id| !directory.rejected.contains(&id))
        });
        Ok::<_, String>(pending.values().cloned().collect::<Vec<_>>())
    })
    .await;
    match result {
        Ok(Ok(requests)) => (StatusCode::OK, Json(json!(requests))),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"admission_requests_unavailable"})),
        ),
    }
}

fn allowed(state: &ServerState, headers: &HeaderMap, id: &str) -> bool {
    is_valid_hex_id(id) && state.is_invite_allowed(extract_invite(headers).as_deref())
}

async fn read(
    State(state): State<ServerState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    if !allowed(&state, &headers, &id) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"group_not_available"})),
        );
    }
    let Some(store) = state.device_groups else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"device_sync_not_configured"})),
        );
    };
    match tokio::task::spawn_blocking(move || store.read(&id)).await {
        Ok(Ok(Some(events))) => (StatusCode::OK, Json(json!({"events":events}))),
        Ok(Ok(None)) => (
            StatusCode::NOT_FOUND,
            Json(json!({"error":"group_not_found"})),
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"store_unavailable"})),
        ),
    }
}

async fn append(
    State(state): State<ServerState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(event): Json<Event>,
) -> (StatusCode, Json<Value>) {
    if !allowed(&state, &headers, &id) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"group_not_available"})),
        );
    }
    let Some(store) = state.device_groups else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"device_sync_not_configured"})),
        );
    };
    match tokio::task::spawn_blocking(move || store.append(&id, event)).await {
        Ok(Ok(())) => (StatusCode::OK, Json(json!({"ok":true}))),
        Ok(Err((code, error))) => (code, Json(json!({"error":error}))),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"store_unavailable"})),
        ),
    }
}

#[cfg(test)]
mod tests;
