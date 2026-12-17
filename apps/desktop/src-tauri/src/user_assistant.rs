use super::AppState;
use fastdesk_p2p::user_assistant::{codex_bin, Enrollment};
use serde_json::{json, Value};

async fn namespace(state: &AppState) -> Result<String, String> {
    let cfg = state
        .workspace_cfg
        .lock()
        .map_err(|_| "Workspace unavailable")?
        .clone();
    fastdesk_p2p::crypto::workspace_keys(&cfg.passphrase, cfg.kdf_version)
        .await
        .map(|keys| keys.namespace_id.clone())
        .map_err(|_| "Workspace unavailable".to_string())
}

#[tauri::command]
pub(super) async fn get_user_assistant(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    let Some(root) = fastdesk_p2p::windows_active_user_assistant_dir() else {
        return Ok(json!({"available":false}));
    };
    let grant = Enrollment::read(&root, &namespace(&state).await?);
    let (peer, mode, review) = grant
        .map(|e| (e.peer, e.mode, e.review))
        .unwrap_or_else(|| (String::new(), "off".into(), "task".into()));
    Ok(
        json!({"available":true,"codex_available":codex_bin().is_some(),"peer":peer,"mode":mode,"review":review}),
    )
}

#[tauri::command]
pub(super) async fn set_user_assistant(
    state: tauri::State<'_, AppState>,
    peer: String,
    mode: String,
    review: String,
) -> Result<Value, String> {
    let root =
        fastdesk_p2p::windows_active_user_assistant_dir().ok_or("User assistant unavailable")?;
    if mode == "off" {
        Enrollment::disable(&root).map_err(|_| "Could not disable assistant")?;
    } else {
        if mode == "codex" && codex_bin().is_none() {
            return Err("Codex CLI unavailable".into());
        }
        let grant = Enrollment::new(namespace(&state).await?, peer, mode, review)
            .ok_or("Invalid phone ID or assistant settings")?;
        grant
            .save(&root)
            .map_err(|_| "Could not save assistant settings")?;
    }
    get_user_assistant(state).await
}
