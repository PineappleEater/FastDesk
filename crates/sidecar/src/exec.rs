//! Runs one command for an authorized controller and returns plain output.
//!
//! The interactive terminal echoes input and draws with escape codes, which is
//! right for people and hard to read for programs. A command that takes longer
//! than the caller waits keeps running and can be checked or stopped by id.
//! It has the same authority as the terminal and runs as the signed-in user.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const MAX_COMMAND_CHARS: usize = 8000;
const MAX_WAIT: Duration = Duration::from_secs(55);
const DEFAULT_WAIT: Duration = Duration::from_secs(30);
/// Only the end of a long output is kept.
const KEEP: usize = 32 * 1024;
const MAX_JOBS: usize = 8;
const FORGET_AFTER: Duration = Duration::from_secs(15 * 60);

#[derive(Deserialize)]
pub struct Start {
    /// 16 hex digits chosen by the caller, so it can stop a command it got no answer for.
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub wait_secs: Option<u64>,
}

#[derive(Deserialize, Default)]
pub struct Wait {
    #[serde(default)]
    pub wait_secs: Option<u64>,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub id: String,
    pub running: bool,
    pub stopped: bool,
    pub exit_code: Option<i32>,
    pub output: String,
    /// Bytes dropped from the beginning of the output.
    pub omitted: u64,
}

pub trait Stop: Send + Sync {
    /// Ends the command and everything it started.
    fn stop(&self);
}

pub struct Spawned {
    pub output: Box<dyn Read + Send>,
    pub wait: Box<dyn FnOnce() -> Option<i32> + Send>,
    pub stop: Arc<dyn Stop>,
}

#[derive(Default)]
struct Progress {
    tail: Vec<u8>,
    omitted: u64,
    eof: bool,
    ended: Option<(Option<i32>, Instant)>,
    stopped: bool,
}

struct Job {
    progress: Mutex<Progress>,
    changed: Condvar,
    stop: Arc<dyn Stop>,
}

impl Job {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn report(&self, id: &str, wait: Duration) -> Report {
        let until = Instant::now() + wait;
        let mut p = self.lock();
        while p.ended.is_none() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            p = self
                .changed
                .wait_timeout(p, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        Report {
            id: id.into(),
            running: p.ended.is_none(),
            stopped: p.stopped,
            exit_code: p.ended.and_then(|(code, _)| code),
            output: text(&p.tail),
            omitted: p.omitted,
        }
    }
}

/// A cut can fall inside a character. Skip its remaining bytes.
fn text(bytes: &[u8]) -> String {
    let start = bytes
        .iter()
        .take(3)
        .position(|b| b & 0xC0 != 0x80)
        .unwrap_or(0);
    String::from_utf8_lossy(&bytes[start..]).replace("\r\n", "\n")
}

fn wait_for(secs: Option<u64>) -> Duration {
    secs.map_or(DEFAULT_WAIT, Duration::from_secs).min(MAX_WAIT)
}

#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Arc<Job>>>);

impl Jobs {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Job>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Blocks for up to the requested time.
    pub fn run(&self, req: Start, home: &Path) -> Result<Report, String> {
        if req.command.trim().is_empty() {
            return Err("command must not be empty".into());
        }
        if req.command.chars().count() > MAX_COMMAND_CHARS || req.command.contains('\0') {
            return Err(format!(
                "command must be plain text of at most {MAX_COMMAND_CHARS} characters"
            ));
        }
        let cwd = crate::terminal::resolve_terminal_cwd(req.cwd.as_deref(), home)?;
        let id = req.id;
        if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("id must be 16 hex digits".into());
        }
        let job = {
            let mut jobs = self.lock();
            jobs.retain(|_, j| {
                !j.lock()
                    .ended
                    .is_some_and(|(_, at)| at.elapsed() > FORGET_AFTER)
            });
            if jobs.contains_key(&id) {
                return Err("this command was already started".into());
            }
            if jobs.values().filter(|j| j.lock().ended.is_none()).count() >= MAX_JOBS {
                return Err("too many commands are running. Stop one first.".into());
            }
            let job = start(platform::spawn(&req.command, &cwd)?);
            jobs.insert(id.clone(), Arc::clone(&job));
            job
        };
        Ok(job.report(&id, wait_for(req.wait_secs)))
    }

