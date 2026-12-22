//! Persistent shared PTY terminal manager for FastDesk Sidecar.
//!
//! Supports up to 16 concurrent persistent shells (macOS/Unix PTY: `zsh`/`bash`;
//! Windows ConPTY: `powershell`/`cmd`/`wsl2`) with a 256 KiB ring buffer, monotonic
//! byte offset cursor, multi-client WebSocket streaming, and incremental HTTP polling.

use axum::extract::ws::{Message, WebSocket};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, watch};

pub const MAX_TERMINAL_SESSIONS: usize = 16;
pub const RING_BUFFER_CAPACITY: usize = 256 * 1024;
pub const BROADCAST_CAPACITY: usize = 256;
pub const DEAD_SESSION_RETENTION_MS: u64 = 15 * 60 * 1000;
pub const DEFAULT_COLS: u16 = 120;
pub const DEFAULT_ROWS: u16 = 32;
pub const MIN_COLS: u16 = 20;
pub const MAX_COLS: u16 = 400;
pub const MIN_ROWS: u16 = 5;
pub const MAX_ROWS: u16 = 200;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn clamp_cols(cols: u16) -> u16 {
    cols.clamp(MIN_COLS, MAX_COLS)
}

pub fn clamp_rows(rows: u16) -> u16 {
    rows.clamp(MIN_ROWS, MAX_ROWS)
}

pub fn host_os_name() -> &'static str {
    std::env::consts::OS
}

pub fn default_shell_name() -> String {
    #[cfg(target_os = "windows")]
    {
        "powershell".to_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(sh) = std::env::var("SHELL") {
            let lower = sh.trim().to_ascii_lowercase();
            if lower.ends_with("/zsh") || lower == "zsh" {
                return "zsh".to_string();
            }
            if lower.ends_with("/bash") || lower == "bash" {
                return "bash".to_string();
            }
        }
        if Path::new("/bin/zsh").exists() {
            "zsh".to_string()
        } else {
            "bash".to_string()
        }
    }
}

pub fn available_shells() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let mut shells = vec!["powershell".to_string(), "cmd".to_string()];
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let wsl_sys = PathBuf::from(&sys_root).join("System32").join("wsl.exe");
        let wsl_in_path = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).any(|p| p.join("wsl.exe").is_file()))
            .unwrap_or(false);
        if wsl_sys.is_file() || wsl_in_path {
            shells.push("wsl2".to_string());
        }
        shells
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut shells = Vec::new();
        if Path::new("/bin/zsh").exists() || Path::new("/usr/bin/zsh").exists() {
            shells.push("zsh".to_string());
        }
        if Path::new("/bin/bash").exists() || Path::new("/usr/bin/bash").exists() {
            shells.push("bash".to_string());
        }
        if shells.is_empty() {
            shells.push("sh".to_string());
        }
        shells
    }
}

/// Resolve a requested shell name (`auto`, `powershell`, `cmd`, `wsl2`, `zsh`, `bash`)
/// into `(canonical_name, executable, args)`.
fn resolve_shell(requested: Option<&str>) -> Result<(String, String, Vec<String>), String> {
    let raw = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("auto")
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        match raw.as_str() {
            "auto" | "powershell" | "pwsh" => {
                Ok(("powershell".into(), "powershell.exe".into(), vec!["-NoLogo".into()]))
            }
            "cmd" => Ok(("cmd".into(), "cmd.exe".into(), Vec::new())),
            "wsl2" | "wsl" => Ok(("wsl2".into(), "wsl.exe".into(), Vec::new())),
            other => Err(format!(
                "unsupported Windows shell '{other}' (expected: auto, powershell, cmd, wsl2)"
            )),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        match raw.as_str() {
            "auto" => {
                if let Ok(sh) = std::env::var("SHELL") {
                    let trimmed = sh.trim();
                    if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                        let name = Path::new(trimmed)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("zsh")
                            .to_string();
                        return Ok((name, trimmed.to_string(), Vec::new()));
                    }
                }
                if Path::new("/bin/zsh").exists() {
                    Ok(("zsh".into(), "/bin/zsh".into(), Vec::new()))
                } else if Path::new("/bin/bash").exists() {
                    Ok(("bash".into(), "/bin/bash".into(), Vec::new()))
                } else {
                    Ok(("sh".into(), "/bin/sh".into(), Vec::new()))
                }
            }
            "zsh" => {
                let exe = if Path::new("/bin/zsh").exists() {
                    "/bin/zsh"
                } else if Path::new("/usr/bin/zsh").exists() {
                    "/usr/bin/zsh"
                } else {
                    "zsh"
                };
                Ok(("zsh".into(), exe.into(), Vec::new()))
            }
            "bash" => {
                let exe = if Path::new("/bin/bash").exists() {
                    "/bin/bash"
                } else if Path::new("/usr/bin/bash").exists() {
                    "/usr/bin/bash"
                } else {
                    "bash"
                };
                Ok(("bash".into(), exe.into(), Vec::new()))
            }
            "sh" => Ok(("sh".into(), "/bin/sh".into(), Vec::new())),
            other => Err(format!(
                "unsupported Unix shell '{other}' (expected: auto, zsh, bash)"
            )),
        }
    }
}

pub fn resolve_terminal_cwd(requested: Option<&str>, default_home: &Path) -> Result<PathBuf, String> {
    let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(default_home.to_path_buf());
    };
    let candidate = if raw == "~" || raw == "::home" {
        default_home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        default_home.join(rest)
    } else if raw == "::desktop" {
        let d = default_home.join("Desktop");
        if d.is_dir() {
            d
        } else {
            default_home.to_path_buf()
        }
    } else if raw == "::downloads" {
        let d = default_home.join("Downloads");
        if d.is_dir() {
            d
        } else {
            default_home.to_path_buf()
        }
    } else if raw == "::documents" {
        let d = default_home.join("Documents");
        if d.is_dir() {
            d
        } else {
            default_home.to_path_buf()
        }
    } else {
        PathBuf::from(raw)
    };
    if !candidate.is_dir() {
        return Err(format!("cwd is not an existing directory: {}", candidate.display()));
    }
    Ok(candidate)
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateTerminalReq {
    #[serde(default)]
    pub shell: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub cols: Option<u16>,
    #[serde(default)]
    pub rows: Option<u16>,
}

