//! Saved port forwards, one list per device.
//!
//! Each rule runs its own `ssh -L`. A rule that was on reconnects after the
//! network drops. Rules marked to start with the app keep trying until the
//! device answers.
use super::*;
use std::collections::HashSet;
use std::path::Path;

const FILE: &str = "port-forwards.json";
const EVENT: &str = "fastdesk-port-forwards";
const CONNECT_LIMIT: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub name: String,
    /// As seen from the remote device, so it can name a third machine there.
    pub remote_host: String,
    pub remote_port: u16,
    pub local_port: u16,
    /// "http", "https" or empty for anything a browser cannot open.
    pub scheme: String,
    pub auto_start: bool,
}

/// How to log in to a device. Empty fields are worked out automatically.
#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Access {
    /// Host name, IP or a name from the user's ssh config.
    pub host: String,
    pub user: String,
    pub port: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    access: Access,
    rules: Vec<Rule>,
}

/// Arguments that select the machine, ending with the destination.
type Target = Vec<String>;

/// What went wrong. The window words it, `detail` keeps what ssh printed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Problem {
    pub code: String,
    pub detail: String,
}

impl Problem {
    fn new(code: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct RuleView {
    #[serde(flatten)]
    rule: Rule,
    /// "off", "connecting", "on" or "retrying".
    state: &'static str,
    problem: Option<Problem>,
}

#[derive(Clone, Serialize)]
pub struct DeviceView {
    device: String,
    access: Access,
    rules: Vec<RuleView>,
}

type Devices = std::collections::BTreeMap<String, Saved>;
type Key = (String, String);

struct Tunnel {
    rule: Rule,
    child: Option<Child>,
    problem: Option<Problem>,
    log: Arc<Mutex<Vec<String>>>,
    connecting: bool,
    failures: u32,
    retry_at: Instant,
    /// Tells a slow attempt that the rule was stopped or changed meanwhile.
    turn: u64,
}

#[derive(Default)]
pub struct Forwards {
    rules: Mutex<Option<Devices>>,
    tunnels: Mutex<HashMap<Key, Tunnel>>,
    turns: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn path() -> PathBuf {
    workspace_config_path().with_file_name(FILE)
}

fn load(path: &Path) -> Result<Devices, String> {
    match fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| format!("无法读取端口转发规则: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Devices::new()),
        Err(e) => Err(format!("无法读取端口转发规则: {e}")),
    }
}

fn store(path: &Path, rules: &Devices) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("无法保存端口转发规则: {e}");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(fail)?;
    }
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    fs::write(
        &tmp,
        serde_json::to_vec_pretty(rules).map_err(|e| e.to_string())?,
    )
    .map_err(fail)?;
    fs::rename(&tmp, path).map_err(fail)
}

impl Forwards {
    /// Runs `f` on the saved rules and writes them back if it succeeds.
    fn edit<T>(&self, f: impl FnOnce(&mut Devices) -> Result<T, String>) -> Result<T, String> {
        let mut slot = lock(&self.rules);
        let mut next = match slot.as_ref() {
            Some(rules) => rules.clone(),
            None => load(&path())?,
        };
        let before = next.clone();
        let out = f(&mut next)?;
        if next != before {
            store(&path(), &next)?;
        }
        *slot = Some(next);
        Ok(out)
    }

    fn find(&self, key: &Key) -> Result<Rule, String> {
        self.edit(|rules| {
            rules
                .get(&key.0)
                .and_then(|d| d.rules.iter().find(|r| r.id == key.1))
                .cloned()
                .ok_or_else(|| "规则已不存在".into())
        })
    }

    fn drop_tunnel(&self, key: &Key) -> bool {
        let old = lock(&self.tunnels).remove(key);
        let Some(mut old) = old else { return false };
        end(&mut old.child);
        true
    }

    pub fn stop_all(&self) {
        for (_, mut t) in lock(&self.tunnels).drain() {
            end(&mut t.child);
        }
    }

