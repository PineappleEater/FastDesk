//! The assistant lives on the host and is owned by one authenticated primary
//! connection. The phone only supplies intent, takeover and one-use decisions.
mod mcp;
mod process;
mod tools;

use fastdesk_core_proto::session::AgentSession;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};

pub(super) use mcp::{bridge, stdio};

type Live = Arc<dyn Fn() -> bool + Send + Sync>;
static ACTIVE: Mutex<Option<Weak<Phone>>> = Mutex::new(None);

#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
struct Step {
    name: String,
    arguments: Value,
}
#[derive(Deserialize)]
struct Plan {
    message: String,
    #[serde(default)]
    steps: VecDeque<Step>,
}

enum Review {
    Step(Step),
    Task,
}

#[derive(Default)]
struct Job {
    id: String,
    state: &'static str,
    message: String,
    intent: Value,
    focus: Option<Value>,
    steps: VecDeque<Step>,
    pending: Option<Review>,
    task_granted: bool,
    presenting: Option<Instant>,
    busy: bool,
    external: bool,
    last_poll: Option<Instant>,
    generation: u64,
    approval_deadline: Option<Instant>,
    last_stop: u64,
    task: String,
    target: Option<Vec<usize>>,
    original_focus: Option<Vec<usize>>,
}

impl Job {
    fn snapshot(&self) -> Value {
        let mut v = json!({"id":self.id,"message":self.message,"state":self.state});
        if let Some(focus) = &self.focus {
            v["focus"] = focus.clone();
        }
        if let Some(review) = &self.pending {
            v["confirmation"] = Value::String(match review {
                Review::Step(step) => tools::explain(step),
                Review::Task => {
                    let scope = if self.external {
                        "本次任务由电脑助手决定点击和输入，可多次运行 cargo test 或 cargo check。"
                            .to_owned()
                    } else {
                        // Only describe host-validated actions. Never put a model's
                        // labels or arbitrary text into the permission summary.
                        let count =
                            |name: &str| self.steps.iter().filter(|s| s.name == name).count();
                        let commands = |command: &str| {
                            self.steps
                                .iter()
                                .filter(|s| {
                                    s.name == "run_terminal" && s.arguments["command"] == command
                                })
                                .count()
                        };
                        format!("本次计划含 {} 步。点击 {} 次，输入 {} 次，cargo test {} 次，cargo check {} 次。", self.steps.len(), count("click"), count("type_text"), commands("cargo test"), commands("cargo check"))
                    };
                    format!("{scope}可能发送消息、删除或覆盖内容、执行项目代码。授权后不再逐项询问。触屏即暂停并撤销授权。")
                }
            });
        }
        v
    }

    fn review(&mut self, review: Review) {
        self.id = new_id();
        self.approval_deadline = Some(Instant::now() + Duration::from_secs(30));
        self.pending = Some(review);
        self.state = "confirm";
        self.message = "请核对授权范围".into();
    }

    fn pause(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.busy = false;
        self.approval_deadline = None;
        self.target = None;
        self.task_granted = false;
        if let Some(Review::Step(step)) = self.pending.take() {
            self.steps.push_front(step);
        }
        if self.external {
            // An MCP call queued before takeover must not run on resume.
            self.steps.clear();
            self.task = new_id();
        }
        self.presenting = None;
        self.state = "paused";
        self.focus = None;
        self.message = "已暂停，已交回手动控制".into();
    }

    fn current(&self, generation: u64) -> bool {
        self.state == "running"
            && self.generation == generation
            && self
                .last_poll
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }
}

struct Phone {
    live: Live,
    revoked: AtomicBool,
    task_review: bool,
    cli: Option<std::ffi::OsString>,
    job: Mutex<Job>,
}

struct Session(Arc<Phone>);
impl Drop for Session {
    fn drop(&mut self) {
        self.0.revoke();
    }
}

fn new_id() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

