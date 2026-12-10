use super::{mcp_pipe_name, CallContext, HostRequest, HostResponse, REQUEST_LIMIT, RESPONSE_LIMIT};
use hud_platform_win::ipc::send_json_pipe_request;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Stdout}, sync::{Mutex, Semaphore}};
use uuid::Uuid;

const MCP_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn run_relay() {
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else {
        return;
    };
    runtime.block_on(serve());
}

async fn serve() {
    let mut input = BufReader::new(tokio::io::stdin());
    let output = Arc::new(Mutex::new(tokio::io::stdout()));
    let base_context = CallContext::from_relay();
    let parallel = Arc::new(Semaphore::new(16));
    let mut tasks = tokio::task::JoinSet::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut input).take((REQUEST_LIMIT + 1) as u64).read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(size) if size > REQUEST_LIMIT => break,
            _ => {}
        }
        let request = match serde_json::from_slice::<Value>(&line) {
            Ok(request) => request,
            Err(_) => {
                if write(&output, rpc_error(Value::Null, -32700, "Invalid JSON")).await.is_err() {
                    break;
                }
                continue;
            }
        };
        while tasks.try_join_next().is_some() {}
        let output = output.clone();
        let context = base_context.clone();
        let Ok(permit) = parallel.clone().acquire_owned().await else { break };
        tasks.spawn(async move {
            let _permit = permit;
            if let Some(value) = dispatch(request, context).await {
                let _ = write(&output, value).await;
            }
        });
    }
    while tasks.join_next().await.is_some() {}
}

async fn write(output: &Mutex<Stdout>, value: Value) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    let mut output = output.lock().await;
    output.write_all(&bytes).await?;
    output.flush().await
}

async fn dispatch(request: Value, mut context: CallContext) -> Option<Value> {
    let method = request["method"].as_str();
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    if !request.is_object() || request["jsonrpc"] != "2.0" || method.is_none() {
        return Some(rpc_error(id, -32600, "Invalid JSON-RPC request"));
    }
    request.get("id")?;
    let params = &request["params"];
    let result = match method.unwrap_or_default() {
        "initialize" => {
            let protocol = params["protocolVersion"].as_str()
                .filter(|value| MCP_VERSIONS.contains(value)).unwrap_or(MCP_VERSIONS[0]);
            json!({
                "protocolVersion": protocol,
                "capabilities": {"tools":{"listChanged":false}},
                "serverInfo":{"name":"agent-hud","version":env!("CARGO_PKG_VERSION")},
            })
        }
        "ping" => json!({}),
        "tools/list" => match call_host(&HostRequest::ListTools).await {
            Ok(result) => result,
            Err(error) => return Some(rpc_error(id, -32000, &error)),
        },
        "tools/call" => {
            let Some(name) = params["name"].as_str().filter(|name| !name.is_empty()) else {
                return Some(rpc_error(id, -32602, "Expected a tool name"));
            };
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !arguments.is_object() {
                return Some(rpc_error(id, -32602, "Tool arguments must be an object"));
            }
            context.apply_metadata(&params["_meta"]);
            let request_id = format!("m-{}", Uuid::new_v4().simple());
            let call = matches!(name, "send_message" | "start_session").then(|| format!("c-{}", Uuid::new_v4().simple()));
            match call_host(&HostRequest::Call { name: name.into(), arguments, context: Box::new(context), request_id, call }).await {
                Ok(result) if result["content"].is_array() => result,
                Ok(result) => json!({"content":[{"type":"text","text": result.to_string()}],"structuredContent":result}),
                Err(error) => json!({"isError":true,"content":[{"type":"text","text":error}]}),
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

async fn call_host(request: &HostRequest) -> HostResponse {
    let name = mcp_pipe_name()?;
    let response = send_json_pipe_request::<_, HostResponse>(&name, request, REQUEST_LIMIT, RESPONSE_LIMIT,
        Duration::from_secs(2), Duration::from_secs(55), true).await;
    match response {
        Ok(response) => response,
        Err(error) => recover(request, &name, &error.to_string()).await,
    }
}

async fn recover(request: &HostRequest, pipe: &str, error: &str) -> HostResponse {
    let HostRequest::Call { name, call: Some(call), .. } = request else {
        return Err(format!("Agent HUD is not responding. Open Agent HUD and try again ({error})."));
    };
    if !matches!(name.as_str(), "send_message" | "start_session") {
        return Err(format!("Agent HUD is not responding. Open Agent HUD and try again ({error})."));
    }
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(20) {
        let probe = HostRequest::CallResult { call: call.clone() };
        match send_json_pipe_request::<_, HostResponse>(pipe, &probe, REQUEST_LIMIT, RESPONSE_LIMIT, Duration::from_secs(2), Duration::from_secs(3), true).await {
            Ok(Ok(value)) if value["found"] == true => return Ok(value["result"].clone()),
            Ok(Err(message)) => return Err(message),
            _ => {}
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(format!("Agent HUD could not confirm the tool call ({error}). It may still be sending. Check list_sent_messages before retrying. Attempt id: {call}"))
}
