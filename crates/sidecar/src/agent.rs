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
    sync::{Arc, Mutex, Weak},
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

#[derive(Default)]
struct Job {
    id: String,
    state: &'static str,
    message: String,
    intent: Value,
    focus: Option<Value>,
    steps: VecDeque<Step>,
    pending: Option<Step>,
    presenting: Option<Instant>,
    busy: bool,
    external: bool,
    last_poll: Option<Instant>,
    generation: u64,
    approval_deadline: Option<Instant>,
    last_stop: u64,
    task: String,
    target: Option<Vec<usize>>,
}

impl Job {
    fn snapshot(&self) -> Value {
        let mut v = json!({"id":self.id,"message":self.message,"state":self.state});
        if let Some(focus) = &self.focus {
            v["focus"] = focus.clone();
        }
        if let Some(step) = &self.pending {
            v["confirmation"] = Value::String(tools::explain(step));
        }
        v
    }

    fn pause(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.busy = false;
        self.approval_deadline = None;
        self.target = None;
        if let Some(step) = self.pending.take() {
            self.steps.push_front(step);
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
    job: Mutex<Job>,
}

struct Session(Arc<Phone>);
impl Drop for Session {
    fn drop(&mut self) {
        self.0.lock().pause();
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
    let phone = Arc::new(Phone {
        live,
        job: Mutex::default(),
    });
    let mut active = ACTIVE.lock().ok()?;
    if let Some(old) = active.as_ref().and_then(Weak::upgrade) {
        old.lock().pause();
    }
    *active = Some(Arc::downgrade(&phone));
    Some(Box::new(Session(phone)))
}

impl Phone {
    fn lock(&self) -> std::sync::MutexGuard<'_, Job> {
        self.job.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn active(&self, generation: u64) -> bool {
        (self.live)() && self.lock().current(generation)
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
        let cli = std::env::var_os("FASTDESK_AGENT_CLI").filter(|s| !s.is_empty());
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
            generation,
            ..Default::default()
        };
        if let Some(executable) = cli {
            let phone = Arc::clone(self);
            std::thread::spawn(move || {
                let valid = || (phone.live)() && phone.lock().generation == generation;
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
            let result =
                if tools::confirm(&step) && (target.is_none() || target != tools::target(&step)) {
                    Err("当前窗口或焦点已经改变，请重新选择".into())
                } else {
                    tools::perform(&step, || phone.active(generation))
                };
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
                job.state = "done";
            }
            return;
        };
        if job.presenting.is_none() {
            job.focus = Some(tools::focus(step));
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
        if tools::confirm(&step) {
            job.id = new_id();
            job.approval_deadline = Some(Instant::now() + Duration::from_secs(30));
            job.target = tools::target(&step);
            job.pending = Some(step);
            job.state = "confirm";
            job.message = "请核对这一步".into();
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
        if !(phone.live)() {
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
        if job.state == "confirm" && job.approval_deadline.is_none_or(|t| Instant::now() > t) {
            job.pause();
            job.message = "确认已过期，请重新开始".into();
            return job.snapshot();
        }
        if action != "cancel" && request["id"].as_str() != Some(&job.id) {
            return json!({"error":"操作已过期"});
        }
        if job.state == "running"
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
                job.state = "running";
                job.last_poll = Some(Instant::now());
                phone.advance(&mut job);
            }
            "poll" => {
                job.last_poll = Some(Instant::now());
                phone.advance(&mut job);
            }
            "allow" if job.state == "confirm" => {
                let Some(step) = job.pending.take() else {
                    return json!({"error":"操作已过期"});
                };
                job.id = new_id();
                job.approval_deadline = None;
                job.last_poll = Some(Instant::now());
                job.focus = None;
                phone.execute(&mut job, step);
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
        let phone = Arc::new(Phone {
            live: Arc::new(|| true),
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
            j.pending = Some(step("run_terminal", json!({"command":"cargo test"})));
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