#[derive(Debug, Deserialize)]
pub struct TerminalInputReq {
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub data_b64: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TerminalResizeReq {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalSessionInfo {
    pub id: String,
    pub title: String,
    pub shell: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub alive: bool,
    pub exit_code: Option<i32>,
    pub created_at_ms: u64,
    pub last_activity_ms: u64,
    pub attached_clients: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalOutputPage {
    pub ok: bool,
    pub data_b64: String,
    pub next_offset: u64,
    pub truncated: bool,
    pub alive: bool,
    pub exit_code: Option<i32>,
    pub cols: u16,
    pub rows: u16,
}

struct RingBuffer {
    buf: VecDeque<u8>,
    capacity: usize,
    total_bytes: u64,
}

impl RingBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(capacity.min(16 * 1024)),
            capacity,
            total_bytes: 0,
        }
    }

    fn push(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        self.total_bytes = self.total_bytes.saturating_add(chunk.len() as u64);
        if chunk.len() >= self.capacity {
            self.buf.clear();
            let tail = &chunk[chunk.len() - self.capacity..];
            self.buf.extend(tail);
            return;
        }
        let overflow = (self.buf.len() + chunk.len()).saturating_sub(self.capacity);
        if overflow > 0 {
            self.buf.drain(..overflow);
        }
        self.buf.extend(chunk);
    }

    fn snapshot(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.buf.len());
        let (a, b) = self.buf.as_slices();
        out.extend_from_slice(a);
        out.extend_from_slice(b);
        out
    }

    /// Read bytes starting at monotonic cursor `offset`.
    /// Returns `(bytes, next_offset, truncated)`.
    fn read_from(&self, offset: u64) -> (Vec<u8>, u64, bool) {
        let start_offset = self.total_bytes.saturating_sub(self.buf.len() as u64);
        if offset >= self.total_bytes {
            return (Vec::new(), self.total_bytes, false);
        }
        if offset < start_offset {
            return (self.snapshot(), self.total_bytes, true);
        }
        let skip = (offset - start_offset) as usize;
        let len = self.buf.len().saturating_sub(skip);
        let mut out = Vec::with_capacity(len);
        let (a, b) = self.buf.as_slices();
        if skip < a.len() {
            out.extend_from_slice(&a[skip..]);
            out.extend_from_slice(b);
        } else {
            let b_skip = skip - a.len();
            if b_skip < b.len() {
                out.extend_from_slice(&b[b_skip..]);
            }
        }
        (out, self.total_bytes, false)
    }
}

trait PtyResizer: Send {
    fn resize_pty(&self, cols: u16, rows: u16) -> Result<(), String>;
}

struct PortablePtyResizer(Box<dyn MasterPty + Send>);

impl PtyResizer for PortablePtyResizer {
    fn resize_pty(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.0
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("resize PTY failed: {e}"))
    }
}

trait PtyChildKiller: Send {
    fn kill_child(&mut self);
}

struct PortableChildKiller(Box<dyn ChildKiller + Send + Sync>);

impl PtyChildKiller for PortableChildKiller {
    fn kill_child(&mut self) {
        let _ = self.0.kill();
    }
}

trait PtyChildWaiter: Send {
    fn wait_exit(&mut self) -> Option<i32>;
}

struct PortableChildWaiter(Box<dyn portable_pty::Child + Send + Sync>);

impl PtyChildWaiter for PortableChildWaiter {
    fn wait_exit(&mut self) -> Option<i32> {
        self.0.wait().ok().map(|st| st.exit_code() as i32)
    }
}

/// Strip ANSI Device Status Report cursor-position queries (`ESC[6n` / `ESC[?6n`)
/// emitted by Windows ConPTY on startup so headless / mobile / pre-attach sessions
/// never stall waiting for an xterm.js cursor report.
fn strip_dsr_cursor_queries(input: &[u8]) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0usize;
    let mut count = 0usize;
    while i < input.len() {
        if input[i] == 0x1b && i + 3 < input.len() && input[i + 1] == b'[' {
            if input[i + 2] == b'6' && input[i + 3] == b'n' {
                count += 1;
                i += 4;
                continue;
            }
            if i + 4 < input.len()
                && input[i + 2] == b'?'
                && input[i + 3] == b'6'
                && input[i + 4] == b'n'
            {
                count += 1;
                i += 5;
                continue;
            }
        }
        out.push(input[i]);
        i += 1;
    }
    (out, count)
}

#[cfg(target_os = "windows")]
mod win_user_conpty {
    use super::{PtyChildKiller, PtyChildWaiter, PtyResizer};
    use std::ffi::{c_void, OsStr};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::sync::{Arc, Mutex};

    type Handle = *mut c_void;
    type Hpcon = *mut c_void;

    const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
    const INFINITE: u32 = 0xFFFF_FFFF;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Coord {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        lp_reserved: *mut u16,
        lp_desktop: *mut u16,
        lp_title: *mut u16,
        dw_x: u32,
        dw_y: u32,
        dw_x_size: u32,
        dw_y_size: u32,
        dw_x_count_chars: u32,
        dw_y_count_chars: u32,
        dw_fill_attribute: u32,
        dw_flags: u32,
        w_show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        h_std_input: Handle,
        h_std_output: Handle,
        h_std_error: Handle,
    }

    #[repr(C)]
    struct StartupInfoExW {
        startup_info: StartupInfoW,
        lp_attribute_list: *mut c_void,
    }

