use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: usize = 65_536;
const PROCESS_TIMEOUT: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(30);

pub(super) fn interactive() -> bool {
    platform::interactive()
}

struct ManagedChild {
    child: Child,
    tree: Option<platform::ProcessTree>,
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        // Terminate descendants even when the root has already exited.
        drop(self.tree.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub(super) fn bounded_child(
    mut cmd: Command,
    input: Vec<u8>,
    live: impl Fn() -> bool,
) -> Result<(bool, Vec<u8>), String> {
    if !interactive() {
        return Err("助手需要普通用户的本机交互会话".into());
    }
    if !live() {
        return Err("已接管".into());
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (child, tree) =
        platform::spawn(&mut cmd, &live).map_err(|_| "无法安全启动已配置的本机程序")?;
    let mut command = ManagedChild {
        child,
        tree: Some(tree),
    };

    let mut stdin = command.child.stdin.take().ok_or("助手输入不可用")?;
    std::thread::Builder::new()
        .spawn(move || {
            let _ = stdin.write_all(&input);
        })
        .map_err(|_| "无法启动助手输入")?;
    let mut stdout = command.child.stdout.take().ok_or("助手输出不可用")?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let mut buf = [0; 8192];
            let mut output = Vec::new();
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 {
                    break;
                }
                output.extend_from_slice(&buf[..n.min(OUTPUT_LIMIT - output.len())]);
            }
            let _ = tx.send(output);
        })
        .map_err(|_| "无法启动助手输出")?;

