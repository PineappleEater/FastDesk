use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: usize = 65_536;
const PROCESS_TIMEOUT: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(30);

pub(super) fn interactive() -> bool {
    platform::interactive()
}

pub(super) fn scratch_parent_dir() -> PathBuf {
    platform::scratch_parent_dir()
}

struct ManagedChild {
    child: platform::RunningChild,
    tree: Option<platform::ProcessTree>,
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        // Terminate descendants even when the root has already exited.
        drop(self.tree.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            self.child.kill_and_wait();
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

    let mut stdin = command.child.take_stdin().ok_or("助手输入不可用")?;
    std::thread::Builder::new()
        .spawn(move || {
            let _ = stdin.write_all(&input);
        })
        .map_err(|_| "无法启动助手输入")?;
    let mut stdout = command.child.take_stdout().ok_or("助手输出不可用")?;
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
            Ok(Some(success)) => {
                // A descendant can keep stdout open after the root exits.
                drop(command.tree.take());
                let output = rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
                return if live() {
                    Ok((success, output))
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
        collections::BTreeMap,
        ffi::{c_void, OsStr, OsString},
        fs::File,
        io::{self, Read, Write},
        mem::{size_of, size_of_val, zeroed, ManuallyDrop},
        os::windows::{
            ffi::{OsStrExt, OsStringExt},
            io::{AsRawHandle, FromRawHandle},
            process::CommandExt,
        },
        path::PathBuf,
        process::{Child, Command},
        ptr::{null, null_mut},
    };

    type RawHandle = *mut c_void;
    const INVALID_HANDLE: RawHandle = -1isize as RawHandle;
    const TOKEN_ASSIGN_PRIMARY: u32 = 0x0001;
    const TOKEN_DUPLICATE: u32 = 0x0002;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ADJUST_DEFAULT: u32 = 0x0080;
    const TOKEN_ADJUST_SESSIONID: u32 = 0x0100;
    const TOKEN_PRIMARY_ACCESS: u32 = TOKEN_ASSIGN_PRIMARY
        | TOKEN_DUPLICATE
        | TOKEN_QUERY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    const SECURITY_IMPERSONATION: i32 = 2;
    const TOKEN_PRIMARY_TYPE: i32 = 1;
    const TOKEN_USER: i32 = 1;
    const TOKEN_LINKED_TOKEN: i32 = 19;
    const TOKEN_ELEVATION: i32 = 20;
    const TOKEN_INTEGRITY_LEVEL: i32 = 25;
    const SID_LOCAL_SYSTEM: i32 = 22;
    const SID_LOCAL_SERVICE: i32 = 23;
    const SID_NETWORK_SERVICE: i32 = 24;
    const HIGH_INTEGRITY: u32 = 0x3000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
    const HANDLE_FLAG_INHERIT: u32 = 0x0000_0001;
    const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    const WAIT_OBJECT_0: u32 = 0x0000_0000;
    const WAIT_TIMEOUT: u32 = 0x0000_0102;
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const DESKTOP_SWITCHDESKTOP: u32 = 0x0100;
    const UOI_NAME: i32 = 2;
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
    struct SecurityAttributes {
        length: u32,
        security_descriptor: RawHandle,
        inherit_handle: i32,
    }

    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_count_chars: u32,
        y_count_chars: u32,
        fill_attribute: u32,
        flags: u32,
        show_window: u16,
        cb_reserved2: u16,
        lp_reserved2: *mut u8,
        std_input: RawHandle,
        std_output: RawHandle,
        std_error: RawHandle,
    }

    #[repr(C)]
    struct StartupInfoExW {
        startup_info: StartupInfoW,
        attribute_list: *mut c_void,
    }

    #[repr(C)]
    struct ProcessInformation {
        process: RawHandle,
        thread: RawHandle,
        process_id: u32,
        thread_id: u32,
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
        fn CreatePipe(
            read_pipe: *mut RawHandle,
            write_pipe: *mut RawHandle,
            pipe_attrs: *const c_void,
            size: u32,
        ) -> i32;
        fn SetHandleInformation(object: RawHandle, mask: u32, flags: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attrs: *const SecurityAttributes,
            disposition: u32,
            flags: u32,
            template: RawHandle,
        ) -> RawHandle;
        fn InitializeProcThreadAttributeList(
            list: *mut c_void,
            count: u32,
            flags: u32,
            size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            list: *mut c_void,
            flags: u32,
            attribute: usize,
            value: *const c_void,
            size: usize,
            prev_value: *mut c_void,
            return_size: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(list: *mut c_void);
        fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
        fn GetExitCodeProcess(process: RawHandle, exit_code: *mut u32) -> i32;
        fn TerminateProcess(process: RawHandle, exit_code: u32) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
        fn DuplicateTokenEx(
            existing: RawHandle,
            access: u32,
            attrs: *mut SecurityAttributes,
            impersonation_level: i32,
            token_type: i32,
            new_token: *mut RawHandle,
        ) -> i32;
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
        #[allow(clashing_extern_declarations)]
        fn CreateProcessAsUserW(
            token: RawHandle,
            app_name: *const u16,
            cmd_line: *mut u16,
            proc_attrs: *const c_void,
            thread_attrs: *const c_void,
            inherit_handles: i32,
            creation_flags: u32,
            environment: *const c_void,
            current_dir: *const u16,
            startup_info: *mut StartupInfoW,
            process_info: *mut ProcessInformation,
        ) -> i32;
    }

    #[link(name = "wtsapi32")]
    extern "system" {
        fn WTSQueryUserToken(session_id: u32, token: *mut RawHandle) -> i32;
    }

    #[link(name = "userenv")]
    extern "system" {
        fn CreateEnvironmentBlock(env: *mut *mut c_void, token: RawHandle, inherit: i32) -> i32;
        fn DestroyEnvironmentBlock(env: *mut c_void) -> i32;
        fn GetUserProfileDirectoryW(token: RawHandle, dir: *mut u16, size: *mut u32) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> RawHandle;
        fn CloseDesktop(desktop: RawHandle) -> i32;
        fn GetUserObjectInformationW(
            obj: RawHandle,
            index: i32,
            info: *mut c_void,
            len: u32,
            needed: *mut u32,
        ) -> i32;
    }

    pub(super) struct Handle(RawHandle);

    impl Handle {
        fn new(raw: RawHandle) -> io::Result<Self> {
            if raw.is_null() || raw == INVALID_HANDLE {
                Err(io::Error::last_os_error())
            } else {
                Ok(Self(raw))
            }
        }

        fn into_file(self) -> File {
            let me = ManuallyDrop::new(self);
            unsafe { File::from_raw_handle(me.0) }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) enum RunningChild {
        Std(Child),
        UserToken {
            process: Handle,
            stdin: Option<File>,
            stdout: Option<File>,
            exit_code: Option<u32>,
        },
    }

    impl RunningChild {
        pub(super) fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
            match self {
                Self::Std(c) => c.stdin.take().map(|s| Box::new(s) as Box<dyn Write + Send>),
                Self::UserToken { stdin, .. } => {
                    stdin.take().map(|f| Box::new(f) as Box<dyn Write + Send>)
                }
            }
        }

        pub(super) fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
            match self {
                Self::Std(c) => c.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
                Self::UserToken { stdout, .. } => {
                    stdout.take().map(|f| Box::new(f) as Box<dyn Read + Send>)
                }
            }
        }

        pub(super) fn try_wait(&mut self) -> io::Result<Option<bool>> {
            match self {
                Self::Std(c) => c.try_wait().map(|opt| opt.map(|s| s.success())),
                Self::UserToken {
                    process, exit_code, ..
                } => {
                    if let Some(code) = *exit_code {
                        return Ok(Some(code == 0));
                    }
                    match unsafe { WaitForSingleObject(process.0, 0) } {
                        WAIT_TIMEOUT => Ok(None),
                        WAIT_OBJECT_0 => {
                            let mut code = 1u32;
                            if unsafe { GetExitCodeProcess(process.0, &mut code) } == 0 {
                                return Err(io::Error::last_os_error());
                            }
                            *exit_code = Some(code);
                            Ok(Some(code == 0))
                        }
                        _ => Err(io::Error::last_os_error()),
                    }
                }
            }
        }

        pub(super) fn kill_and_wait(&mut self) {
            match self {
                Self::Std(c) => {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                Self::UserToken { process, .. } => unsafe {
                    let _ = TerminateProcess(process.0, 1);
                    let _ = WaitForSingleObject(process.0, 2000);
                },
            }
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

    fn token_is_non_elevated_medium(token: &Handle) -> bool {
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
        with_token_sid(token, TOKEN_USER, |sid| {
            [SID_LOCAL_SYSTEM, SID_LOCAL_SERVICE, SID_NETWORK_SERVICE]
                .into_iter()
                .all(|account| unsafe { IsWellKnownSid(sid, account) == 0 })
        }) && with_token_sid(token, TOKEN_INTEGRITY_LEVEL, |sid| unsafe {
            let Some(&count) = GetSidSubAuthorityCount(sid).as_ref() else {
                return false;
            };
            count != 0
                && GetSidSubAuthority(sid, u32::from(count - 1))
                    .as_ref()
                    .is_some_and(|level| *level < HIGH_INTEGRITY)
        })
    }

    fn token_is_local_system(token: &Handle) -> bool {
        with_token_sid(token, TOKEN_USER, |sid| unsafe {
            IsWellKnownSid(sid, SID_LOCAL_SYSTEM) != 0
        })
    }

    fn input_desktop_is_default() -> bool {
        let desk = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS | DESKTOP_SWITCHDESKTOP) };
        if desk.is_null() {
            return false;
        }
        let mut buf = [0u16; 64];
        let mut needed = 0u32;
        let ok = unsafe {
            GetUserObjectInformationW(
                desk,
                UOI_NAME,
                buf.as_mut_ptr().cast(),
                size_of_val(&buf) as u32,
                &mut needed,
            )
        };
        unsafe {
            CloseDesktop(desk);
        }
        if ok == 0 {
            return false;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        OsString::from_wide(&buf[..end]).eq_ignore_ascii_case("Default")
    }

    fn duplicate_primary(source: RawHandle) -> Option<Handle> {
        let mut dup: RawHandle = null_mut();
        if unsafe {
            DuplicateTokenEx(
                source,
                TOKEN_PRIMARY_ACCESS,
                null_mut(),
                SECURITY_IMPERSONATION,
                TOKEN_PRIMARY_TYPE,
                &mut dup,
            )
        } == 0
        {
            return None;
        }
        Handle::new(dup).ok()
    }

    /// When `fastdesk-sidecar.exe --session-host` runs as `LocalSystem` in the active
    /// unlocked console session, obtain the logged-in user's strictly non-elevated
    /// Medium-integrity primary token (`TokenElevation == 0`, `< HIGH_INTEGRITY`).
    /// Never falls back to `SYSTEM` or an elevated token.
    fn console_user_non_elevated_token(active_session: u32) -> Option<Handle> {
        if active_session == 0 || active_session == 0xFFFF_FFFF || !input_desktop_is_default() {
            return None;
        }
        let mut raw_user: RawHandle = null_mut();
        if unsafe { WTSQueryUserToken(active_session, &mut raw_user) } == 0 {
            return None;
        }
        let user_tok = Handle::new(raw_user).ok()?;
        if let Some(primary) = duplicate_primary(user_tok.0) {
            if token_is_non_elevated_medium(&primary) {
                return Some(primary);
            }
        }
        // If WTSQueryUserToken ever returned an elevated split token, check its linked token
        // and still enforce the exact non-elevated Medium-integrity check before accepting.
        let mut linked: RawHandle = null_mut();
        let mut len = 0u32;
        if unsafe {
            GetTokenInformation(
                user_tok.0,
                TOKEN_LINKED_TOKEN,
                (&mut linked as *mut RawHandle).cast(),
                size_of::<RawHandle>() as u32,
                &mut len,
            )
        } != 0
        {
            let linked_tok = Handle::new(linked).ok()?;
            let primary = duplicate_primary(linked_tok.0)?;
            if token_is_non_elevated_medium(&primary) {
                return Some(primary);
            }
        }
        None
    }

    enum ExecContext {
        DirectNonElevatedUser,
        DelegatedConsoleUser(Handle),
    }

    fn resolve_exec_context() -> Option<ExecContext> {
        let mut session = 0;
        let active_console = unsafe { WTSGetActiveConsoleSessionId() };
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0
            || session == 0
            || session != active_console
        {
            return None;
        }
        let mut token = null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        let token = Handle::new(token).ok()?;
        if token_is_non_elevated_medium(&token) {
            return Some(ExecContext::DirectNonElevatedUser);
        }
        if token_is_local_system(&token) {
            return console_user_non_elevated_token(active_console)
                .map(ExecContext::DelegatedConsoleUser);
        }
        None
    }

    pub(super) fn interactive() -> bool {
        resolve_exec_context().is_some()
    }

    fn user_profile_dir(token: &Handle) -> Option<PathBuf> {
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        if unsafe { GetUserProfileDirectoryW(token.0, buf.as_mut_ptr(), &mut len) } == 0 || len <= 1
        {
            return None;
        }
        let end = buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or((len - 1) as usize);
        if end == 0 {
            return None;
        }
        let dir = PathBuf::from(OsString::from_wide(&buf[..end]));
        dir.is_absolute().then_some(dir)
    }

    pub(super) fn scratch_parent_dir() -> PathBuf {
        if let Some(ExecContext::DelegatedConsoleUser(tok)) = resolve_exec_context() {
            if let Some(profile) = user_profile_dir(&tok) {
                let user_tmp = profile.join("AppData").join("Local").join("Temp");
                if user_tmp.is_dir() {
                    return user_tmp;
                }
            }
        }
        std::env::temp_dir()
    }

    fn to_wide_nul(s: &OsStr) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_wide().collect();
        v.push(0);
        v
    }

    pub(super) fn append_windows_quoted_arg(cmd: &mut Vec<u16>, arg: &OsStr) {
        const SPACE: u16 = b' ' as u16;
        const TAB: u16 = b'\t' as u16;
        const QUOTE: u16 = b'"' as u16;
        const BACKSLASH: u16 = b'\\' as u16;

        let wide: Vec<u16> = arg.encode_wide().collect();
        let needs_quotes = wide.is_empty()
            || wide
                .iter()
                .any(|&c| c == SPACE || c == TAB || c == QUOTE || c == b'\n' as u16);
        if !needs_quotes {
            cmd.extend_from_slice(&wide);
            return;
        }
        cmd.push(QUOTE);
        let mut backslashes = 0usize;
        for &c in &wide {
            if c == BACKSLASH {
                backslashes += 1;
            } else if c == QUOTE {
                cmd.extend(std::iter::repeat(BACKSLASH).take(backslashes * 2 + 1));
                cmd.push(QUOTE);
                backslashes = 0;
            } else {
                cmd.extend(std::iter::repeat(BACKSLASH).take(backslashes));
                cmd.push(c);
                backslashes = 0;
            }
        }
        cmd.extend(std::iter::repeat(BACKSLASH).take(backslashes * 2));
        cmd.push(QUOTE);
    }

    pub(super) fn build_windows_cmdline(program: &OsStr, args: &[OsString]) -> Vec<u16> {
        let mut out = Vec::new();
        append_windows_quoted_arg(&mut out, program);
        for arg in args {
            out.push(b' ' as u16);
            append_windows_quoted_arg(&mut out, arg.as_os_str());
        }
        out.push(0);
        out
    }

    fn build_user_environment(user_token: &Handle, cmd: &Command) -> io::Result<Vec<u16>> {
        let mut raw_env: *mut c_void = null_mut();
        if unsafe { CreateEnvironmentBlock(&mut raw_env, user_token.0, 0) } == 0
            || raw_env.is_null()
        {
            return Err(io::Error::last_os_error());
        }
        let mut entries: BTreeMap<String, (Vec<u16>, Vec<u16>)> = BTreeMap::new();
        unsafe {
            let mut ptr = raw_env as *const u16;
            while *ptr != 0 {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                // Skip leading '=' pseudo-entries when searching for the separator.
                let eq_pos = slice
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|(_, &c)| c == b'=' as u16)
                    .map(|(i, _)| i);
                if let Some(eq) = eq_pos {
                    let key_wide = slice[..eq].to_vec();
                    let val_wide = slice[eq + 1..].to_vec();
                    let norm_key = String::from_utf16_lossy(&key_wide).to_uppercase();
                    entries.insert(norm_key, (key_wide, val_wide));
                }
                ptr = ptr.add(len + 1);
            }
            DestroyEnvironmentBlock(raw_env);
        }

        if let Some(profile) = user_profile_dir(user_token) {
            let p_wide: Vec<u16> = profile.as_os_str().encode_wide().collect();
            entries
                .entry("USERPROFILE".into())
                .or_insert_with(|| ("USERPROFILE".encode_utf16().collect(), p_wide));
        }

        for (k, v_opt) in cmd.get_envs() {
            let key_wide: Vec<u16> = k.encode_wide().collect();
            let norm_key = String::from_utf16_lossy(&key_wide).to_uppercase();
            match v_opt {
                Some(v) => {
                    entries.insert(norm_key, (key_wide, v.encode_wide().collect()));
                }
                None => {
                    entries.remove(&norm_key);
                }
            }
        }

        let mut block = Vec::new();
        for (_, (k, v)) in entries {
            block.extend_from_slice(&k);
            block.push(b'=' as u16);
            block.extend_from_slice(&v);
            block.push(0);
        }
        block.push(0);
        Ok(block)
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

    fn spawn_as_delegated_user(
        user_token: Handle,
        cmd: &Command,
        job: &Handle,
        live: &impl Fn() -> bool,
    ) -> io::Result<RunningChild> {
        // Re-verify non-elevated Medium-integrity invariant immediately before launch.
        if !token_is_non_elevated_medium(&user_token) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "refusing to run assistant under elevated or service token",
            ));
        }