pub(super) fn open(peer: &str, live: Live) -> Option<Box<dyn AgentSession>> {
    // Workspace membership alone is insufficient. Match the QUIC identity
    // explicitly authorized on this host. Services must not run user tools.
    if peer.len() != 64
        || !peer.bytes().all(|c| c.is_ascii_hexdigit())
        || std::env::var("FASTDESK_AGENT_PEER").ok()?.trim() != peer
        || !process::interactive()
        || !live()
    {
        return None;
    }
    register(
        live,
        std::env::var("FASTDESK_AGENT_REVIEW").as_deref() == Ok("task"),
        std::env::var_os("FASTDESK_AGENT_CLI").filter(|s| !s.is_empty()),
    )
}

#[cfg(windows)]
pub(super) fn interactive() -> bool {
    process::interactive()
}

#[cfg(windows)]
pub(super) fn open_user(
    dir: &std::path::Path,
    namespace: &str,
    peer: &str,
    live: Live,
) -> Option<Box<dyn AgentSession>> {
    use fastdesk_p2p::user_assistant::{codex_bin, Enrollment};
    let root = dir.to_owned();
    let grant = Enrollment::read(&root, namespace)?;
    if grant.peer != peer || !process::interactive() || !live() {
        return None;
    }
    let cli = match grant.mode.as_str() {
        "codex" => Some(codex_bin()?.into_os_string()),
        "mcp" => None,
        _ => return None,
    };
    let task_review = grant.review == "task";
    let valid = Arc::new(move || live() && process::interactive() && grant.current(&root));
    register(valid, task_review, cli)
}

fn register(
    live: Live,
    task_review: bool,
    cli: Option<std::ffi::OsString>,
) -> Option<Box<dyn AgentSession>> {
    let phone = Arc::new(Phone {
        live,
        revoked: AtomicBool::new(false),
        task_review,
        cli,
        job: Mutex::default(),
    });
    let mut active = ACTIVE.lock().ok()?;
    if let Some(old) = active.as_ref().and_then(Weak::upgrade) {
        old.revoke();
    }
    *active = Some(Arc::downgrade(&phone));
    Some(Box::new(Session(phone)))
}

impl Phone {
    fn connected(&self) -> bool {
        if self.revoked.load(Ordering::Acquire) {
            return false;
        }
        if !(self.live)() {
            self.revoked.store(true, Ordering::Release);
            return false;
        }
        true
    }

    fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
        self.lock().pause();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Job> {
        self.job.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn active(&self, generation: u64) -> bool {
        self.connected() && self.lock().current(generation)
    }

    fn begin(self: &Arc<Self>, request: Value) -> Value {
        let text = request["text"].as_str().unwrap_or("").trim();
        if text.is_empty()
            || text.len() > 8192
            || request["quote"].as_str().unwrap_or("").len() > 16384
        {
            return json!({"error":"请输入简短的指令"});
        }
        let mut job = self.lock();
        let generation = job.generation.wrapping_add(1);
        let intent = json!({"text":text,"quote":request["quote"].as_str(),"x":request["x"].as_f64(),"y":request["y"].as_f64()});
        let cli = self.cli.clone();
        // Planning can take seconds. Never adopt the foreground window from a later poll.
        let original_focus = cli.as_ref().and_then(|_| {
            tools::target(&Step {
                name: "type_text".into(),
                arguments: json!({}),
            })
        });
        *job = Job {
            id: new_id(),
            task: new_id(),
            state: if cli.is_some() { "thinking" } else { "ready" },
            message: if cli.is_some() {
                "正在分析…"
            } else {
                "已准备好。开始后，本机助手可以读取指令并执行。"
            }
            .into(),
            intent: intent.clone(),
            external: cli.is_none(),
            original_focus,
            generation,
            ..Default::default()
        };
        if let Some(executable) = cli {
            let phone = Arc::clone(self);
            std::thread::spawn(move || {
                let valid = || phone.connected() && phone.lock().generation == generation;
                let result = tools::plan(executable, intent, valid);
                let mut job = phone.lock();
                if job.generation != generation {
                    return;
                }
                match result {
                    Ok(plan) => {
                        job.state = if plan.steps.is_empty() {
                            "done"
                        } else {
                            "ready"
                        };
                        job.message = plan.message;
                        job.steps = plan.steps;
                    }
                    Err(message) => {
                        job.state = "done";
                        job.message = message;
                    }
                }
            });
        }
        job.snapshot()
    }

    fn execute(self: &Arc<Self>, job: &mut Job, step: Step) {
        let phone = Arc::clone(self);
        let generation = job.generation;
        let target = job.target.take();
        job.busy = true;
        job.state = "running";
        job.message = "正在执行".into();
        std::thread::spawn(move || {
            let result = tools::perform(&step, target.as_deref(), || phone.active(generation));
            let mut job = phone.lock();
            if job.generation != generation {
                return;
            }
            job.busy = false;
            match result {
                Ok(value) => {
                    job.message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("操作完成")
                        .chars()
                        .take(1024)
                        .collect();
                    if !job.external && job.steps.is_empty() {
                        job.task_granted = false;
                        job.state = "done";
                    }
                }
                Err(e) => {
                    job.pause();
                    job.message = e;
                }
            }
        });
    }

    // A poll first presents the next target, then permits one step. Losing
    // foreground or the network stops advancement even if pause never arrives.
    fn advance(self: &Arc<Self>, job: &mut Job) {
        if job.state != "running" || job.busy {
            return;
        }
        let Some(step) = job.steps.front() else {
            if !job.external {
                job.task_granted = false;
                job.state = "done";
            }
            return;
        };
        if job.presenting.is_none() {
            let mut focus = tools::focus(step);
            if tools::confirm(step) {
                // MCP already bound the target when it accepted the operation.
                // Never refresh an approval just because a different app gained focus.
                if !job.external {
                    job.target = if step.name == "type_text" {
                        job.original_focus.clone()
                    } else {
                        tools::target(step)
                    };
                }
                focus["requires_confirm"] = json!(!job.task_granted);
            }
            job.focus = Some(focus);
            job.presenting = Some(Instant::now());
            return;
        }
        if job
            .presenting
            .is_some_and(|at| at.elapsed() < Duration::from_millis(180))
        {
            return;
        }
        job.presenting = None;
        let step = job.steps.pop_front().unwrap();
        if tools::confirm(&step) && !job.task_granted {
            job.review(Review::Step(step));
        } else {
            self.execute(job, step);
        }
    }
}

impl AgentSession for Session {
    fn interrupt(&self, seq: u64) {
        let mut job = self.0.lock();
        if seq > 0 && seq <= job.last_stop {
            return;
        }
        job.last_stop = job.last_stop.max(seq);
        if matches!(job.state, "running" | "confirm" | "thinking")
            || (seq > 0 && job.state == "ready")
        {
            job.pause();
        }
    }
    fn dispatch(&self, request: Value) -> Value {
        let phone = &self.0;
        if !phone.connected() {
            return json!({"error":"连接已结束"});
        }
        let action = request["action"].as_str().unwrap_or("");
        if action == "ask" {
            return phone.begin(request);
        }
        let mut job = phone.lock();
        if job.id.is_empty() {
            return json!({"error":"请先输入指令"});
        }
        // Takeover must also interrupt a decision card in flight, whose new
        // single-use id may not yet be visible on the phone.
        let seq = request["_seq"].as_u64().unwrap_or(0);
        if action == "pause" {
            job.last_stop = job.last_stop.max(seq);
            if job.state != "done" {
                job.pause();
                job.id = new_id();
            }
            return job.snapshot();
        }
        if seq > 0 && seq <= job.last_stop && matches!(action, "start" | "allow") {
            return job.snapshot();
        }
        if job.state == "confirm"
            && !matches!(action, "cancel" | "manual")
            && job.approval_deadline.is_none_or(|t| Instant::now() > t)
        {
            job.pause();
            job.message = "确认已过期，请重新开始".into();
            return job.snapshot();
        }
        if action != "cancel" && request["id"].as_str() != Some(&job.id) {
            return json!({"error":"操作已过期"});
        }
        if job.state == "running"
            && !matches!(action, "cancel" | "manual")
            && job
                .last_poll
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(3))
        {
            job.pause();
            return job.snapshot();
        }
        match action {
            "cancel" | "manual" => {
                job.pause();
                job.steps.clear();
                job.intent = Value::Null;
                job.state = "done";
                job.message = if action == "manual" {
                    "请直接在画面上操作"
                } else {
                    "已取消"
                }
                .into();
            }
            "start" if matches!(job.state, "ready" | "paused") => {
                if phone.task_review && (job.external || job.steps.iter().any(tools::confirm)) {
                    job.review(Review::Task);
                } else {
                    job.state = "running";
                    job.last_poll = Some(Instant::now());
                    phone.advance(&mut job);
                }
            }
            "poll" => {
                job.last_poll = Some(Instant::now());
                phone.advance(&mut job);
            }
            "allow" if job.state == "confirm" => {
                let Some(review) = job.pending.take() else {
                    return json!({"error":"操作已过期"});
                };
                job.id = new_id();
                job.approval_deadline = None;
                job.last_poll = Some(Instant::now());
                job.focus = None;
                match review {
                    Review::Step(step) => phone.execute(&mut job, step),
                    Review::Task => {
                        job.task_granted = true;
                        job.state = "running";
                        job.message = "正在执行，触屏可接管".into();
                        phone.advance(&mut job);
                    }
                }
            }
            _ => return json!({"error":"当前无法执行这一步"}),
        }
        job.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        session_with_review(false)
    }