    #[repr(C)]
    struct ProcessInformation {
        h_process: Handle,
        h_thread: Handle,
        dw_process_id: u32,
        dw_thread_id: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn WTSGetActiveConsoleSessionId() -> u32;
        fn CreatePipe(
            h_read: *mut Handle,
            h_write: *mut Handle,
            lp_sec: *const c_void,
            n_size: u32,
        ) -> i32;
        fn CreatePseudoConsole(
            size: Coord,
            h_input: Handle,
            h_output: Handle,
            dw_flags: u32,
            ph_pc: *mut Hpcon,
        ) -> i32;
        fn ResizePseudoConsole(hpc: Hpcon, size: Coord) -> i32;
        fn ClosePseudoConsole(hpc: Hpcon);
        fn InitializeProcThreadAttributeList(
            lp_list: *mut c_void,
            dw_attr_count: u32,
            dw_flags: u32,
            lp_size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            lp_list: *mut c_void,
            dw_flags: u32,
            attribute: usize,
            lp_value: *const c_void,
            cb_size: usize,
            lp_prev: *mut c_void,
            lp_ret_size: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(lp_list: *mut c_void);
        fn CloseHandle(h: Handle) -> i32;
        fn TerminateProcess(h_process: Handle, u_exit_code: u32) -> i32;
        fn WaitForSingleObject(h_handle: Handle, dw_ms: u32) -> u32;
        fn GetExitCodeProcess(h_process: Handle, lp_exit_code: *mut u32) -> i32;
        fn GetLastError() -> u32;
    }

    #[link(name = "wtsapi32")]
    extern "system" {
        fn WTSQueryUserToken(session_id: u32, ph_token: *mut Handle) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CreateProcessAsUserW(
            h_token: Handle,
            lp_app_name: *const u16,
            lp_command_line: *mut u16,
            lp_proc_attr: *const c_void,
            lp_thread_attr: *const c_void,
            b_inherit_handles: i32,
            dw_creation_flags: u32,
            lp_environment: *const c_void,
            lp_current_dir: *const u16,
            lp_startup_info: *mut StartupInfoW,
            lp_process_info: *mut ProcessInformation,
        ) -> i32;
    }

    #[link(name = "userenv")]
    extern "system" {
        fn CreateEnvironmentBlock(
            lp_environment: *mut *mut c_void,
            h_token: Handle,
            b_inherit: i32,
        ) -> i32;
        fn DestroyEnvironmentBlock(lp_environment: *mut c_void) -> i32;
    }

    fn to_wide_nul(s: &OsStr) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_wide().collect();
        v.push(0);
        v
    }

    fn quote_arg(a: &str) -> String {
        if a.is_empty() || a.contains([' ', '\t', '"']) {
            format!("\"{}\"", a.replace('"', "\\\""))
        } else {
            a.to_string()
        }
    }

    fn build_merged_env_utf16(raw_env: *const u16) -> Vec<u16> {
        let mut entries: Vec<String> = Vec::new();
        if !raw_env.is_null() {
            let mut offset = 0usize;
            loop {
                let mut len = 0usize;
                while unsafe { *raw_env.add(offset + len) } != 0 {
                    len += 1;
                }
                if len == 0 {
                    break;
                }
                let slice = unsafe { std::slice::from_raw_parts(raw_env.add(offset), len) };
                let s = String::from_utf16_lossy(slice);
                let upper = s.to_ascii_uppercase();
                if !upper.starts_with("TERM=")
                    && !upper.starts_with("COLORTERM=")
                    && !upper.starts_with("LANG=")
                {
                    entries.push(s);
                }
                offset += len + 1;
            }
        }
        entries.push("TERM=xterm-256color".into());
        entries.push("COLORTERM=truecolor".into());
        entries.push("LANG=en_US.UTF-8".into());
        let mut out: Vec<u16> = Vec::new();
        for e in entries {
            out.extend(e.encode_utf16());
            out.push(0);
        }
        out.push(0);
        out
    }

