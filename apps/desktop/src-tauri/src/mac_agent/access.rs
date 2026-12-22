//! Computers the user lets AI apps on this Mac use. Saved once, valid until the
//! user turns them off or removes the computer.
use super::*;
use std::collections::BTreeSet;
use std::path::Path;

const FILE: &str = "agent-access.json";
type Set = BTreeSet<String>;

fn path() -> PathBuf {
    workspace_config_path().with_file_name(FILE)
}

fn load(path: &Path) -> Set {
    // An unreadable file grants nothing.
    fs::read(path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

fn store(path: &Path, set: &Set) -> Result<(), String> {
    let fail = |e: io::Error| format!("无法保存 AI 授权: {e}");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, serde_json::to_vec(set).map_err(|e| e.to_string())?).map_err(fail)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(fail)?;
    fs::rename(&tmp, path).map_err(fail)
}

fn change(path: &Path, endpoint: &str, allow: bool) -> Result<(), String> {
    static WRITE: Mutex<()> = Mutex::new(());
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let id = endpoint.trim().to_ascii_lowercase();
    if id.is_empty() {
        return Err("这台设备没有可用的身份".into());
    }
    let mut set = load(path);
    if if allow { set.insert(id) } else { set.remove(&id) } {
        store(path, &set)?;
    }
    Ok(())
}

/// The file is the only record, so turning a computer off takes effect with the next request.
pub(crate) fn list() -> Vec<String> {
    load(&path()).into_iter().collect()
}

pub(crate) fn allowed(endpoint: &str) -> bool {
    load(&path()).contains(&endpoint.trim().to_ascii_lowercase())
}

pub(crate) fn set(endpoint: &str, allow: bool) -> Result<(), String> {
    change(&path(), endpoint, allow)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn access_is_saved_until_removed() {
        let dir = std::env::temp_dir().join(generate_hex_secret(12));
        let file = dir.join(FILE);
        assert!(load(&file).is_empty());
        change(&file, " ABC ", true).unwrap();
        change(&file, "def", true).unwrap();
        assert!(load(&file).contains("abc"));
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        change(&file, "abc", false).unwrap();
        assert_eq!(load(&file).into_iter().collect::<Vec<_>>(), ["def"]);
        assert!(change(&file, " ", true).is_err());
        fs::write(&file, b"broken").unwrap();
        assert!(load(&file).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