    fn session_with_review(task_review: bool) -> Session {
        let phone = Arc::new(Phone {
            live: Arc::new(|| true),
            revoked: AtomicBool::new(false),
            task_review,
            cli: None,
            job: Mutex::default(),
        });
        *phone.lock() = Job {
            id: new_id(),
            state: "ready",
            message: "分析完成".into(),
            ..Default::default()
        };
        Session(phone)
    }

    fn step(name: &str, args: Value) -> Step {
        Step {
            name: name.into(),
            arguments: args,
        }
    }

    #[test]
    fn one_task_decision_covers_the_plan_and_is_revoked_on_takeover() {
        let s = session_with_review(true);
        let id = s.0.lock().id.clone();
        s.0.lock().steps.extend([
            step("click", json!({"x":0.5,"y":0.25})),
            step("type_text", json!({"text":"test"})),
            step("run_terminal", json!({"command":"cargo test"})),
        ]);
        let card = s.dispatch(json!({"id":id,"action":"start"}));
        assert_eq!(card["state"], "confirm");
        assert!(card["confirmation"].as_str().unwrap().contains("3 步"));
        assert_ne!(card["id"], id);
        assert!(s.dispatch(json!({"id":id,"action":"allow"}))["error"].is_string());
        let started = s.dispatch(json!({"id":card["id"],"action":"allow"}));
        assert_eq!(started["state"], "running");
        assert_eq!(started["focus"]["requires_confirm"], false);
        assert!(s.0.lock().task_granted);
        assert!(s.dispatch(json!({"id":card["id"],"action":"allow"}))["error"].is_string());
        // Pause before executing any real input.
        let paused = s.dispatch(json!({"action":"pause"}));
        assert!(!s.0.lock().task_granted);
        let next = s.dispatch(json!({"action":"start","id":paused["id"]}));
        assert_eq!(next["state"], "confirm");
        s.0.lock().approval_deadline = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(
            s.dispatch(json!({"id":next["id"],"action":"allow"}))["state"],
            "paused"
        );
        assert!(!s.0.lock().task_granted);
    }

