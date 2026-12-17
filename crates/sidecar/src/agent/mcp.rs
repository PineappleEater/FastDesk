//! JSON-RPC stdio front end. Only a direct loopback client holding the local
//! host credential can access the bridge. The phone still owns the live job.
use super::{tools, Step, ACTIVE};
use crate::{check_auth, check_local_direct_only, SharedState, SidecarConfig};
use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Read, Write},
    net::SocketAddr,
    sync::{Arc, Weak},
    time::Duration,
};

fn catalog() -> Value {
    let mut tools:Vec<_>=tools::TOOLS.iter().map(|name|{
        let (description,props,required)=match *name{
            "click"=>("Click a normalized desktop location after review", json!({"x":{"type":"number"},"y":{"type":"number"}}),json!(["x","y"])),
            "ui_tree"=>("Query the accessible control at a normalized point",json!({"x":{"type":"number"},"y":{"type":"number"}}),json!(["x","y"])),
            "type_text"=>("Enter text at the current focus after review",json!({"text":{"type":"string"}}),json!(["text"])),
            "run_terminal"=>("Run a reviewed offline project check",json!({"command":{"enum":["cargo test","cargo check"]}}),json!(["command"])),
            "emit_focus_roi"=>("Move the phone camera to a normalized rectangle",json!({"x":{"type":"number"},"y":{"type":"number"},"w":{"type":"number"},"h":{"type":"number"},"step_label":{"type":"string"}}),json!(["x","y","w","h","step_label"])),
            "get_screen"=>("Capture a single current preview",json!({}),json!([])),
            _=>("List visible application windows",json!({}),json!([])),
        };
        json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}})
    }).collect();
    tools.push(json!({"name":"phone_task","description":"Read the active phone request and latest step status","inputSchema":{"type":"object","properties":{}}}));
    tools.push(json!({"name":"finish_task","description":"Return a final answer to the phone","inputSchema":{"type":"object","properties":{"message":{"type":"string"}},"required":["message"]}}));
    for tool in &mut tools {
        if tool["name"] != "phone_task" {
            tool["inputSchema"]["properties"]["task"] =
                json!({"type":"string","description":"Current task from phone_task"});
            tool["inputSchema"]["required"]
                .as_array_mut()
                .unwrap()
                .push(json!("task"));
        }
    }
    json!({"tools":tools})
}

fn invoke(step: Step) -> Result<Value, String> {
    let phone = ACTIVE
        .lock()
        .ok()
        .and_then(|a| a.as_ref().and_then(Weak::upgrade))
        .ok_or("未连接已授权的手机")?;
    invoke_on(&phone, step)
}

pub(super) fn invoke_on(phone: &super::Phone, step: Step) -> Result<Value, String> {
    if !phone.connected() {
        return Err("连接已结束".into());
    }
    let mut job = phone.lock();
    if !job.external || !job.current(job.generation) {
        return Err("手机未开始任务或已经接管".into());
    }
    if step.name == "phone_task" {
        return Ok(
            json!({"task":job.task,"request":job.intent,"message":job.message,"busy":job.busy||!job.steps.is_empty()}),
        );
    }
    if step.arguments["task"].as_str() != Some(&job.task) || job.task.is_empty() {
        return Err("本次任务已结束".into());
    }
    if job.busy || !job.steps.is_empty() {
        return Err("上一步尚未结束".into());
    }
    if step.name == "finish_task" {
        job.message = step.arguments["message"]
            .as_str()
            .ok_or("缺少答复")?
            .chars()
            .take(4096)
            .collect();
        job.state = "done";
        job.task_granted = false;
        job.intent = Value::Null;
        job.focus = None;
        return Ok(json!({"ok":true}));
    }
    tools::validate(&step)?;
    if tools::confirm(&step) {
        job.target = Some(tools::target(&step).ok_or("无法确认当前操作目标")?);
        job.steps.push_back(step);
        let status = if job.task_granted {
            "queued"
        } else {
            "queued_for_phone_review"
        };
        return Ok(json!({"status":status,"completed":false}));
    }
    job.focus = Some(tools::focus(&step));
    let generation = job.generation;
    drop(job);
    let value = tools::perform(&step, None, || phone.active(generation))?;
    if !phone.active(generation) {
        return Err("手机已接管".into());
    }
    Ok(value)
}