    struct WinConPtyHandle(Hpcon);
    unsafe impl Send for WinConPtyHandle {}
    impl Drop for WinConPtyHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { ClosePseudoConsole(self.0) };
                self.0 = null_mut();
            }
        }
    }

    impl PtyResizer for WinConPtyHandle {
        fn resize_pty(&self, cols: u16, rows: u16) -> Result<(), String> {
            let hr = unsafe {
                ResizePseudoConsole(
                    self.0,
                    Coord {
                        x: cols as i16,
                        y: rows as i16,
                    },
                )
            };
            if hr < 0 {
                Err(format!("ResizePseudoConsole failed: HRESULT 0x{:08x}", hr as u32))
            } else {
                Ok(())
            }
        }
    }

    struct SharedProcHandle(Mutex<Handle>);
    unsafe impl Send for SharedProcHandle {}
    unsafe impl Sync for SharedProcHandle {}
    impl Drop for SharedProcHandle {
        fn drop(&mut self) {
            if let Ok(mut g) = self.0.lock() {
                if !g.is_null() && *g != INVALID_HANDLE_VALUE {
                    unsafe { CloseHandle(*g) };
                    *g = null_mut();
                }
            }
        }
    }

    struct WinProcKiller(Arc<SharedProcHandle>);
    impl PtyChildKiller for WinProcKiller {
        fn kill_child(&mut self) {
            if let Ok(g) = self.0 .0.lock() {
                if !g.is_null() && *g != INVALID_HANDLE_VALUE {
                    unsafe {
                        let _ = TerminateProcess(*g, 1);
                    }
                }
            }
        }
    }

    struct WinProcWaiter(Arc<SharedProcHandle>);
    impl PtyChildWaiter for WinProcWaiter {
        fn wait_exit(&mut self) -> Option<i32> {
            let h = {
                let g = self.0 .0.lock().ok()?;
                if g.is_null() || *g == INVALID_HANDLE_VALUE {
                    return None;
                }
                *g
            };
            unsafe {
                let _ = WaitForSingleObject(h, INFINITE);
                let mut code: u32 = 0;
                if GetExitCodeProcess(h, &mut code) != 0 {
                    Some(code as i32)
                } else {
                    None
                }
            }
        }
    }

    pub type SpawnedPty = (
        Box<dyn Read + Send>,
        Box<dyn Write + Send>,
        Box<dyn PtyResizer>,
        Box<dyn PtyChildKiller>,
        Box<dyn PtyChildWaiter>,
    );

    /// When running as LocalSystem (`FastDeskService`), spawn the ConPTY shell under the
    /// active interactive desktop user's token so `wsl2`, `git`, `cargo`, `PATH`, and
    /// `USERPROFILE` match the real logged-in user instead of `NT AUTHORITY\SYSTEM`.
    /// Returns `Ok(None)` when not running as SYSTEM or no interactive user is logged in.
    pub fn try_spawn_as_active_user(
        program: &str,
        args: &[String],
        cwd: &Path,
        cols: u16,
        rows: u16,
    ) -> Result<Option<SpawnedPty>, String> {
        let session_id = unsafe { WTSGetActiveConsoleSessionId() };
        if session_id == 0xFFFF_FFFF {
            return Ok(None);
        }
        let mut user_token: Handle = null_mut();
        if unsafe { WTSQueryUserToken(session_id, &mut user_token) } == 0 || user_token.is_null() {
            // Normal non-SYSTEM process gets ERROR_PRIVILEGE_NOT_HELD -> fall back to portable-pty.
            return Ok(None);
        }

        let res = spawn_with_token(user_token, program, args, cwd, cols, rows);
        unsafe { CloseHandle(user_token) };
        match res {
            Ok(s) => Ok(Some(s)),
            Err(e) => {
                eprintln!("[terminal] CreateProcessAsUserW ConPTY fallback ({e})");
                Ok(None)
            }
        }
    }

    fn spawn_with_token(
        user_token: Handle,
        program: &str,
        args: &[String],
        cwd: &Path,
        cols: u16,
        rows: u16,
    ) -> Result<SpawnedPty, String> {
        let (mut pty_in_r, mut pty_in_w) = (null_mut(), null_mut());
        let (mut pty_out_r, mut pty_out_w) = (null_mut(), null_mut());
        if unsafe { CreatePipe(&mut pty_in_r, &mut pty_in_w, null(), 0) } == 0 {
            return Err(format!("CreatePipe(in) failed: {}", unsafe { GetLastError() }));
        }
        if unsafe { CreatePipe(&mut pty_out_r, &mut pty_out_w, null(), 0) } == 0 {
            unsafe {
                CloseHandle(pty_in_r);
                CloseHandle(pty_in_w);
            }
            return Err(format!("CreatePipe(out) failed: {}", unsafe { GetLastError() }));
        }

        let mut hpc: Hpcon = null_mut();
        let hr = unsafe {
            CreatePseudoConsole(
                Coord {
                    x: cols as i16,
                    y: rows as i16,
                },
                pty_in_r,
                pty_out_w,
                0,
                &mut hpc,
            )
        };
        // ConPTY duplicated the slave ends; close our copies immediately so EOF works cleanly.
        unsafe {
            CloseHandle(pty_in_r);
            CloseHandle(pty_out_w);
        }
        if hr < 0 || hpc.is_null() {
            unsafe {
                CloseHandle(pty_in_w);
                CloseHandle(pty_out_r);
            }
            return Err(format!("CreatePseudoConsole failed: HRESULT 0x{:08x}", hr as u32));
        }

        let mut attr_size: usize = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut attr_size);
        }
        let mut attr_buf = vec![0u8; attr_size.max(64)];
        if unsafe {
            InitializeProcThreadAttributeList(
                attr_buf.as_mut_ptr() as *mut c_void,
                1,
                0,
                &mut attr_size,
            )
        } == 0
        {
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_w);
                CloseHandle(pty_out_r);
            }
            return Err("InitializeProcThreadAttributeList failed".into());
        }

        if unsafe {
            UpdateProcThreadAttribute(
                attr_buf.as_mut_ptr() as *mut c_void,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                hpc,
                std::mem::size_of::<Hpcon>(),
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            unsafe {
                DeleteProcThreadAttributeList(attr_buf.as_mut_ptr() as *mut c_void);
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_w);
                CloseHandle(pty_out_r);
            }
            return Err("UpdateProcThreadAttribute failed".into());
        }

        let mut raw_env: *mut c_void = null_mut();
        let env_ok = unsafe { CreateEnvironmentBlock(&mut raw_env, user_token, 0) } != 0;
        let merged_env = build_merged_env_utf16(if env_ok {
            raw_env as *const u16
        } else {
            null()
        });
        if env_ok && !raw_env.is_null() {
            unsafe { DestroyEnvironmentBlock(raw_env) };
        }

        let mut desktop_w = to_wide_nul(OsStr::new("winsta0\\default"));
        let mut cmd_str = quote_arg(program);
        for a in args {
            cmd_str.push(' ');
            cmd_str.push_str(&quote_arg(a));
        }
        let mut cmd_w = to_wide_nul(OsStr::new(&cmd_str));
        let cwd_w = to_wide_nul(cwd.as_os_str());

        let mut si_ex: StartupInfoExW = unsafe { std::mem::zeroed() };
        si_ex.startup_info.cb = std::mem::size_of::<StartupInfoExW>() as u32;
        si_ex.startup_info.lp_desktop = desktop_w.as_mut_ptr();
        si_ex.lp_attribute_list = attr_buf.as_mut_ptr() as *mut c_void;

        let mut pi: ProcessInformation = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            CreateProcessAsUserW(
                user_token,
                null(),
                cmd_w.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                merged_env.as_ptr() as *const c_void,
                cwd_w.as_ptr(),
                &mut si_ex.startup_info,
                &mut pi,
            )
        };
        unsafe {
            DeleteProcThreadAttributeList(attr_buf.as_mut_ptr() as *mut c_void);
        }
        if ok == 0 {
            let err = unsafe { GetLastError() };
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_w);
                CloseHandle(pty_out_r);
            }
            return Err(format!("CreateProcessAsUserW failed (win32 err={err})"));
        }

        if !pi.h_thread.is_null() {
            unsafe { CloseHandle(pi.h_thread) };
        }
        let reader: File = unsafe { File::from_raw_handle(pty_out_r) };
        let writer: File = unsafe { File::from_raw_handle(pty_in_w) };
        let shared_proc = Arc::new(SharedProcHandle(Mutex::new(pi.h_process)));
        Ok((
            Box::new(reader),
            Box::new(writer),
            Box::new(WinConPtyHandle(hpc)),
            Box::new(WinProcKiller(Arc::clone(&shared_proc))),
            Box::new(WinProcWaiter(shared_proc)),
        ))
    }
}