    #[test]
    fn cancellation_remains_final_after_a_review_expires() {
        for action in ["manual", "cancel"] {
            let s = session_with_review(true);
            let id = s.0.lock().id.clone();
            s.0.lock()
                .steps
                .push_back(step("run_terminal", json!({"command":"cargo check"})));
            let card = s.dispatch(json!({"id":id,"action":"start"}));
            assert!(card["confirmation"]
                .as_str()
                .unwrap()
                .contains("cargo check 1 次"));
            s.0.lock().approval_deadline = Some(Instant::now() - Duration::from_secs(1));
            assert_eq!(
                s.dispatch(json!({"id":card["id"],"action":action}))["state"],
                "done"
            );
            assert!(s.0.lock().steps.is_empty());
            assert!(!s.0.lock().task_granted);
        }
    }

    #[test]
    fn task_review_does_not_prompt_for_a_read_only_plan() {
        let s = session_with_review(true);
        let id = s.0.lock().id.clone();
        s.0.lock().steps.push_back(step("list_windows", json!({})));
        let start = s.dispatch(json!({"id":id,"action":"start"}));
        assert_eq!(start["state"], "running");
        assert!(!s.0.lock().task_granted);
        assert!(start.get("confirmation").is_none());
    }

    #[test]
    fn task_mcp_cannot_replay_queued_inputs_or_resume_a_replaced_connection() {
        let s = session_with_review(true);
        let id = s.0.lock().id.clone();
        {
            let mut job = s.0.lock();
            job.external = true;
            job.task = new_id();
        }
        let request = || mcp::invoke_on(&s.0, step("phone_task", json!({})));
        let card = s.dispatch(json!({"id":id,"action":"start"}));
        assert_eq!(card["state"], "confirm");
        assert!(request().is_err());
        let started = s.dispatch(json!({"action":"allow","id":card["id"]}));
        let token = request().unwrap()["task"].clone();
        let command = || {
            step(
                "run_terminal",
                json!({"command":"cargo check","task":token}),
            )
        };
        let queued = mcp::invoke_on(&s.0, command()).unwrap();
        assert_eq!(queued["status"], "queued");
        assert_eq!(queued["completed"], false);
        assert_eq!(s.0.lock().target, Some(Vec::new()));
        // Stand in for a snapshot that differs from what a fresh lookup would return.
        // Presentation must preserve it so the execution-time check can reject it.
        s.0.lock().target = Some(vec![42]);
        let focus = s.dispatch(json!({"id":started["id"],"action":"poll"}));
        assert_eq!(s.0.lock().target, Some(vec![42]));
        assert_eq!(focus["focus"]["requires_confirm"], false);
        s.interrupt(10);
        assert!(s.0.lock().steps.is_empty());
        assert!(request().is_err());
        let paused = s.dispatch(json!({"action":"pause","_seq":10}));
        let again = s.dispatch(json!({"action":"start","id":paused["id"],"_seq":11}));
        s.dispatch(json!({"action":"allow","id":again["id"],"_seq":12}));
        assert_ne!(token, request().unwrap()["task"]);
        assert!(mcp::invoke_on(&s.0, command()).is_err());
        s.0.revoke();
        assert!(!s.0.lock().task_granted);
        assert!(request().is_err());
        assert!(s.dispatch(json!({"action":"ask","text":"again"}))["error"].is_string());
    }