    pub fn wait(&self, id: &str, req: &Wait) -> Option<Report> {
        let job = self.lock().get(id).cloned()?;
        Some(job.report(id, wait_for(req.wait_secs)))
    }

    pub fn stop(&self, id: &str) -> Option<Report> {
        let job = self.lock().get(id).cloned()?;
        {
            let mut p = job.lock();
            if p.ended.is_none() {
                p.stopped = true;
                drop(p);
                job.stop.stop();
            }
        }
        Some(job.report(id, Duration::from_secs(3)))
    }
}

fn start(child: Spawned) -> Arc<Job> {
    let job = Arc::new(Job {
        progress: Mutex::default(),
        changed: Condvar::new(),
        stop: child.stop,
    });
    let (reader, mut output) = (Arc::clone(&job), child.output);
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n @ 1..) = output.read(&mut buf) {
            let mut p = reader.lock();
            p.tail.extend_from_slice(&buf[..n]);
            let extra = p.tail.len().saturating_sub(KEEP);
            if extra > 0 {
                p.tail.drain(..extra);
                p.omitted += extra as u64;
            }
        }
        reader.lock().eof = true;
        reader.changed.notify_all();
    });
    let (waiter, wait) = (Arc::clone(&job), child.wait);
    std::thread::spawn(move || {
        let code = wait();
        // An application the command opened can keep the output open. Give the
        // last bytes a moment and do not wait for that application.
        let until = Instant::now() + Duration::from_millis(400);
        let mut p = waiter.lock();
        while !p.eof {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            p = waiter
                .changed
                .wait_timeout(p, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        p.ended = Some((code, Instant::now()));
        drop(p);
        waiter.changed.notify_all();
    });
    job
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, Stdio};

    struct Group(i32);
    impl Stop for Group {
        fn stop(&self) {
            extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            // The child leads its own process group.
            unsafe { kill(-self.0, 9) };
        }
    }

    pub fn spawn(command: &str, cwd: &Path) -> Result<Spawned, String> {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| Path::new(s).is_file())
            .unwrap_or_else(|| "/bin/sh".into());
        let (read, write) = std::io::pipe().map_err(|e| e.to_string())?;
        let mut child = Command::new(shell)
            .args(["-lc", command])
            .current_dir(cwd)
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::null())
            .stdout(write.try_clone().map_err(|e| e.to_string())?)
            .stderr(write)
            .process_group(0)
            .spawn()
            .map_err(|e| format!("could not start the command: {e}"))?;
        let group = Group(child.id() as i32);
        Ok(Spawned {
            output: Box::new(read),
            wait: Box::new(move || {
                let status = child.wait().ok()?;
                status.code().or_else(|| status.signal().map(|s| 128 + s))
            }),
            stop: Arc::new(group),
        })
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::{c_void, OsStr};
    use std::fs::File;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    const CREATE_SUSPENDED: u32 = 0x4;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const STARTF_USESTDHANDLES: u32 = 0x100;
    const HANDLE_FLAG_INHERIT: u32 = 1;
    const ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
    const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;
    const INFINITE: u32 = u32::MAX;

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }

    #[repr(C)]
    struct StartupInfoEx {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        position_and_size: [u32; 6],
        fill: u32,
        flags: u32,
        show: u16,
        reserved2_len: u16,
        reserved2: *mut u8,
        stdin: Handle,
        stdout: Handle,
        stderr: Handle,
        attributes: *mut c_void,
    }

    #[repr(C)]
    struct ProcessInformation {
        process: Handle,
        thread: Handle,
        pid: u32,
        tid: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn WTSGetActiveConsoleSessionId() -> u32;
        fn CreatePipe(
            r: *mut Handle,
            w: *mut Handle,
            sec: *const SecurityAttributes,
            n: u32,
        ) -> i32;
        fn SetHandleInformation(h: Handle, mask: u32, flags: u32) -> i32;
        fn InitializeProcThreadAttributeList(l: *mut c_void, n: u32, f: u32, s: *mut usize) -> i32;
        fn UpdateProcThreadAttribute(
            l: *mut c_void,
            f: u32,
            attribute: usize,
            value: *const c_void,
            size: usize,
            prev: *mut c_void,
            ret: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(l: *mut c_void);
        fn CreateProcessW(
            app: *const u16,
            command: *mut u16,
            process: *const c_void,
            thread: *const c_void,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            cwd: *const u16,
            startup: *mut StartupInfoEx,
            info: *mut ProcessInformation,
        ) -> i32;
        fn CreateJobObjectW(sec: *const c_void, name: *const u16) -> Handle;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
        fn TerminateProcess(process: Handle, code: u32) -> i32;
        fn ResumeThread(thread: Handle) -> u32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        fn GetLastError() -> u32;
    }

    #[link(name = "wtsapi32")]
    extern "system" {
        fn WTSQueryUserToken(session: u32, token: *mut Handle) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CreateProcessAsUserW(
            token: Handle,
            app: *const u16,
            command: *mut u16,
            process: *const c_void,
            thread: *const c_void,
            inherit: i32,
            flags: u32,
            env: *const c_void,
            cwd: *const u16,
            startup: *mut StartupInfoEx,
            info: *mut ProcessInformation,
        ) -> i32;
    }

    #[link(name = "userenv")]
    extern "system" {
        fn CreateEnvironmentBlock(env: *mut *mut c_void, token: Handle, inherit: i32) -> i32;
        fn DestroyEnvironmentBlock(env: *mut c_void) -> i32;
    }

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain([0]).collect()
    }

    fn own(h: Handle) -> OwnedHandle {
        unsafe { OwnedHandle::from_raw_handle(h) }
    }

    fn failed(what: &str) -> String {
        format!("{what} failed (win32 err={})", unsafe { GetLastError() })
    }

    /// The signed-in user's token when running as the FastDesk service. `None`
    /// in a normal user process. Never falls back to the service account.
    fn user_token() -> Result<Option<OwnedHandle>, String> {
        let mut token = null_mut();
        if unsafe { WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &mut token) } != 0 {
            return Ok(Some(own(token)));
        }
        match unsafe { GetLastError() } {
            ERROR_PRIVILEGE_NOT_HELD => Ok(None),
            _ => Err("nobody is signed in on this computer".into()),
        }
    }

    /// The environment of the user, or of this process when it runs as the user already.
    fn environment(token: Option<&OwnedHandle>, command: &str) -> Result<Vec<u16>, String> {
        let mut block: Vec<u16> = Vec::new();
        if let Some(token) = token {
            let mut raw = null_mut();
            if unsafe { CreateEnvironmentBlock(&mut raw, token.as_raw_handle(), 0) } == 0 {
                return Err(failed("CreateEnvironmentBlock"));
            }
            let mut at = raw as *const u16;
            unsafe {
                while *at != 0 {
                    while *at != 0 {
                        block.push(*at);
                        at = at.add(1);
                    }
                    block.push(0);
                    at = at.add(1);
                }
                DestroyEnvironmentBlock(raw);
            }
        } else {
            for (name, value) in std::env::vars_os() {
                block.extend(name.encode_wide());
                block.push(u16::from(b'='));
                block.extend(value.encode_wide().chain([0]));
            }
        }
        block.extend("PYTHONIOENCODING=utf-8\0".encode_utf16());
        block.extend(format!("{VARIABLE}={}\0\0", script(command)).encode_utf16());
        Ok(block)
    }

    /// The script travels in the environment, so nothing in it needs quoting. With
    /// -EncodedCommand, PowerShell would write errors as XML.
    const VARIABLE: &str = "FASTDESK_COMMAND";
    const COMMAND_LINE: &str = "powershell.exe -NoLogo -NoProfile -NonInteractive \
        -ExecutionPolicy Bypass -OutputFormat Text -Command \
        \"$s=[scriptblock]::Create($env:FASTDESK_COMMAND);$env:FASTDESK_COMMAND=$null;& $s\"";

    /// UTF-8 instead of the system code page, and the exit code of the last statement.
    fn script(command: &str) -> String {
        format!(
            "$ProgressPreference='SilentlyContinue';\
             [Console]::OutputEncoding=$OutputEncoding=New-Object Text.UTF8Encoding $false\n\
             {command}\n\
             if(-not $?){{if($LASTEXITCODE){{exit $LASTEXITCODE}};exit 1}}"
        )
    }

    struct JobObject(OwnedHandle);
    impl Stop for JobObject {
        fn stop(&self) {
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }

    pub fn spawn(command: &str, cwd: &Path) -> Result<Spawned, String> {
        let token = user_token()?;
        let inherit = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor: null_mut(),
            inherit: 1,
        };
        let pipe = || -> Result<(OwnedHandle, OwnedHandle), String> {
            let (mut r, mut w) = (null_mut(), null_mut());
            if unsafe { CreatePipe(&mut r, &mut w, &inherit, 0) } == 0 {
                return Err(failed("CreatePipe"));
            }
            Ok((own(r), own(w)))
        };
        // Closing our end of the input makes a command that reads it see the end.
        let (input, input_ours) = pipe()?;
        let (output_ours, output) = pipe()?;
        for ours in [&input_ours, &output_ours] {
            if unsafe { SetHandleInformation(ours.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } == 0 {
                return Err(failed("SetHandleInformation"));
            }
        }
        drop(input_ours);

        // Hand over these two handles and nothing else the service has open.
        let handles = [input.as_raw_handle(), output.as_raw_handle()];
        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
        let mut list = vec![0usize; size.div_ceil(size_of::<usize>()).max(8)];
        let list_ptr = list.as_mut_ptr().cast::<c_void>();
        if unsafe { InitializeProcThreadAttributeList(list_ptr, 1, 0, &mut size) } == 0 {
            return Err(failed("InitializeProcThreadAttributeList"));
        }
        if unsafe {
            UpdateProcThreadAttribute(
                list_ptr,
                0,
                ATTRIBUTE_HANDLE_LIST,
                handles.as_ptr().cast(),
                size_of_val(&handles),
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            let error = failed("UpdateProcThreadAttribute");
            unsafe { DeleteProcThreadAttributeList(list_ptr) };
            return Err(error);
        }

        let mut desktop = wide(OsStr::new("winsta0\\default"));
        let mut line = wide(OsStr::new(COMMAND_LINE));
        let cwd = wide(cwd.as_os_str());
        let env = environment(token.as_ref(), command);
        let mut startup: StartupInfoEx = unsafe { zeroed() };
        startup.cb = size_of::<StartupInfoEx>() as u32;
        startup.desktop = desktop.as_mut_ptr();
        startup.flags = STARTF_USESTDHANDLES;
        startup.stdin = handles[0];
        startup.stdout = handles[1];
        startup.stderr = handles[1];
        startup.attributes = list_ptr;
        let mut info: ProcessInformation = unsafe { zeroed() };
        let flags = CREATE_SUSPENDED
            | CREATE_NO_WINDOW
            | CREATE_UNICODE_ENVIRONMENT
            | EXTENDED_STARTUPINFO_PRESENT;
        let started = env.and_then(|env| {
            let ok = match &token {
                Some(token) => unsafe {
                    CreateProcessAsUserW(
                        token.as_raw_handle(),
                        null(),
                        line.as_mut_ptr(),
                        null(),
                        null(),
                        1,
                        flags,
                        env.as_ptr().cast(),
                        cwd.as_ptr(),
                        &mut startup,
                        &mut info,
                    )
                },
                None => unsafe {
                    CreateProcessW(
                        null(),
                        line.as_mut_ptr(),
                        null(),
                        null(),
                        1,
                        flags,
                        env.as_ptr().cast(),
                        cwd.as_ptr(),
                        &mut startup,
                        &mut info,
                    )
                },
            };
            if ok == 0 {
                Err(failed("starting the command"))
            } else {
                Ok(())
            }
        });
        unsafe { DeleteProcThreadAttributeList(list_ptr) };
        started?;
        let (process, thread) = (own(info.process), own(info.thread));

        // Started suspended, so nothing can escape the job before it is assigned.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() || unsafe { AssignProcessToJobObject(job, process.as_raw_handle()) } == 0 {
            let error = failed("AssignProcessToJobObject");
            unsafe { TerminateProcess(process.as_raw_handle(), 1) };
            if !job.is_null() {
                drop(own(job));
            }
            return Err(error);
        }
        let job = JobObject(own(job));
        unsafe { ResumeThread(thread.as_raw_handle()) };
        Ok(Spawned {
            output: Box::new(File::from(output_ours)),
            wait: Box::new(move || {
                let mut code = 0u32;
                unsafe {
                    WaitForSingleObject(process.as_raw_handle(), INFINITE);
                    (GetExitCodeProcess(process.as_raw_handle(), &mut code) != 0)
                        .then_some(code as i32)
                }
            }),
            stop: Arc::new(job),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{n:016x}")
    }

    fn run(jobs: &Jobs, command: &str, wait: u64) -> Report {
        let home = std::env::temp_dir();
        jobs.run(
            Start {
                id: id(),
                command: command.into(),
                cwd: None,
                wait_secs: Some(wait),
            },
            &home,
        )
        .unwrap()
    }

    #[test]
    fn returns_plain_output_and_the_exit_code() {
        let jobs = Jobs::default();
        let done = run(&jobs, "echo 你好", 40);
        assert_eq!((done.output.trim(), done.exit_code), ("你好", Some(0)));
        assert!(!done.running);
        #[cfg(windows)]
        let (bad, lost) = ("cmd /c 'echo oops 1>&2 & exit 7'", "Get-Item no-such-file");
        #[cfg(unix)]
        let (bad, lost) = ("echo oops >&2; exit 7", "ls no-such-file");
        let failed = run(&jobs, bad, 40);
        assert!(failed.output.contains("oops"), "{failed:?}");
        assert_eq!(failed.exit_code, Some(7));
        let failed = run(&jobs, lost, 40);
        assert!(failed.output.contains("no-such-file"), "{failed:?}");
        assert!(!failed.output.contains("CLIXML"), "{failed:?}");
        assert!(failed.exit_code.is_some_and(|c| c != 0));
        #[cfg(windows)]
        for (command, output) in [
            (r#"'a"b\' + "c \\""""#, r#"a"b\c \\""#),
            ("$x = 'one'\nif ($true) {\n  \"$x 二\"\n}", "one 二"),
        ] {
            assert_eq!(run(&jobs, command, 40).output.trim(), output);
        }
    }

    #[test]
    fn a_long_command_can_be_checked_and_stopped_with_its_children() {
        let jobs = Jobs::default();
        let marker = std::env::temp_dir().join(format!("fd-exec-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        // The nested process would write the file later if it survived.
        #[cfg(windows)]
        let command = format!(
            "echo started; powershell -NoProfile -Command \"Start-Sleep 6; Set-Content '{}' x\"",
            marker.display()
        );
        #[cfg(unix)]
        let command = format!(
            "echo started; sh -c 'sleep 4; echo x > {}'",
            marker.display()
        );
        let mut job = run(&jobs, &command, 1);
        assert!(job.running && job.exit_code.is_none());
        for _ in 0..20 {
            if job.output.contains("started") {
                break;
            }
            job = jobs.wait(&job.id, &Wait { wait_secs: Some(1) }).unwrap();
        }
        assert!(job.output.contains("started"), "{job:?}");
        let ended = jobs.stop(&job.id).unwrap();
        assert!(ended.stopped && !ended.running, "{ended:?}");
        std::thread::sleep(Duration::from_secs(7));
        assert!(!marker.exists());
        assert!(jobs.stop("missing").is_none());
    }

    #[test]
    fn keeps_the_end_of_a_long_output() {
        let jobs = Jobs::default();
        #[cfg(windows)]
        let command = "1..20000 | % { \"line $_\" }";
        #[cfg(unix)]
        let command = "i=0; while [ $i -lt 20000 ]; do i=$((i+1)); echo \"line $i\"; done";
        let done = run(&jobs, command, 50);
        assert!(done.output.trim_end().ends_with("line 20000"));
        assert!(done.output.len() <= KEEP && done.omitted > 0);
    }

    #[test]
    fn refuses_empty_and_oversized_commands() {
        let jobs = Jobs::default();
        for command in [" ".to_string(), "x".repeat(MAX_COMMAND_CHARS + 1)] {
            let start = Start {
                id: id(),
                command,
                cwd: None,
                wait_secs: None,
            };
            assert!(jobs.run(start, &std::env::temp_dir()).is_err());
        }
        let twice = || Start {
            id: "00000000000000ff".into(),
            command: "echo".into(),
            cwd: None,
            wait_secs: Some(0),
        };
        assert!(jobs.run(twice(), &std::env::temp_dir()).is_ok());
        assert!(jobs.run(twice(), &std::env::temp_dir()).is_err());
    }
}