        let sa_inherit = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            security_descriptor: null_mut(),
            inherit_handle: 1,
        };

        let (mut raw_in_rd, mut raw_in_wr) = (null_mut(), null_mut());
        if unsafe {
            CreatePipe(
                &mut raw_in_rd,
                &mut raw_in_wr,
                (&sa_inherit as *const SecurityAttributes).cast(),
                0,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let stdin_rd = Handle::new(raw_in_rd)?;
        let stdin_wr = Handle::new(raw_in_wr)?;
        if unsafe { SetHandleInformation(stdin_wr.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }

        let (mut raw_out_rd, mut raw_out_wr) = (null_mut(), null_mut());
        if unsafe {
            CreatePipe(
                &mut raw_out_rd,
                &mut raw_out_wr,
                (&sa_inherit as *const SecurityAttributes).cast(),
                0,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let stdout_rd = Handle::new(raw_out_rd)?;
        let stdout_wr = Handle::new(raw_out_wr)?;
        if unsafe { SetHandleInformation(stdout_rd.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }

        let nul_wide = to_wide_nul(OsStr::new("NUL"));
        let stderr_nul = Handle::new(unsafe {
            CreateFileW(
                nul_wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &sa_inherit,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        })?;

        let app_wide = to_wide_nul(cmd.get_program());
        let args_vec: Vec<OsString> = cmd.get_args().map(OsStr::to_os_string).collect();
        let mut cmdline_wide = build_windows_cmdline(cmd.get_program(), &args_vec);
        let env_wide = build_user_environment(&user_token, cmd)?;

        let cwd_path = cmd
            .get_current_dir()
            .map(PathBuf::from)
            .or_else(|| user_profile_dir(&user_token));
        let cwd_wide = cwd_path.as_ref().map(|p| to_wide_nul(p.as_os_str()));

        let mut attr_size = 0usize;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut attr_size);
        }
        if attr_size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut attr_buf = vec![0usize; attr_size.div_ceil(size_of::<usize>())];
        if unsafe {
            InitializeProcThreadAttributeList(attr_buf.as_mut_ptr().cast(), 1, 0, &mut attr_size)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }

        struct AttrGuard(*mut c_void);
        impl Drop for AttrGuard {
            fn drop(&mut self) {
                unsafe { DeleteProcThreadAttributeList(self.0) };
            }
        }
        let _attr_guard = AttrGuard(attr_buf.as_mut_ptr().cast());

        let inherited_handles: [RawHandle; 3] = [stdin_rd.0, stdout_wr.0, stderr_nul.0];
        if unsafe {
            UpdateProcThreadAttribute(
                attr_buf.as_mut_ptr().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                inherited_handles.as_ptr().cast(),
                size_of_val(&inherited_handles),
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }

        let mut desktop_wide = to_wide_nul(OsStr::new("winsta0\\default"));
        let mut si_ex: StartupInfoExW = unsafe { zeroed() };
        si_ex.startup_info.cb = size_of::<StartupInfoExW>() as u32;
        si_ex.startup_info.desktop = desktop_wide.as_mut_ptr();
        si_ex.startup_info.flags = STARTF_USESTDHANDLES;
        si_ex.startup_info.std_input = stdin_rd.0;
        si_ex.startup_info.std_output = stdout_wr.0;
        si_ex.startup_info.std_error = stderr_nul.0;
        si_ex.attribute_list = attr_buf.as_mut_ptr().cast();

        let mut pi: ProcessInformation = unsafe { zeroed() };
        let created = unsafe {
            CreateProcessAsUserW(
                user_token.0,
                app_wide.as_ptr(),
                cmdline_wide.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                env_wide.as_ptr().cast(),
                cwd_wide.as_ref().map_or(null(), |w| w.as_ptr()),
                (&mut si_ex as *mut StartupInfoExW).cast(),
                &mut pi,
            )
        };
        if created == 0 {
            return Err(io::Error::last_os_error());
        }

        // Release child-side pipe ends in parent immediately so EOF propagates cleanly.
        drop(stdin_rd);
        drop(stdout_wr);
        drop(stderr_nul);

        let proc_handle = Handle::new(pi.process)?;
        let thread_handle = Handle::new(pi.thread)?;

        let setup = (|| {
            if unsafe { AssignProcessToJobObject(job.0, proc_handle.0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if !live() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if unsafe { ResumeThread(thread_handle.0) } != 1 {
                return Err(io::Error::other("could not start the job-owned user child"));
            }
            Ok(())
        })();
        drop(thread_handle);
        if let Err(err) = setup {
            unsafe {
                let _ = TerminateProcess(proc_handle.0, 1);
                let _ = WaitForSingleObject(proc_handle.0, 2000);
            }
            return Err(err);
        }

        Ok(RunningChild::UserToken {
            process: proc_handle,
            stdin: Some(stdin_wr.into_file()),
            stdout: Some(stdout_rd.into_file()),
            exit_code: None,
        })
    }

    pub(super) fn spawn(
        cmd: &mut Command,
        live: &impl Fn() -> bool,
    ) -> io::Result<(RunningChild, ProcessTree)> {
        let ctx = resolve_exec_context().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "interactive non-elevated console user unavailable",
            )
        })?;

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

        match ctx {
            ExecContext::DelegatedConsoleUser(user_token) => {
                let child = spawn_as_delegated_user(user_token, cmd, &job, live)?;
                Ok((child, ProcessTree { _job: job }))
            }
            ExecContext::DirectNonElevatedUser => {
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
                Ok((RunningChild::Std(child), ProcessTree { _job: job }))
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::{
        io::{self, Read, Write},
        os::unix::process::CommandExt,
        path::PathBuf,
        process::{Child, Command},
    };

    extern "C" {
        fn geteuid() -> u32;
        fn getuid() -> u32;
        fn getegid() -> u32;
        fn getgid() -> u32;
        fn kill(pid: i32, signal: i32) -> i32;
    }

    pub(super) struct RunningChild(Child);

    impl RunningChild {
        pub(super) fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
            self.0
                .stdin
                .take()
                .map(|s| Box::new(s) as Box<dyn Write + Send>)
        }
        pub(super) fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
            self.0
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Read + Send>)
        }
        pub(super) fn try_wait(&mut self) -> io::Result<Option<bool>> {
            self.0.try_wait().map(|opt| opt.map(|s| s.success()))
        }
        pub(super) fn kill_and_wait(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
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

    pub(super) fn scratch_parent_dir() -> PathBuf {
        std::env::temp_dir()
    }

    pub(super) fn spawn(
        cmd: &mut Command,
        live: &impl Fn() -> bool,
    ) -> io::Result<(RunningChild, ProcessTree)> {
        if !live() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let child = cmd.process_group(0).spawn()?;
        let group = ProcessTree(child.id() as i32);
        Ok((RunningChild(child), group))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::{
        io::{self, Read, Write},
        path::PathBuf,
        process::Command,
    };

    pub(super) struct RunningChild;

    impl RunningChild {
        pub(super) fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
            None
        }
        pub(super) fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
            None
        }
        pub(super) fn try_wait(&mut self) -> io::Result<Option<bool>> {
            Ok(None)
        }
        pub(super) fn kill_and_wait(&mut self) {}
    }

    pub(super) struct ProcessTree;

    pub(super) fn interactive() -> bool {
        false
    }

    pub(super) fn scratch_parent_dir() -> PathBuf {
        std::env::temp_dir()
    }

    pub(super) fn spawn(
        _: &mut Command,
        _: &impl Fn() -> bool,
    ) -> io::Result<(RunningChild, ProcessTree)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "assistant process control is unavailable on this platform",
        ))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::platform::build_windows_cmdline;
    use std::ffi::{c_void, OsStr, OsString};
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "shell32")]
    extern "system" {
        fn CommandLineToArgvW(cmd_line: *const u16, num_args: *mut i32) -> *mut *mut u16;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
    }

    #[test]
    fn windows_cmdline_quoting_roundtrips_codex_args_accurately() {
        let prog = OsStr::new(r"C:\Program Files\WindowsApps\OpenAI.Codex\app\resources\codex.exe");
        let args: Vec<OsString> = [
            "exec",
            "--ephemeral",
            "-c",
            "web_search=\"disabled\"",
            "",
            r#"path\with trailing\"#,
            r#"nested \"quote\" value"#,
            "-",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();

        let encoded = build_windows_cmdline(prog, &args);
        let mut argc = 0i32;
        let argv = unsafe { CommandLineToArgvW(encoded.as_ptr(), &mut argc) };
        assert!(!argv.is_null());
        let parsed: Vec<OsString> = unsafe {
            let slice = std::slice::from_raw_parts(argv, argc as usize);
            let out = slice
                .iter()
                .map(|&ptr| {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    OsString::from_wide(std::slice::from_raw_parts(ptr, len))
                })
                .collect();
            LocalFree(argv.cast());
            out
        };

        assert_eq!(parsed.len(), 1 + args.len());
        assert_eq!(parsed[0], prog);
        assert_eq!(&parsed[1..], args.as_slice());
    }
}