    let deadline = Instant::now() + PROCESS_TIMEOUT;
    loop {
        if !live() || Instant::now() >= deadline {
            return Err("已停止或超时".into());
        }
        match command.child.try_wait() {
            Ok(Some(status)) => {
                // A descendant can keep stdout open after the root exits.
                drop(command.tree.take());
                let output = rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
                return if live() {
                    Ok((status.success(), output))
                } else {
                    Err("已接管".into())
                };
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(_) => return Err("主机进程状态不可用".into()),
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::{
        ffi::c_void,
        io,
        mem::{size_of, zeroed},
        os::windows::{io::AsRawHandle, process::CommandExt},
        process::{Child, Command},
        ptr::{null, null_mut},
    };

    type RawHandle = *mut c_void;
    const INVALID_HANDLE: RawHandle = -1isize as RawHandle;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER: i32 = 1;
    const TOKEN_ELEVATION: i32 = 20;
    const TOKEN_INTEGRITY_LEVEL: i32 = 25;
    const SID_LOCAL_SYSTEM: i32 = 22;
    const SID_LOCAL_SERVICE: i32 = 23;
    const SID_NETWORK_SERVICE: i32 = 24;
    const HIGH_INTEGRITY: u32 = 0x3000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
    const THREAD_SUSPEND_RESUME: u32 = 0x0002;
    const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
    const ERROR_NO_MORE_FILES: i32 = 18;

    #[repr(C)]
    struct SidAndAttributes {
        sid: RawHandle,
        attributes: u32,
    }

    #[repr(C)]
    struct JobBasicLimit {
        process_user_time: i64,
        job_user_time: i64,
        flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        process_limit: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
    }

    #[repr(C)]
    struct JobExtendedLimit {
        basic: JobBasicLimit,
        io_counters: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[repr(C)]
    struct ThreadEntry {
        size: u32,
        usage: u32,
        thread_id: u32,
        process_id: u32,
        base_priority: i32,
        delta_priority: i32,
        flags: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CloseHandle(handle: RawHandle) -> i32;
        fn GetCurrentProcess() -> RawHandle;
        fn ProcessIdToSessionId(pid: u32, id: *mut u32) -> i32;
        fn WTSGetActiveConsoleSessionId() -> u32;
        fn CreateJobObjectW(attrs: RawHandle, name: *const u16) -> RawHandle;
        fn SetInformationJobObject(
            job: RawHandle,
            class: i32,
            data: *const c_void,
            len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> RawHandle;
        fn Thread32First(snapshot: RawHandle, entry: *mut ThreadEntry) -> i32;
        fn Thread32Next(snapshot: RawHandle, entry: *mut ThreadEntry) -> i32;
        fn OpenThread(access: u32, inherit: i32, id: u32) -> RawHandle;
        fn GetProcessIdOfThread(thread: RawHandle) -> u32;
        fn ResumeThread(thread: RawHandle) -> u32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
        fn GetTokenInformation(
            token: RawHandle,
            class: i32,
            data: RawHandle,
            len: u32,
            required: *mut u32,
        ) -> i32;
        fn IsValidSid(sid: RawHandle) -> i32;
        fn IsWellKnownSid(sid: RawHandle, kind: i32) -> i32;
        fn GetSidSubAuthorityCount(sid: RawHandle) -> *const u8;
        fn GetSidSubAuthority(sid: RawHandle, index: u32) -> *const u32;
    }

    struct Handle(RawHandle);

    impl Handle {
        fn new(raw: RawHandle) -> io::Result<Self> {
            if raw.is_null() || raw == INVALID_HANDLE {
                Err(io::Error::last_os_error())
            } else {
                Ok(Self(raw))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) struct ProcessTree {
        // This non-inheritable handle is the only handle to the unnamed job.
        _job: Handle,
    }

    fn with_token_sid(token: &Handle, class: i32, check: impl FnOnce(RawHandle) -> bool) -> bool {
        // The fixed-size buffer is aligned for SID_AND_ATTRIBUTES and has room for a maximum SID.
        let mut data = [0usize; 32];
        let mut len = 0;
        if unsafe {
            GetTokenInformation(
                token.0,
                class,
                data.as_mut_ptr().cast(),
                size_of::<[usize; 32]>() as u32,
                &mut len,
            )
        } == 0
            || (len as usize) < size_of::<SidAndAttributes>()
        {
            return false;
        }
        let sid = unsafe { (*data.as_ptr().cast::<SidAndAttributes>()).sid };
        !sid.is_null() && unsafe { IsValidSid(sid) != 0 } && check(sid)
    }

    pub(super) fn interactive() -> bool {
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0
            || session == 0
            || session != unsafe { WTSGetActiveConsoleSessionId() }
        {
            return false;
        }
        let mut token = null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return false;
        }
        let Ok(token) = Handle::new(token) else {
            return false;
        };
        let mut elevated = 0u32;
        let mut len = 0;
        if unsafe {
            GetTokenInformation(
                token.0,
                TOKEN_ELEVATION,
                (&mut elevated as *mut u32).cast(),
                size_of::<u32>() as u32,
                &mut len,
            )
        } == 0
            || len as usize != size_of::<u32>()
            || elevated != 0
        {
            return false;
        }
        with_token_sid(&token, TOKEN_USER, |sid| {
            [SID_LOCAL_SYSTEM, SID_LOCAL_SERVICE, SID_NETWORK_SERVICE]
                .into_iter()
                .all(|account| unsafe { IsWellKnownSid(sid, account) == 0 })
        }) && with_token_sid(&token, TOKEN_INTEGRITY_LEVEL, |sid| unsafe {
            let Some(&count) = GetSidSubAuthorityCount(sid).as_ref() else {
                return false;
            };
            count != 0
                && GetSidSubAuthority(sid, u32::from(count - 1))
                    .as_ref()
                    .is_some_and(|level| *level < HIGH_INTEGRITY)
        })
    }

    fn suspended_thread(pid: u32) -> io::Result<Handle> {
        let snapshot = Handle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
        let mut entry: ThreadEntry = unsafe { zeroed() };
        entry.size = size_of::<ThreadEntry>() as u32;
        if unsafe { Thread32First(snapshot.0, &mut entry) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut thread = None;
        loop {
            if entry.process_id == pid && thread.replace(entry.thread_id).is_some() {
                return Err(io::Error::other(
                    "unexpected extra thread in suspended child",
                ));
            }
            entry.size = size_of::<ThreadEntry>() as u32;
            if unsafe { Thread32Next(snapshot.0, &mut entry) } == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_NO_MORE_FILES) {
                    return Err(error);
                }
                break;
            }
        }
        let thread =
            thread.ok_or_else(|| io::Error::other("suspended child thread unavailable"))?;
        let handle = Handle::new(unsafe {
            OpenThread(
                THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                0,
                thread,
            )
        })?;
        if unsafe { GetProcessIdOfThread(handle.0) } != pid {
            return Err(io::Error::other("suspended child thread changed"));
        }
        Ok(handle)
    }

    pub(super) fn spawn(
        cmd: &mut Command,
        live: &impl Fn() -> bool,
    ) -> io::Result<(Child, ProcessTree)> {
        let job = Handle::new(unsafe { CreateJobObjectW(null_mut(), null()) })?;
        let mut limit: JobExtendedLimit = unsafe { zeroed() };
        limit.basic.flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.0,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&limit as *const JobExtendedLimit).cast(),
                size_of::<JobExtendedLimit>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }

        // std keeps the process handle but closes the initial thread handle.
        // Find the suspended thread only after the process is inside the job.
        let mut child = cmd
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        let setup = (|| {
            if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let thread = suspended_thread(child.id())?;
            if !live() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if unsafe { ResumeThread(thread.0) } != 1 {
                return Err(io::Error::other("could not start the job-owned child"));
            }
            Ok(())
        })();
        if let Err(error) = setup {
            drop(job);
            // Assignment could have failed, in which case the suspended root is outside the job.
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok((child, ProcessTree { _job: job }))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::{
        io,
        os::unix::process::CommandExt,
        process::{Child, Command},
    };

    extern "C" {
        fn geteuid() -> u32;
        fn getuid() -> u32;
        fn getegid() -> u32;
        fn getgid() -> u32;
        fn kill(pid: i32, signal: i32) -> i32;
    }

    pub(super) struct ProcessTree(i32);

    impl Drop for ProcessTree {
        fn drop(&mut self) {
            const SIGKILL: i32 = 9;
            // The child is started as its own process-group leader before exec.
            unsafe { kill(-self.0, SIGKILL) };
        }
    }

    pub(super) fn interactive() -> bool {
        unsafe { geteuid() != 0 && geteuid() == getuid() && getegid() == getgid() }
    }

    pub(super) fn spawn(
        cmd: &mut Command,
        live: &impl Fn() -> bool,
    ) -> io::Result<(Child, ProcessTree)> {
        if !live() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let child = cmd.process_group(0).spawn()?;
        let group = ProcessTree(child.id() as i32);
        Ok((child, group))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::{
        io,
        process::{Child, Command},
    };

    pub(super) struct ProcessTree;

    pub(super) fn interactive() -> bool {
        false
    }

    pub(super) fn spawn(
        _: &mut Command,
        _: &impl Fn() -> bool,
    ) -> io::Result<(Child, ProcessTree)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "assistant process control is unavailable on this platform",
        ))
    }
}