    #[test]
    fn sensitive_decision_is_bound_to_the_current_action_and_finger_wins() {
        let s = session();
        let id = s.0.lock().id.clone();
        s.0.lock()
            .steps
            .push_back(step("type_text", json!({"text":"replace selection"})));
        let start = s.dispatch(json!({"id":id,"action":"start"}));
        assert_eq!(start["state"], "running");
        assert_eq!(start["focus"]["requires_confirm"], true);
        s.0.lock().presenting = Some(Instant::now() - Duration::from_secs(1));
        let prompt = s.dispatch(json!({"id":id,"action":"poll"}));
        assert_eq!(prompt["state"], "confirm");
        assert_ne!(prompt["id"], id);
        assert!(s.dispatch(json!({"id":id,"action":"allow"}))["error"].is_string());
        assert_eq!(
            s.dispatch(json!({"id":id,"action":"pause"}))["state"],
            "paused"
        );
        assert!(s.dispatch(json!({"id":prompt["id"],"action":"allow"}))["error"].is_string());
        let after = s.0.lock().id.clone();
        assert_eq!(
            s.dispatch(json!({"id":after,"action":"manual"}))["state"],
            "done"
        );
        assert!(s.0.lock().steps.is_empty());
    }

    #[test]
    fn poll_lease_expires_before_unattended_work_can_advance() {
        let s = session();
        let id = s.0.lock().id.clone();
        s.0.lock()
            .steps
            .push_back(step("run_terminal", json!({"command":"cargo test"})));
        s.dispatch(json!({"id":id,"action":"start"}));
        s.0.lock().last_poll = Some(Instant::now() - Duration::from_secs(4));
        assert_eq!(
            s.dispatch(json!({"id":id,"action":"poll"}))["state"],
            "paused"
        );
        assert!(!s.0.lock().busy);
        assert_eq!(s.0.lock().steps.len(), 1);
    }

    #[test]
    fn reordered_start_and_expired_confirmation_cannot_resume_execution() {
        let s = session();
        let id = s.0.lock().id.clone();
        s.interrupt(4);
        assert_eq!(
            s.dispatch(json!({"action":"start","id":id,"_seq":3}))["state"],
            "paused"
        );
        let paused = s.dispatch(json!({"action":"pause","id":id,"_seq":4}));
        assert_ne!(paused["id"], id);
        assert!(s.dispatch(json!({"action":"start","id":id,"_seq":5}))["error"].is_string());
        {
            let mut j = s.0.lock();
            j.state = "confirm";
            j.approval_deadline = Some(Instant::now() - Duration::from_secs(1));
            j.pending = Some(Review::Step(step(
                "run_terminal",
                json!({"command":"cargo test"}),
            )));
        }
        assert_eq!(
            s.dispatch(json!({"action":"allow","id":paused["id"],"_seq":6}))["state"],
            "paused"
        );
        assert!(!s.0.lock().busy);
    }

    #[test]
    fn local_policy_does_not_accept_model_risk_labels_or_shell_fragments() {
        let command = step(
            "run_terminal",
            json!({"command":"cargo test","requires_confirm":false}),
        );
        assert!(tools::confirm(&command));
        assert!(tools::validate(&command).is_ok());
        for action in [
            step("run_terminal", json!({"command":"cargo test && echo next"})),
            step("click", json!({"x":1.5,"y":0.5})),
            step("type_text", json!({"text":"\u{0000}"})),
            step("unknown", json!({})),
        ] {
            assert!(tools::validate(&action).is_err());
        }
        assert!(open("", Arc::new(|| true)).is_none());
    }

    #[test]
    fn focus_step_is_automatic_and_never_activates_an_input() {
        let s = session();
        let id = s.0.lock().id.clone();
        let action = step(
            "emit_focus_roi",
            json!({"x":0.2,"y":0.3,"w":0.4,"h":0.1,"step_label":"检查"}),
        );
        assert!(!tools::confirm(&action));
        s.0.lock().steps.push_back(action);
        let snapshot = s.dispatch(json!({"id":id,"action":"start"}));
        assert_eq!(snapshot["focus"]["x"], 0.2);
        s.0.lock().presenting = Some(Instant::now() - Duration::from_secs(1));
        s.dispatch(json!({"id":id,"action":"poll"}));
        for _ in 0..100 {
            if !s.0.lock().busy {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(s.0.lock().state, "done");
    }
}