    fn view(&self) -> Result<Vec<DeviceView>, String> {
        let rules = self.edit(|r| Ok(r.clone()))?;
        let tunnels = lock(&self.tunnels);
        Ok(rules
            .into_iter()
            .map(|(device, saved)| DeviceView {
                access: saved.access,
                rules: saved
                    .rules
                    .into_iter()
                    .map(|rule| {
                        let t = tunnels.get(&(device.clone(), rule.id.clone()));
                        RuleView {
                            state: match t {
                                None => "off",
                                Some(t) if t.child.is_some() => "on",
                                Some(t) if t.failures == 0 => "connecting",
                                Some(_) => "retrying",
                            },
                            problem: t.and_then(|t| t.problem.clone()),
                            rule,
                        }
                    })
                    .collect(),
                device,
            })
            .collect())
    }
}

fn end(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Safe to hand to ssh, where a leading dash is an option.
fn is_host(host: &str) -> bool {
    let named = (1..=253).contains(&host.len())
        && !host.starts_with('-')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    named || host.parse::<std::net::Ipv6Addr>().is_ok()
}

fn check(mut rule: Rule) -> Result<Rule, String> {
    rule.name = rule.name.trim().chars().take(48).collect();
    rule.remote_host = rule.remote_host.trim().to_string();
    if rule.remote_host.is_empty() {
        rule.remote_host = "127.0.0.1".into();
    }
    if !is_host(&rule.remote_host) {
        return Err("远端地址只能是主机名或 IP".into());
    }
    if rule.remote_port == 0 || rule.local_port == 0 {
        return Err("端口必须在 1 到 65535 之间".into());
    }
    if !matches!(rule.scheme.as_str(), "http" | "https" | "") {
        return Err("未知的服务类型".into());
    }
    Ok(rule)
}

fn forward_spec(rule: &Rule) -> String {
    let host = if rule.remote_host.contains(':') {
        format!("[{}]", rule.remote_host)
    } else {
        rule.remote_host.clone()
    };
    format!("127.0.0.1:{}:{host}:{}", rule.local_port, rule.remote_port)
}

fn retry_delay(failures: u32) -> Duration {
    Duration::from_secs((5 << failures.saturating_sub(1).min(4)).min(60))
}

/// ssh binds the local port only after it has logged in.
fn is_up(line: &str) -> bool {
    line.contains("Local forwarding listening on")
}

fn worth_keeping(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty()
        && ![
            "debug1:",
            "debug2:",
            "OpenSSH_",
            "Authenticated to",
            "Transferred:",
            "Bytes per second",
        ]
        .iter()
        .any(|p| line.starts_with(p))
}

fn explain(lines: &[String]) -> Problem {
    let detail = lines.join("\n");
    let has = |s: &str| detail.contains(s);
    let code = if has("Permission denied") || has("Too many authentication failures") {
        "auth"
    } else if has("REMOTE HOST IDENTIFICATION HAS CHANGED") || has("Host key verification failed") {
        "host_key"
    } else if has("Address already in use") || has("cannot listen to port") {
        "port_busy"
    } else if has("Connection refused") {
        "refused"
    } else if has("timed out") || has("No route to host") || has("unreachable") {
        "unreachable"
    } else {
        "other"
    };
    Problem::new(code, detail)
}

fn ssh() -> Command {
    let mut cmd = Command::new("ssh");
    cmd.args(["-o", "BatchMode=yes"])
        .args(["-o", "StrictHostKeyChecking=accept-new"])
        .args(["-o", "ConnectTimeout=5"])
        // A shared connection from the user's ssh config would own the forward
        // and outlive this process.
        .args(["-o", "ControlMaster=no", "-o", "ControlPath=none"])
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn spawn_failed(e: std::io::Error) -> Problem {
    let code = if e.kind() == std::io::ErrorKind::NotFound {
        "no_ssh"
    } else {
        "other"
    };
    Problem::new(code, e.to_string())
}

fn port_problem(port: u16) -> Option<Problem> {
    let e = TcpListener::bind(("127.0.0.1", port)).err()?;
    let code = if e.kind() == std::io::ErrorKind::PermissionDenied {
        "port_denied"
    } else {
        "port_busy"
    };
    Some(Problem::new(code, e.to_string()))
}

/// Starts ssh and waits until the local port accepts connections.
fn connect(target: &[String], rule: &Rule) -> Result<(Child, Arc<Mutex<Vec<String>>>), Problem> {
    if let Some(p) = port_problem(rule.local_port) {
        return Err(p);
    }
    let mut child = ssh()
        .args(["-v", "-N", "-o", "ExitOnForwardFailure=yes"])
        .args([
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
        ])
        .args(["-L", &forward_spec(rule)])
        .args(target)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(spawn_failed)?;
    let log = Arc::new(Mutex::new(Vec::new()));
    let up = Arc::new(AtomicBool::new(false));
    let reader = child.stderr.take().map(|err| {
        let (log, up) = (log.clone(), up.clone());
        // Keeps reading for as long as ssh runs, or it would block on a full pipe.
        std::thread::spawn(move || {
            for line in BufReader::new(err).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).trim_end().to_string();
                if is_up(&line) {
                    up.store(true, Ordering::Release);
                } else if worth_keeping(&line) {
                    let mut log = lock(&log);
                    if log.len() >= 12 {
                        log.remove(0);
                    }
                    log.push(line);
                }
            }
        })
    });
    let began = Instant::now();
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            if let Some(r) = reader {
                let _ = r.join();
            }
            let problem = explain(&lock(&log));
            return Err(problem);
        }
        if up.load(Ordering::Acquire) {
            lock(&log).clear();
            return Ok((child, log));
        }
        if began.elapsed() > CONNECT_LIMIT {
            end(&mut Some(child));
            return Err(Problem::new("unreachable", "timed out"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn destination(access: &Access, found: Option<&str>) -> Target {
    let mut args = Vec::new();
    if access.port != 0 {
        args.extend(["-p".to_string(), access.port.to_string()]);
    }
    let (found_user, found_host) = match found.and_then(|f| f.split_once('@')) {
        Some((user, host)) => (user, host),
        None => ("", ""),
    };
    let own_host = !access.host.is_empty();
    let host = if own_host { &access.host } else { found_host };
    // With an address of their own the user may rely on the ssh config for the name.
    let user = match (access.user.is_empty(), own_host) {
        (false, _) => &access.user,
        (true, false) => found_user,
        (true, true) => "",
    };
    args.push("--".into());
    args.push(if user.is_empty() {
        host.to_string()
    } else {
        format!("{user}@{host}")
    });
    args
}

async fn target_for(state: &AppState, device: &str) -> Result<Target, Problem> {
    let access = state
        .port_forwards
        .edit(|d| Ok(d.get(device).map(|s| s.access.clone()).unwrap_or_default()))
        .map_err(|e| Problem::new("other", e))?;
    if !access.host.is_empty() {
        return Ok(destination(&access, None));
    }
    let known = lock(&state.peer_catalog)
        .values()
        .find(|d| device_key(d) == device)
        .map(|d| (d.ip.clone(), d.endpoint_id.clone(), d.name.clone()));
    let Some((ip, endpoint, name)) = known else {
        return Err(Problem::new("offline", ""));
    };
    // The address in use can be the local end of a tunnel. Then the device's
    // own LAN or Tailscale address is looked up instead.
    let found = match resolve_ssh_target_async(state, &ip).await {
        Ok(found) => found,
        Err(_) => resolve_ssh_target_async(state, endpoint.as_deref().unwrap_or(&name))
            .await
            .map_err(|e| Problem::new("no_address", e))?,
    };
    Ok(destination(&access, Some(&found)))
}

/// Must match `deviceKey` in PortForwardPanel.tsx.
fn device_key(d: &PeerDevice) -> String {
    d.endpoint_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(&d.name)
        .to_lowercase()
}

fn changed(app: &AppHandle) {
    if let Ok(view) = app.state::<AppState>().port_forwards.view() {
        let _ = app.emit_to("main", EVENT, view);
    }
}

/// One attempt. Returns the problem if the tunnel is not up afterwards.
async fn attempt(app: &AppHandle, key: &Key, turn: u64) -> Option<Problem> {
    let state = app.state::<AppState>();
    let rule = lock(&state.port_forwards.tunnels)
        .get(key)
        .filter(|t| t.turn == turn)
        .map(|t| t.rule.clone())?;
    let result = match target_for(&state, &key.0).await {
        Ok(target) => tokio::task::spawn_blocking(move || connect(&target, &rule))
            .await
            .unwrap_or_else(|e| Err(Problem::new("other", e.to_string()))),
        Err(problem) => Err(problem),
    };
    let mut tunnels = lock(&state.port_forwards.tunnels);
    let current = tunnels.get_mut(key).filter(|t| t.turn == turn);
    match (current, result) {
        (Some(t), Ok((child, log))) => {
            t.connecting = false;
            t.child = Some(child);
            t.log = log;
            t.failures = 0;
            t.problem = None;
            None
        }
        (Some(t), Err(problem)) => {
            t.connecting = false;
            t.failures += 1;
            t.retry_at = Instant::now() + retry_delay(t.failures);
            t.problem = Some(problem.clone());
            Some(problem)
        }
        (None, Ok((child, _))) => {
            end(&mut Some(child));
            None
        }
        (None, Err(_)) => None,
    }
}

fn want(forwards: &Forwards, key: &Key, rule: Rule) -> u64 {
    forwards.drop_tunnel(key);
    let turn = forwards.turns.fetch_add(1, Ordering::Relaxed);
    lock(&forwards.tunnels).insert(
        key.clone(),
        Tunnel {
            rule,
            child: None,
            problem: None,
            log: Arc::default(),
            connecting: true,
            failures: 0,
            retry_at: Instant::now(),
            turn,
        },
    );
    turn
}

/// Ends the ssh of a saved rule that outlived a FastDesk that crashed or was
/// killed. It would hold the local port. The full forward argument has to match.
fn clear_leftover(rule: &Rule) {
    if port_problem(rule.local_port).is_none() {
        return;
    }
    let spec = forward_spec(rule);
    #[cfg(unix)]
    let mut cmd = {
        let pattern = format!(
            "^ssh .*ExitOnForwardFailure=yes .*-L {} ",
            spec.replace(['[', ']', '.'], ".")
        );
        let mut cmd = Command::new("pkill");
        cmd.args(["-f", "--", &pattern]);
        cmd
    };
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("powershell.exe");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .env("FD_SPEC", format!("-L {spec} "))
            .args(["-NoProfile", "-Command"])
            .arg("Get-CimInstance Win32_Process -Filter \"Name='ssh.exe'\" | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($env:FD_SPEC) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }");
        cmd
    };
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Reconnects tunnels that dropped and starts the automatic ones.
pub async fn watch(app: AppHandle) {
    let state = app.state::<AppState>();
    let saved: Vec<Rule> = state
        .port_forwards
        .edit(|d| Ok(d.values().flat_map(|s| s.rules.clone()).collect()))
        .unwrap_or_default();
    let _ = tokio::task::spawn_blocking(move || saved.iter().for_each(clear_leftover)).await;
    let auto = state.port_forwards.edit(|rules| {
        Ok(rules
            .iter()
            .flat_map(|(d, saved)| saved.rules.iter().map(move |r| (d.clone(), r.clone())))
            .filter(|(_, r)| r.auto_start)
            .collect::<Vec<_>>())
    });
    for (device, rule) in auto.unwrap_or_default() {
        let key = (device, rule.id.clone());
        want(&state.port_forwards, &key, rule);
        if let Some(t) = lock(&state.port_forwards.tunnels).get_mut(&key) {
            t.connecting = false;
            // Leaves time to find the devices first.
            t.retry_at = Instant::now() + Duration::from_secs(4);
        }
    }
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if state.exiting.load(Ordering::Acquire) {
            state.port_forwards.stop_all();
            return;
        }
        let mut dropped = false;
        let mut due = Vec::new();
        for (key, t) in lock(&state.port_forwards.tunnels).iter_mut() {
            if let Some(child) = t.child.as_mut() {
                if matches!(child.try_wait(), Ok(None)) {
                    continue;
                }
                t.child = None;
                t.failures = 1;
                t.retry_at = Instant::now() + Duration::from_secs(1);
                t.problem = Some(explain(&lock(&t.log)));
                dropped = true;
            } else if !t.connecting && t.retry_at <= Instant::now() {
                t.connecting = true;
                due.push((key.clone(), t.turn));
            }
        }
        if dropped {
            changed(&app);
        }
        for (key, turn) in due {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                attempt(&app, &key, turn).await;
                changed(&app);
            });
        }
    }
}

#[tauri::command]
pub fn list_port_forwards(state: State<'_, AppState>) -> Result<Vec<DeviceView>, String> {
    state.port_forwards.view()
}

#[tauri::command]
pub async fn save_port_forward(
    app: AppHandle,
    state: State<'_, AppState>,
    device: String,
    rule: Rule,
) -> Result<Vec<DeviceView>, String> {
    let mut rule = check(rule)?;
    if rule.id.is_empty() {
        rule.id = generate_hex_secret(8);
    }
    let key = (device, rule.id.clone());
    let before = state.port_forwards.edit(|rules| {
        let list = &mut rules.entry(key.0.clone()).or_default().rules;
        if let Some(old) = list.iter_mut().find(|r| r.id == rule.id) {
            return Ok(Some(std::mem::replace(old, rule.clone())));
        }
        if list.len() >= 64 {
            return Err("每台设备最多保存 64 条规则".into());
        }
        list.push(rule.clone());
        Ok(None)
    })?;
    let route = |r: &Rule| (r.remote_host.clone(), r.remote_port, r.local_port);
    let moved = before.is_some_and(|old| route(&old) != route(&rule));
    if moved && lock(&state.port_forwards.tunnels).contains_key(&key) {
        let turn = want(&state.port_forwards, &key, rule);
        attempt(&app, &key, turn).await;
    }
    changed(&app);
    state.port_forwards.view()
}

#[tauri::command]
pub fn save_forward_access(
    app: AppHandle,
    state: State<'_, AppState>,
    device: String,
    access: Access,
) -> Result<Vec<DeviceView>, String> {
    let access = Access {
        host: access.host.trim().into(),
        user: access.user.trim().into(),
        port: access.port,
    };
    if !access.host.is_empty() && !is_host(&access.host) {
        return Err("地址只能是主机名或 IP".into());
    }
    if !access.user.is_empty() && sanitize_ssh_user(&access.user).is_none() {
        return Err("用户名含有不支持的字符".into());
    }
    let turned = state.port_forwards.edit(|devices| {
        let saved = devices.entry(device.clone()).or_default();
        let turned = saved.access != access;
        saved.access = access;
        Ok(turned)
    })?;
    if turned {
        // Rules that are on log in again with the new settings.
        for (key, t) in lock(&state.port_forwards.tunnels).iter_mut() {
            if key.0 == device && !t.connecting {
                end(&mut t.child);
                t.failures = 0;
                t.problem = None;
                t.retry_at = Instant::now();
            }
        }
        changed(&app);
    }
    state.port_forwards.view()
}

#[tauri::command]
pub fn delete_port_forward(
    state: State<'_, AppState>,
    device: String,
    id: String,
) -> Result<Vec<DeviceView>, String> {
    state.port_forwards.edit(|rules| {
        if let Some(saved) = rules.get_mut(&device) {
            saved.rules.retain(|r| r.id != id);
        }
        Ok(())
    })?;
    state.port_forwards.drop_tunnel(&(device, id));
    state.port_forwards.view()
}

/// The first attempt answers the user directly. A rule that cannot start is
/// left off with its reason instead of retrying behind their back.
#[tauri::command]
pub async fn start_port_forward(
    app: AppHandle,
    state: State<'_, AppState>,
    device: String,
    id: String,
) -> Result<Option<Problem>, String> {
    let key = (device, id);
    let rule = state.port_forwards.find(&key)?;
    let turn = want(&state.port_forwards, &key, rule);
    changed(&app);
    let problem = attempt(&app, &key, turn).await;
    if problem.is_some() {
        let mut tunnels = lock(&state.port_forwards.tunnels);
        if tunnels.get(&key).is_some_and(|t| t.turn == turn) {
            tunnels.remove(&key);
        }
    }
    changed(&app);
    Ok(problem)
}

#[tauri::command]
pub fn stop_port_forward(
    state: State<'_, AppState>,
    device: String,
    id: String,
) -> Result<Vec<DeviceView>, String> {
    state.port_forwards.drop_tunnel(&(device, id));
    state.port_forwards.view()
}

/// A local port that is free now and not used by another rule.
#[tauri::command]
pub fn suggest_local_port(state: State<'_, AppState>, remote_port: u16) -> Result<u16, String> {
    let taken: HashSet<u16> = state.port_forwards.edit(|rules| {
        Ok(rules
            .values()
            .flat_map(|d| &d.rules)
            .map(|r| r.local_port)
            .collect())
    })?;
    let free = |p: &u16| *p >= 1024 && !taken.contains(p) && port_problem(*p).is_none();
    let near = [Some(remote_port), remote_port.checked_add(10000)];
    if let Some(p) = near.into_iter().flatten().find(free) {
        return Ok(p);
    }
    (20000..60000)
        .find(free)
        .ok_or_else(|| "没有可用的本机端口".into())
}

/// Ports in LISTEN state from `netstat -an` (Windows, macOS, Linux) or `ss -ltn`.
fn listening(text: &str) -> Vec<u16> {
    let mut ports: Vec<u16> = text
        .lines()
        .filter(|l| l.contains("LISTEN"))
        .filter_map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            // Windows: TCP local remote state. ss: state recv send local remote.
            // The rest: proto recv send local remote state.
            let at = match *words.first()? {
                "TCP" => 1,
                _ => 3,
            };
            words.get(at)?.rsplit([':', '.']).next()?.parse().ok()
        })
        // System services and FastDesk itself are never what the user looks for.
        .filter(|p| !matches!(p, 0 | 135 | 139 | 445 | 5040 | 27995 | 37989) && *p < 49152)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