pub struct TerminalSession {
    pub id: String,
    pub title: String,
    pub shell: String,
    pub cwd: String,
    cols: AtomicU16,
    rows: AtomicU16,
    alive: AtomicBool,
    exit_code: Mutex<Option<i32>>,
    created_at_ms: u64,
    last_activity_ms: AtomicU64,
    attached_clients: AtomicUsize,
    ring: Mutex<RingBuffer>,
    broadcast_tx: broadcast::Sender<Vec<u8>>,
    exit_tx: watch::Sender<Option<Option<i32>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn PtyResizer>>>,
    killer: Mutex<Option<Box<dyn PtyChildKiller>>>,
    #[cfg(unix)]
    unix_pid: Mutex<Option<u32>>,
}

impl TerminalSession {
    pub fn info(&self) -> TerminalSessionInfo {
        let total_bytes = self
            .ring
            .lock()
            .map(|r| r.total_bytes)
            .unwrap_or(0);
        let exit_code = self
            .exit_code
            .lock()
            .ok()
            .and_then(|g| *g);
        TerminalSessionInfo {
            id: self.id.clone(),
            title: self.title.clone(),
            shell: self.shell.clone(),
            cwd: self.cwd.clone(),
            cols: self.cols.load(Ordering::Relaxed),
            rows: self.rows.load(Ordering::Relaxed),
            alive: self.alive.load(Ordering::Acquire),
            exit_code,
            created_at_ms: self.created_at_ms,
            last_activity_ms: self.last_activity_ms.load(Ordering::Relaxed),
            attached_clients: self.attached_clients.load(Ordering::Relaxed),
            total_bytes,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code.lock().ok().and_then(|g| *g)
    }

    pub fn attached_clients(&self) -> usize {
        self.attached_clients.load(Ordering::Relaxed)
    }

    pub fn write_input(&self, data: &[u8]) -> Result<usize, String> {
        if !self.is_alive() {
            return Err("terminal session has already exited".into());
        }
        if data.is_empty() {
            return Ok(0);
        }
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| "terminal writer lock poisoned".to_string())?;
        let writer = guard
            .as_mut()
            .ok_or_else(|| "terminal session input is closed".to_string())?;
        writer
            .write_all(data)
            .map_err(|e| format!("write to PTY failed: {e}"))?;
        let _ = writer.flush();
        self.last_activity_ms.store(now_ms(), Ordering::Relaxed);
        Ok(data.len())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(u16, u16), String> {
        let cols = clamp_cols(cols);
        let rows = clamp_rows(rows);
        if let Ok(guard) = self.master.lock() {
            if let Some(ref master) = *guard {
                master.resize_pty(cols, rows)?;
            }
        }
        self.cols.store(cols, Ordering::Relaxed);
        self.rows.store(rows, Ordering::Relaxed);
        self.last_activity_ms.store(now_ms(), Ordering::Relaxed);
        Ok((cols, rows))
    }

    pub fn read_output(&self, offset: u64) -> TerminalOutputPage {
        let (bytes, next_offset, truncated) = match self.ring.lock() {
            Ok(r) => r.read_from(offset),
            Err(e) => e.into_inner().read_from(offset),
        };
        let data_b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        TerminalOutputPage {
            ok: true,
            data_b64,
            next_offset,
            truncated,
            alive: self.is_alive(),
            exit_code: self.exit_code(),
            cols: self.cols.load(Ordering::Relaxed),
            rows: self.rows.load(Ordering::Relaxed),
        }
    }

    /// Atomically snapshot the current ring buffer and subscribe to future live chunks
    /// so no bytes are missed or duplicated between snapshot and live streaming.
    pub fn attach_snapshot_and_stream(
        &self,
    ) -> (
        Vec<u8>,
        broadcast::Receiver<Vec<u8>>,
        watch::Receiver<Option<Option<i32>>>,
    ) {
        let ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
        let snap = ring.snapshot();
        let rx = self.broadcast_tx.subscribe();
        let exit_rx = self.exit_tx.subscribe();
        (snap, rx, exit_rx)
    }

    /// Forcefully terminate the underlying child process and release PTY handles.
    pub fn terminate(&self) {
        self.alive.store(false, Ordering::SeqCst);
        self.last_activity_ms.store(now_ms(), Ordering::Relaxed);

        #[cfg(unix)]
        {
            const SIGHUP: i32 = 1;
            extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            if let Ok(guard) = self.unix_pid.lock() {
                if let Some(pid) = *guard {
                    let p = pid as i32;
                    unsafe {
                        let _ = kill(-p, SIGHUP);
                        let _ = kill(p, SIGHUP);
                    }
                }
            }
        }

        if let Ok(mut k) = self.killer.lock() {
            if let Some(mut killer) = k.take() {
                killer.kill_child();
            }
        }
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.take();
        }
        if let Ok(mut m) = self.master.lock() {
            let _ = m.take();
        }

        #[cfg(unix)]
        {
            const SIGKILL: i32 = 9;
            extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            for _ in 0..8 {
                let still_running = self
                    .unix_pid
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if !still_running {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if let Ok(guard) = self.unix_pid.lock() {
                if let Some(pid) = *guard {
                    let p = pid as i32;
                    unsafe {
                        let _ = kill(-p, SIGKILL);
                        let _ = kill(p, SIGKILL);
                    }
                }
            }
        }

        let _ = self.exit_tx.send(Some(self.exit_code()));
    }
}

pub struct AttachGuard {
    session: Arc<TerminalSession>,
}

impl AttachGuard {
    pub fn attach(session: Arc<TerminalSession>) -> Self {
        session.attached_clients.fetch_add(1, Ordering::SeqCst);
        Self { session }
    }
}

impl Drop for AttachGuard {
    fn drop(&mut self) {
        self.session.attached_clients.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Arc<TerminalSession>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn prune_expired_locked(map: &mut HashMap<String, Arc<TerminalSession>>, now: u64) {
        map.retain(|_, sess| {
            if sess.is_alive() || sess.attached_clients() > 0 {
                return true;
            }
            let last = sess.last_activity_ms.load(Ordering::Relaxed);
            now.saturating_sub(last) < DEAD_SESSION_RETENTION_MS
        });
    }

    fn generate_session_id(existing: &HashMap<String, Arc<TerminalSession>>) -> String {
        let mut rng = rand::thread_rng();
        for _ in 0..32 {
            let mut bytes = [0u8; 4];
            rng.fill_bytes(&mut bytes);
            let candidate = format!("term-{}", hex::encode(bytes));
            if !existing.contains_key(&candidate) {
                return candidate;
            }
        }
        format!("term-{:08x}", now_ms() as u32)
    }

    pub fn list_sessions(&self) -> Vec<TerminalSessionInfo> {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        Self::prune_expired_locked(&mut guard, now_ms());
        let mut list: Vec<TerminalSessionInfo> = guard.values().map(|s| s.info()).collect();
        list.sort_by_key(|s| s.created_at_ms);
        list
    }

    pub fn get_session(&self, id: &str) -> Option<Arc<TerminalSession>> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(id).cloned()
    }

    pub fn create_session(
        &self,
        req: CreateTerminalReq,
        default_home: &Path,
    ) -> Result<Arc<TerminalSession>, String> {
        let (shell_name, program, args) = resolve_shell(req.shell.as_deref())?;
        let cwd_path = resolve_terminal_cwd(req.cwd.as_deref(), default_home)?;
        let cwd_str = cwd_path.to_string_lossy().to_string();
        let cols = clamp_cols(req.cols.unwrap_or(DEFAULT_COLS));
        let rows = clamp_rows(req.rows.unwrap_or(DEFAULT_ROWS));

        // Lazily prune expired dead sessions and check capacity before allocating a PTY.
        let session_id = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            Self::prune_expired_locked(&mut guard, now_ms());
            if guard.len() >= MAX_TERMINAL_SESSIONS {
                return Err(format!(
                    "maximum concurrent terminal sessions ({MAX_TERMINAL_SESSIONS}) reached"
                ));
            }
            Self::generate_session_id(&guard)
        };

        let title = req
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or_else(|| shell_name.clone());

        #[cfg(target_os = "windows")]
        let win_spawned = win_user_conpty::try_spawn_as_active_user(
            &program, &args, &cwd_path, cols, rows,
        )?;
        #[cfg(not(target_os = "windows"))]
        let win_spawned: Option<(
            Box<dyn Read + Send>,
            Box<dyn Write + Send>,
            Box<dyn PtyResizer>,
            Box<dyn PtyChildKiller>,
            Box<dyn PtyChildWaiter>,
        )> = None;

        #[cfg(unix)]
        let mut child_pid: Option<u32> = None;

        let (mut reader, writer, master_resizer, killer, mut child_waiter): (
            Box<dyn Read + Send>,
            Box<dyn Write + Send>,
            Box<dyn PtyResizer>,
            Box<dyn PtyChildKiller>,
            Box<dyn PtyChildWaiter>,
        ) = if let Some(s) = win_spawned {
            s
        } else {
            let pty_system = native_pty_system();
            let pair = pty_system
                .openpty(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .map_err(|e| format!("open PTY failed: {e}"))?;

            let mut cmd = CommandBuilder::new(&program);
            for a in &args {
                cmd.arg(a);
            }
            cmd.cwd(&cwd_path);
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
            cmd.env("LANG", "en_US.UTF-8");

            let child = pair
                .slave
                .spawn_command(cmd)
                .map_err(|e| format!("spawn shell '{program}' failed: {e}"))?;

            // Drop slave immediately so the master reader observes EOF cleanly when the child exits.
            drop(pair.slave);

            #[cfg(unix)]
            {
                child_pid = child.process_id();
            }
            let killer = Box::new(PortableChildKiller(child.clone_killer()));
            let reader = pair
                .master
                .try_clone_reader()
                .map_err(|e| format!("clone PTY reader failed: {e}"))?;
            let writer = pair
                .master
                .take_writer()
                .map_err(|e| format!("take PTY writer failed: {e}"))?;
            (
                reader,
                writer,
                Box::new(PortablePtyResizer(pair.master)),
                killer,
                Box::new(PortableChildWaiter(child)),
            )
        };

        let created = now_ms();
        let (broadcast_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (exit_tx, _) = watch::channel(None);

        let session = Arc::new(TerminalSession {
            id: session_id.clone(),
            title,
            shell: shell_name,
            cwd: cwd_str,
            cols: AtomicU16::new(cols),
            rows: AtomicU16::new(rows),
            alive: AtomicBool::new(true),
            exit_code: Mutex::new(None),
            created_at_ms: created,
            last_activity_ms: AtomicU64::new(created),
            attached_clients: AtomicUsize::new(0),
            ring: Mutex::new(RingBuffer::new(RING_BUFFER_CAPACITY)),
            broadcast_tx,
            exit_tx,
            writer: Mutex::new(Some(writer)),
            master: Mutex::new(Some(master_resizer)),
            killer: Mutex::new(Some(killer)),
            #[cfg(unix)]
            unix_pid: Mutex::new(child_pid),
        });

        // Re-check capacity atomically before inserting; if concurrent creators raced past 16, terminate cleanly.
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            Self::prune_expired_locked(&mut guard, now_ms());
            if guard.len() >= MAX_TERMINAL_SESSIONS {
                drop(guard);
                session.terminate();
                let _ = child_waiter.wait_exit();
                return Err(format!(
                    "maximum concurrent terminal sessions ({MAX_TERMINAL_SESSIONS}) reached"
                ));
            }
            guard.insert(session_id.clone(), Arc::clone(&session));
        }

        let sess_bg = Arc::clone(&session);
        std::thread::Builder::new()
            .name(format!("pty-read-{session_id}"))
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let raw = &buf[..n];
                            let chunk = if cfg!(target_os = "windows")
                                || sess_bg.attached_clients() == 0
                            {
                                let (cleaned, dsr_count) = strip_dsr_cursor_queries(raw);
                                for _ in 0..dsr_count {
                                    let _ = sess_bg.write_input(b"\x1b[1;1R");
                                }
                                cleaned
                            } else {
                                raw.to_vec()
                            };
                            if chunk.is_empty() {
                                continue;
                            }
                            sess_bg.last_activity_ms.store(now_ms(), Ordering::Relaxed);
                            let mut ring = sess_bg.ring.lock().unwrap_or_else(|e| e.into_inner());
                            ring.push(&chunk);
                            let _ = sess_bg.broadcast_tx.send(chunk);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }

                // Clear unix_pid BEFORE reaping so terminate() can never signal a recycled PID.
                #[cfg(unix)]
                if let Ok(mut g) = sess_bg.unix_pid.lock() {
                    *g = None;
                }

                let code = child_waiter.wait_exit();
                if let Ok(mut g) = sess_bg.exit_code.lock() {
                    *g = code;
                }
                sess_bg.alive.store(false, Ordering::SeqCst);
                sess_bg.last_activity_ms.store(now_ms(), Ordering::Relaxed);
                let _ = sess_bg.exit_tx.send(Some(code));
            })
            .map_err(|e| format!("spawn PTY reader thread failed: {e}"))?;