pub(crate) async fn bridge(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    State(st): State<Arc<SharedState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_local_direct_only(peer, &headers)?;
    check_auth(&headers, &st.cfg.trust_token)?;
    let step = serde_json::from_value::<Step>(payload).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid tool"})),
        )
    })?;
    let result = tokio::task::spawn_blocking(move || invoke(step)).await;
    Ok(Json(match result {
        Ok(Ok(v)) => v,
        Ok(Err(message)) => json!({"error":message}),
        Err(_) => json!({"error":"tool unavailable"}),
    }))
}

async fn call(params: &Value) -> Result<Value, String> {
    let raw = std::fs::read_to_string(crate::config_path())
        .map_err(|_| "host configuration unavailable")?;
    let cfg: SidecarConfig = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|_| "invalid configuration")?;
    let addr: SocketAddr = cfg.listen.parse().map_err(|_| "invalid listen port")?;
    if cfg.trust_token.trim().is_empty() {
        return Err("host credential required".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "client unavailable")?;
    let result:Value=client.post(format!("http://127.0.0.1:{}/v1/agent/mcp",addr.port()))
        .bearer_auth(&cfg.trust_token)
        .json(&json!({"name":params["name"],"arguments":params.get("arguments").cloned().unwrap_or_else(||json!({}))}))
        .send().await.and_then(|r|r.error_for_status()).map_err(|_|"host unavailable")?
        .json().await.map_err(|_|"invalid reply")?;
    if let Some(err) = result["error"].as_str() {
        return Err(err.into());
    }
    if let Some(data) = result["data_base64"].as_str() {
        return Ok(json!({"content":[{"type":"image","mimeType":"image/jpeg","data":data}]}));
    }
    Ok(json!({"content":[{"type":"text","text":result.to_string()}]}))
}

async fn rpc(req: Value, initialized: &mut bool) -> Option<Value> {
    let id = req.get("id")?;
    let error = |code, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if req["jsonrpc"] != "2.0" {
        return Some(error(-32600, "Invalid Request"));
    }
    let result = match req["method"].as_str() {
        Some("initialize") => {
            *initialized = true;
            json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fastdesk","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        _ if !*initialized => return Some(error(-32002, "Initialize first")),
        Some("tools/list") => catalog(),
        Some("tools/call") => match call(&req["params"]).await {
            Ok(v) => v,
            Err(e) => json!({"isError":true,"content":[{"type":"text","text":e}]}),
        },
        _ => return Some(error(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

pub(crate) async fn stdio() {
    let mut initialized = false;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut buf = Vec::new();
        let Ok(1..) = (&mut input).take(65537).read_until(b'\n', &mut buf) else {
            break;
        };
        if buf.len() > 65536 {
            break;
        }
        let reply = match serde_json::from_slice(&buf) {
            Ok(req) => rpc(req, &mut initialized).await,
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = reply {
            if writeln!(out, "{v}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn initialized_stdio_lists_all_tools_without_desktop_access() {
        let mut init = false;
        let req = |id, method| json!({"jsonrpc":"2.0","method":method,"id":id});
        assert_eq!(
            rpc(req(1, "tools/list"), &mut init).await.unwrap()["error"]["code"],
            -32002
        );
        rpc(req(2, "initialize"), &mut init).await.unwrap();
        assert!(rpc(
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            &mut init
        )
        .await
        .is_none());
        let reply = rpc(req(3, "tools/list"), &mut init).await.unwrap();
        let tools = reply["result"]["tools"].as_array().unwrap();
        assert!(tools::TOOLS
            .iter()
            .all(|name| tools.iter().any(|v| v["name"] == *name)));
    }
}