#[tauri::command]
pub async fn scan_remote_ports(
    state: State<'_, AppState>,
    device: String,
) -> Result<Vec<u16>, Problem> {
    let target = target_for(&state, &device).await?;
    tokio::task::spawn_blocking(move || {
        for command in ["netstat -an", "ss -ltn"] {
            let out = ssh()
                .args(["-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=2"])
                .args(&target)
                .arg(command)
                .output()
                .map_err(spawn_failed)?;
            // 255 is ssh's own failure. Anything else came from the command.
            if out.status.code() == Some(255) {
                let lines: Vec<String> = String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .filter(|l| worth_keeping(l))
                    .map(str::to_string)
                    .collect();
                return Err(explain(&lines));
            }
            let ports = listening(&String::from_utf8_lossy(&out.stdout));
            if !ports.is_empty() {
                return Ok(ports);
            }
        }
        Ok(Vec::new())
    })
    .await
    .map_err(|e| Problem::new("other", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> Rule {
        Rule {
            remote_port: 8888,
            local_port: 18888,
            ..Default::default()
        }
    }

    #[test]
    fn rules_are_checked_before_they_reach_ssh() {
        assert_eq!(check(rule()).unwrap().remote_host, "127.0.0.1");
        for host in ["-oProxyCommand=x", "a b", "nas:22", "a;b", "$(x)"] {
            let bad = Rule {
                remote_host: host.into(),
                ..rule()
            };
            assert!(check(bad).is_err(), "{host}");
        }
        for (remote_port, local_port) in [(0, 1), (1, 0)] {
            assert!(check(Rule {
                remote_port,
                local_port,
                ..rule()
            })
            .is_err());
        }
        let v6 = Rule {
            remote_host: "fd00::5".into(),
            ..rule()
        };
        assert_eq!(
            forward_spec(&check(v6).unwrap()),
            "127.0.0.1:18888:[fd00::5]:8888"
        );
    }

    #[test]
    fn each_device_can_log_in_its_own_way() {
        let access = |host: &str, user: &str, port| Access {
            host: host.into(),
            user: user.into(),
            port,
        };
        let found = Some("alex@10.0.0.2");
        assert_eq!(
            destination(&access("", "", 0), found),
            ["--", "alex@10.0.0.2"]
        );
        assert_eq!(
            destination(&access("", "root", 2222), found),
            ["-p", "2222", "--", "root@10.0.0.2"]
        );
        // A name from the ssh config brings its own user.
        assert_eq!(
            destination(&access("studio", "", 0), found),
            ["--", "studio"]
        );
        assert!(!is_host("-oProxyCommand=x") && !is_host("a b") && !is_host(""));
    }

    #[test]
    fn rules_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("fd-forwards-{}", generate_hex_secret(8)));
        let file = dir.join(FILE);
        assert!(load(&file).unwrap().is_empty());
        let rules = Devices::from([(
            "studio".to_string(),
            Saved {
                rules: vec![rule()],
                ..Default::default()
            },
        )]);
        store(&file, &rules).unwrap();
        assert_eq!(load(&file).unwrap(), rules);
        // A damaged file is reported, never replaced by an empty list.
        fs::write(&file, "{").unwrap();
        assert!(load(&file).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ssh_output_becomes_a_reason() {
        let code = |s: &str| explain(&[s.to_string()]).code;
        assert_eq!(code("a@b: Permission denied (publickey)."), "auth");
        assert_eq!(
            code("connect to host b port 22: Connection refused"),
            "refused"
        );
        assert_eq!(
            code("connect to host b port 22: Operation timed out"),
            "unreachable"
        );
        assert_eq!(code("Host key verification failed."), "host_key");
        assert_eq!(
            code("bind [127.0.0.1]:80: Address already in use"),
            "port_busy"
        );
        assert_eq!(code("something new"), "other");
        assert!(is_up(
            "debug1: Local forwarding listening on 127.0.0.1 port 18888."
        ));
        assert!(!worth_keeping("debug1: Connecting to b"));
        assert!(worth_keeping("a@b: Permission denied (publickey)."));
    }

    #[test]
    fn retries_slow_down_to_once_a_minute() {
        let waits: Vec<u64> = (1..7).map(|n| retry_delay(n).as_secs()).collect();
        assert_eq!(waits, [5, 10, 20, 40, 60, 60]);
    }

    #[test]
    fn listening_ports_are_read_on_every_system() {
        let windows = "  TCP    0.0.0.0:135     0.0.0.0:0   LISTENING\r\n  TCP    127.0.0.1:8888  0.0.0.0:0   LISTENING\r\n  TCP    [::]:3389       [::]:0      LISTENING\r\n  TCP    10.0.0.2:50000  1.1.1.1:443 ESTABLISHED\r\n";
        assert_eq!(listening(windows), [3389, 8888]);
        let mac = "tcp4 0 0 127.0.0.1.8888 *.* LISTEN\ntcp6 0 0 *.5900 *.* LISTEN\ntcp4 0 0 10.0.0.2.51000 1.1.1.1.443 ESTABLISHED\n";
        assert_eq!(listening(mac), [5900, 8888]);
        let linux = "tcp 0 0 0.0.0.0:22 0.0.0.0:* LISTEN\nLISTEN 0 128 127.0.0.1:6006 0.0.0.0:*\nLISTEN 0 128 [::1]:6006 [::]:*\n";
        assert_eq!(listening(linux), [22, 6006]);
    }

    /// Set FD_SSH_TARGET to a machine that accepts your key, and FD_SSH_PORT
    /// to a TCP port open on it.
    #[test]
    #[ignore]
    fn forwards_through_a_real_host() {
        let name = std::env::var("FD_SSH_TARGET").unwrap();
        let access = Access {
            host: name,
            ..Default::default()
        };
        let target = destination(&access, None);
        let live = Rule {
            remote_host: "127.0.0.1".into(),
            remote_port: std::env::var("FD_SSH_PORT").unwrap().parse().unwrap(),
            local_port: 28222,
            ..Default::default()
        };
        let began = Instant::now();
        let (child, _) = connect(&target, &live).unwrap();
        eprintln!("up after {:?}", began.elapsed());
        TcpStream::connect(("127.0.0.1", 28222)).unwrap();
        assert_eq!(connect(&target, &live).unwrap_err().code, "port_busy");
        end(&mut Some(child));
        assert!(port_problem(28222).is_none());
        let stranger = Access {
            user: "nobody-here".into(),
            ..access
        };
        let bad = destination(&stranger, None);
        assert_eq!(connect(&bad, &live).unwrap_err().code, "auth");
    }
}
