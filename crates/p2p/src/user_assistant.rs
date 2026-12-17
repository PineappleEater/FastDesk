//! Local-only enrollment shared by the interactive host and its settings UI.
//! It is never serialized into a workspace, QR code or network message.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enrollment {
    namespace: String,
    revision: String,
    pub peer: String,
    pub mode: String,
    pub review: String,
}

fn valid_codex_exe(path: PathBuf) -> Option<PathBuf> {
    (path.is_absolute()
        && path.is_file()
        && path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("codex.exe")))
    .then_some(path)
}

#[cfg(target_os = "windows")]
fn read_codex_marker(file: &Path) -> Option<PathBuf> {
    let f = File::open(file).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 {
        return None;
    }
    let mut raw = String::new();
    f.take(1025).read_to_string(&mut raw).ok()?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    valid_codex_exe(PathBuf::from(trimmed))
}

pub fn codex_bin() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("FASTDESK_CODEX_BIN") {
        return valid_codex_exe(PathBuf::from(env_path));
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(dir) = crate::windows_active_user_assistant_dir() {
            if let Some(bin) = read_codex_marker(&dir.join("codex-path.txt")) {
                return Some(bin);
            }
        }
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        if let Some(bin) =
            read_codex_marker(&PathBuf::from(&pd).join("FastDesk").join("codex-path.txt"))
        {
            return Some(bin);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                if let Some(bin) = read_codex_marker(&dir.join("codex-path.txt")) {
                    return Some(bin);
                }
            }
        }
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
        let win_apps = PathBuf::from(pf).join("WindowsApps");
        if let Ok(entries) = fs::read_dir(win_apps) {
            let mut candidates: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name();
                    let s = name.to_string_lossy();
                    (s.starts_with("OpenAI.Codex_") && s.ends_with("__2p2nqsd0c76g0"))
                        .then(|| e.path().join("app").join("resources").join("codex.exe"))
                })
                .filter_map(valid_codex_exe)
                .collect();
            candidates.sort();
            if let Some(latest) = candidates.pop() {
                return Some(latest);
            }
        }
    }
    None
}

impl Enrollment {
    pub fn new(namespace: String, peer: String, mode: String, review: String) -> Option<Self> {
        let value = Self {
            namespace,
            peer: peer.trim().to_ascii_lowercase(),
            mode,
            review,
            revision: crate::crypto::generate_hex_secret(16),
        };
        value.valid().then_some(value)
    }

    fn valid(&self) -> bool {
        !self.namespace.is_empty()
            && self.revision.len() == 32
            && self.revision.bytes().all(|c| c.is_ascii_hexdigit())
            && self.peer.len() == 64
            && self.peer.parse::<iroh::EndpointId>().is_ok()
            && matches!(self.mode.as_str(), "mcp" | "codex")
            && matches!(self.review.as_str(), "task" | "step")
    }

    pub fn read(root: &Path, namespace: &str) -> Option<Self> {
        let file = File::open(root.join("assistant.json")).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > 2048 {
            return None;
        }
        let value: Self = serde_json::from_reader(file.take(2049)).ok()?;
        (value.valid() && value.namespace == namespace).then_some(value)
    }

    pub fn current(&self, root: &Path) -> bool {
        Self::read(root, &self.namespace).as_ref() == Some(self)
    }

    pub fn save(&self, root: &Path) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        fs::create_dir_all(root)?;
        let tmp = root.join(format!("assistant-{}.tmp", self.revision));
        let mut out = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            out.write_all(&serde_json::to_vec(self)?)?;
            out.sync_all()?;
            drop(out);
            fs::rename(&tmp, root.join("assistant.json"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    pub fn disable(root: &Path) -> io::Result<()> {
        match fs::remove_file(root.join("assistant.json")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_grant_never_revives_an_old_session() {
        let root = std::env::temp_dir().join(crate::crypto::generate_hex_secret(16));
        let peer = iroh::SecretKey::from_bytes(&[37; 32]).public().to_string();
        let grant =
            || Enrollment::new("ws".into(), peer.clone(), "codex".into(), "task".into()).unwrap();
        let a = grant();
        assert!(!a.current(&root));
        a.save(&root).unwrap();
        assert!(a.current(&root));
        assert!(Enrollment::read(&root, "other").is_none());
        let b = grant();
        b.save(&root).unwrap();
        assert!(!a.current(&root) && b.current(&root));
        Enrollment::disable(&root).unwrap();
        assert!(!b.current(&root));
        fs::write(root.join("assistant.json"), [b' '; 2049]).unwrap();
        assert!(Enrollment::read(&root, "ws").is_none());
        Enrollment::disable(&root).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn invalid_grants_are_never_written() {
        let peer = iroh::SecretKey::from_bytes(&[37; 32]).public().to_string();
        for (id, mode, review) in [
            ("bad", "mcp", "task"),
            (&*peer, "other", "task"),
            (&*peer, "codex", "auto"),
        ] {
            assert!(Enrollment::new("ws".into(), id.into(), mode.into(), review.into()).is_none());
        }
    }
}
