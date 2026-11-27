use super::{read_bounded_line, MAX_IPC_REQUEST_BYTES, MAX_IPC_RESPONSE_BYTES, PIPE_IO_TIMEOUT};
use hud_core::{IpcRequest, IpcResponse};
use std::time::{Duration, Instant};
use tokio::{io::AsyncWriteExt, net::windows::named_pipe::ClientOptions};
use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

pub async fn send_ipc_request(
    pipe_name: &str,
    req: &IpcRequest,
    connect_timeout: Duration,
    response_timeout: Duration,
) -> Result<IpcResponse, String> {
    send_ipc_request_with_limits(
        pipe_name,
        req,
        MAX_IPC_REQUEST_BYTES,
        MAX_IPC_RESPONSE_BYTES,
        connect_timeout,
        response_timeout,
    )
    .await
}

pub async fn send_ipc_request_with_limits(
    pipe_name: &str,
    req: &IpcRequest,
    request_limit: usize,
    response_limit: usize,
    connect_timeout: Duration,
    response_timeout: Duration,
) -> Result<IpcResponse, String> {
    send_json_pipe_request(pipe_name, req, request_limit, response_limit, connect_timeout, response_timeout, false).await
}

pub async fn send_json_pipe_request<Request, Response>(
    pipe_name: &str,
    req: &Request,
    request_limit: usize,
    response_limit: usize,
    connect_timeout: Duration,
    response_timeout: Duration,
    verify_same_user: bool,
) -> Result<Response, String>
where
    Request: serde::Serialize,
    Response: serde::de::DeserializeOwned,
{
    let mut payload = serde_json::to_vec(req).map_err(|e| format!("serialize failed: {e}"))?;
    payload.push(b'\n');
    if payload.len() > request_limit {
        return Err("IPC request exceeds maximum byte limit".into());
    }

    let mut client = open_pipe_with_retry(pipe_name, connect_timeout).await?;
    if verify_same_user {
        use std::os::windows::io::AsRawHandle;
        crate::codex_ipc::validate_server_same_user(client.as_raw_handle())
            .map_err(|err| format!("Local pipe server identity could not be verified: {err}"))?;
    }

    tokio::time::timeout(PIPE_IO_TIMEOUT, async {
        client
            .write_all(&payload)
            .await
            .map_err(|e| format!("write failed: {e}"))?;
        client
            .flush()
            .await
            .map_err(|e| format!("flush failed: {e}"))
    })
    .await
    .map_err(|_| "request write timeout".to_string())??;

    let bytes = tokio::time::timeout(
        response_timeout,
        read_bounded_line(&mut client, response_limit),
    )
    .await
    .map_err(|_| "response timeout".to_string())?
    .map_err(|e| format!("read failed: {e}"))?;

    serde_json::from_slice::<Response>(&bytes)
        .map_err(|e| format!("invalid response JSON: {e}"))
}

pub(crate) async fn open_pipe_with_retry(
    pipe_name: &str,
    timeout: Duration,
) -> Result<tokio::net::windows::named_pipe::NamedPipeClient, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(c) => return Ok(c),
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(e) => return Err(format!("open pipe failed: {e}")),
        }
    }
}