        Ok(session)
    }

    pub fn delete_session(&self, id: &str) -> Option<Arc<TerminalSession>> {
        let removed = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(id)
        };
        if let Some(ref sess) = removed {
            sess.terminate();
        }
        removed
    }
}

/// Drive a single WebSocket client attached to a persistent `TerminalSession`.
/// Disconnecting the WebSocket decrements `attached_clients` without terminating the shell.
pub async fn handle_terminal_ws(socket: WebSocket, session: Arc<TerminalSession>) {
    let _attach_guard = AttachGuard::attach(Arc::clone(&session));
    let (mut ws_tx, mut ws_rx) = socket.split();

    let (snapshot, mut live_rx, mut exit_rx) = session.attach_snapshot_and_stream();

    if !snapshot.is_empty() {
        if ws_tx.send(Message::Binary(snapshot.into())).await.is_err() {
            return;
        }
    }

    let meta_msg = json!({
        "type": "meta",
        "session": session.info(),
    })
    .to_string();
    if ws_tx.send(Message::Text(meta_msg.into())).await.is_err() {
        return;
    }

    // If the session already exited before this client attached, emit exit immediately.
    let initial_exit = *exit_rx.borrow();
    if let Some(code) = initial_exit {
        let exit_msg = json!({ "type": "exit", "exit_code": code }).to_string();
        let _ = ws_tx.send(Message::Text(exit_msg.into())).await;
        let _ = ws_tx.close().await;
        return;
    }

    loop {
        tokio::select! {
            chunk_res = live_rx.recv() => {
                match chunk_res {
                    Ok(chunk) => {
                        if ws_tx.send(Message::Binary(chunk.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        // Slow consumer dropped old frames; keep streaming latest live output.
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        let exit_msg = json!({
                            "type": "exit",
                            "exit_code": session.exit_code(),
                        })
                        .to_string();
                        let _ = ws_tx.send(Message::Text(exit_msg.into())).await;
                        break;
                    }
                }
            }
            changed = exit_rx.changed() => {
                if changed.is_ok() {
                    let cur_exit = *exit_rx.borrow();
                    if let Some(code) = cur_exit {
                        // Drain any remaining buffered chunks before emitting the exit event.
                        while let Ok(chunk) = live_rx.try_recv() {
                            if ws_tx.send(Message::Binary(chunk.into())).await.is_err() {
                                return;
                            }
                        }
                        let exit_msg = json!({
                            "type": "exit",
                            "exit_code": code,
                        })
                        .to_string();
                        let _ = ws_tx.send(Message::Text(exit_msg.into())).await;
                        let _ = ws_tx.close().await;
                        break;
                    }
                } else {
                    break;
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        let _ = session.write_input(&bytes);
                    }
                    Some(Ok(Message::Text(text))) => {
                        let raw: &str = text.as_ref();
                        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) {
                            match map.get("type").and_then(|v| v.as_str()) {
                                Some("input") => {
                                    if let Some(b64) = map.get("data_b64").and_then(|v| v.as_str()) {
                                        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64) {
                                            let _ = session.write_input(&decoded);
                                        }
                                    } else if let Some(s) = map.get("data").and_then(|v| v.as_str()) {
                                        let _ = session.write_input(s.as_bytes());
                                    }
                                    continue;
                                }
                                Some("resize") => {
                                    if let (Some(c), Some(r)) = (
                                        map.get("cols").and_then(|v| v.as_u64()),
                                        map.get("rows").and_then(|v| v.as_u64()),
                                    ) {
                                        let _ = session.resize(
                                            c.min(u16::MAX as u64) as u16,
                                            r.min(u16::MAX as u64) as u16,
                                        );
                                    }
                                    continue;
                                }
                                Some("ping") => {
                                    let pong = json!({ "type": "pong" }).to_string();
                                    if ws_tx.send(Message::Text(pong.into())).await.is_err() {
                                        break;
                                    }
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        let _ = session.write_input(raw.as_bytes());
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if ws_tx.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn ring_buffer_tracks_monotonic_offsets_and_truncation() {
        let mut rb = RingBuffer::new(10);
        rb.push(b"abcdef");
        assert_eq!(rb.total_bytes, 6);
        let (d, next, trunc) = rb.read_from(0);
        assert_eq!(d, b"abcdef");
        assert_eq!(next, 6);
        assert!(!trunc);

        let (d2, next2, trunc2) = rb.read_from(3);
        assert_eq!(d2, b"def");
        assert_eq!(next2, 6);
        assert!(!trunc2);

        // Overflow capacity (total=14, retains last 10 bytes: "ef01234567", start_offset=4)
        rb.push(b"01234567");
        assert_eq!(rb.total_bytes, 14);
        assert_eq!(rb.snapshot(), b"ef01234567");

        // Requesting offset behind start_offset triggers truncated=true
        let (d3, next3, trunc3) = rb.read_from(2);
        assert_eq!(d3, b"ef01234567");
        assert_eq!(next3, 14);
        assert!(trunc3);

        // Requesting offset at or above start_offset is incremental and non-truncated
        let (d4, next4, trunc4) = rb.read_from(10);
        assert_eq!(d4, b"4567");
        assert_eq!(next4, 14);
        assert!(!trunc4);

        let (d5, next5, trunc5) = rb.read_from(14);
        assert!(d5.is_empty());
        assert_eq!(next5, 14);
        assert!(!trunc5);
    }

    #[test]
    fn pty_session_write_ring_scrollback_reattach_resize_and_delete() {
        let mgr = TerminalManager::new();
        let home = std::env::temp_dir();
        let sess = mgr
            .create_session(
                CreateTerminalReq {
                    shell: Some("auto".into()),
                    title: Some("Integration PTY".into()),
                    cwd: Some(home.to_string_lossy().to_string()),
                    cols: Some(100),
                    rows: Some(30),
                },
                &home,
            )
            .expect("create real PTY session");

        assert!(sess.id.starts_with("term-"));
        assert_eq!(sess.id.len(), 13);
        assert!(sess.is_alive());
        assert_eq!(sess.info().cols, 100);
        assert_eq!(sess.info().rows, 30);

        // Attach first client, send echo command, verify output captured in ring buffer & /output?offset=...
        {
            let _guard = AttachGuard::attach(Arc::clone(&sess));
            assert_eq!(sess.attached_clients(), 1);
            sess.write_input(b"echo FASTDESK_PTY_MARKER_123\n")
                .expect("write command to PTY");
        }
        // Detaching client MUST NOT kill persistent session!
        assert_eq!(sess.attached_clients(), 0);
        assert!(sess.is_alive());

        // PowerShell can take more than eight seconds to start on a cold CI runner.
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut combined = String::new();
        let mut cursor = 0u64;
        while Instant::now() < deadline {
            let page = sess.read_output(cursor);
            let raw = base64::engine::general_purpose::STANDARD
                .decode(&page.data_b64)
                .unwrap();
            if !raw.is_empty() {
                combined.push_str(&String::from_utf8_lossy(&raw));
            }
            cursor = page.next_offset;
            if combined.contains("FASTDESK_PTY_MARKER_123") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            combined.contains("FASTDESK_PTY_MARKER_123"),
            "expected PTY marker in captured output, got: {combined:?}"
        );

        // Incremental poll at current cursor returns empty without truncation
        let empty_page = sess.read_output(cursor);
        assert!(!empty_page.truncated);
        assert_eq!(empty_page.next_offset, cursor);

        // Reattach sees full scrollback containing the marker
        let (snap, _rx, _exit_rx) = sess.attach_snapshot_and_stream();
        let snap_text = String::from_utf8_lossy(&snap);
        assert!(
            snap_text.contains("FASTDESK_PTY_MARKER_123"),
            "reattach snapshot should contain scrollback marker"
        );

        // Resize updates dimensions and enforces clamping
        let (c1, r1) = sess.resize(160, 48).expect("resize PTY");
        assert_eq!((c1, r1), (160, 48));
        assert_eq!(sess.info().cols, 160);
        assert_eq!(sess.info().rows, 48);

        let (c_min, r_min) = sess.resize(5, 2).expect("clamp min");
        assert_eq!((c_min, r_min), (MIN_COLS, MIN_ROWS));
        let (c_max, r_max) = sess.resize(999, 999).expect("clamp max");
        assert_eq!((c_max, r_max), (MAX_COLS, MAX_ROWS));

        // Delete cleanly terminates child and removes session from manager
        let deleted = mgr.delete_session(&sess.id);
        assert!(deleted.is_some());
        assert!(mgr.get_session(&sess.id).is_none());
        assert!(!sess.is_alive());
    }

    #[test]
    fn strip_dsr_cursor_queries_handles_conpty_probes() {
        let (clean, n) = strip_dsr_cursor_queries(b"\x1b[6nhello\x1b[?6nworld");
        assert_eq!(n, 2);
        assert_eq!(clean, b"helloworld");

        let (plain, n0) = strip_dsr_cursor_queries(b"\x1b[32mgreen\x1b[0m");
        assert_eq!(n0, 0);
        assert_eq!(plain, b"\x1b[32mgreen\x1b[0m");
    }
}
