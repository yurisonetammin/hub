//! Per-user local-only Windows Named Pipe IPC with SID+path deterministic
//! naming, protected DACL, remote-client rejection, bounded framing, and
//! graceful cancellation.
use super::acl::{current_user_sid, private_directory, security_descriptor};
use hud_core::{IpcRequest, IpcResponse, DEFAULT_PIPE_NAME};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::watch,
    task::JoinSet,
};
use tracing::warn;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

mod client;
pub(crate) use client::open_pipe_with_retry;
pub use client::{send_ipc_request, send_ipc_request_with_limits, send_json_pipe_request};

pub const MAX_IPC_REQUEST_BYTES: usize = 256 * 1024;
pub const MAX_IPC_RESPONSE_BYTES: usize = 64 * 1024;
pub const MAX_CONCURRENT_IPC_CONNECTIONS: usize = 63;
pub const PIPE_IO_TIMEOUT: Duration = Duration::from_secs(2);

pub fn default_data_dir() -> PathBuf {
    if let Some(directory) = std::env::var_os("AGENT_HUD_DATA_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return directory;
    }
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("agent-hud")
}

pub fn pipe_name_for(data_dir: &Path, channel: &str) -> Result<String, String> {
    let mut hash = Sha256::new();
    hash.update(current_user_sid()?.as_bytes());
    hash.update([0]);
    let canonical = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    hash.update(canonical.as_os_str().to_string_lossy().as_bytes());
    Ok(format!(
        "\\\\.\\pipe\\agenthud-{channel}-{:x}",
        hash.finalize()
    ))
}

pub fn default_ipc_pipe_name() -> String {
    pipe_name_for(&default_data_dir(), "ipc").unwrap_or_else(|_| DEFAULT_PIPE_NAME.to_string())
}

pub struct PipeServerHandle {
    running: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
}

impl PipeServerHandle {
    pub fn is_listening(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

impl Drop for PipeServerHandle {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        let _ = self.stop.send(true);
    }
}

pub(crate) fn create_secured_pipe(pipe_name: &str, first: bool) -> Result<NamedPipeServer, String> {
    let descriptor = security_descriptor(false)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .max_instances(64)
            .create_with_security_attributes_raw(
                pipe_name,
                (&attrs as *const SECURITY_ATTRIBUTES).cast_mut().cast(),
            )
    }
    .map_err(|err| format!("The local named-pipe endpoint is unavailable ({err})"))
}

pub fn start_pipe_server<F, Fut>(pipe_name: String, handler: F) -> Result<PipeServerHandle, String>
where
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    start_pipe_server_with_limits(
        pipe_name,
        MAX_IPC_REQUEST_BYTES,
        MAX_IPC_RESPONSE_BYTES,
        handler,
    )
}

pub fn start_pipe_server_with_limits<F, Fut>(
    pipe_name: String,
    request_limit: usize,
    response_limit: usize,
    handler: F,
) -> Result<PipeServerHandle, String>
where
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    start_json_pipe_server(pipe_name, request_limit, response_limit, handler)
}

pub fn start_json_pipe_server<Request, Response, F, Fut>(
    pipe_name: String,
    request_limit: usize,
    response_limit: usize,
    handler: F,
) -> Result<PipeServerHandle, String>
where
    Request: serde::de::DeserializeOwned + Send + 'static,
    Response: serde::Serialize + Send + 'static,
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response> + Send + 'static,
{
    let _ = private_directory(&default_data_dir());
    let handler = Arc::new(handler);
    let mut listener = create_secured_pipe(&pipe_name, true)?;
    let running = Arc::new(AtomicBool::new(true));
    let active = Arc::clone(&running);
    let (stop, mut stopped) = watch::channel(false);

    tokio::spawn(async move {
        let mut jobs = JoinSet::new();
        loop {
            let connected = tokio::select! {
                _ = stopped.changed() => break,
                res = listener.connect() => res,
            };
            if let Err(err) = connected {
                warn!("Named pipe connect error: {err}");
                tokio::select! {
                    _ = stopped.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(100)) => continue,
                }
            }
            while jobs.try_join_next().is_some() {}
            if jobs.len() >= MAX_CONCURRENT_IPC_CONNECTIONS {
                tokio::select! {
                    _ = stopped.changed() => break,
                    _ = jobs.join_next() => {}
                }
                while jobs.try_join_next().is_some() {}
            }
            let next = match create_secured_pipe(&pipe_name, false) {
                Ok(next) => next,
                Err(err) => {
                    warn!("Failed creating next pipe instance: {err}");
                    break;
                }
            };
            let stream = std::mem::replace(&mut listener, next);
            let h = Arc::clone(&handler);
            let child_stop = stopped.clone();
            jobs.spawn(async move {
                handle_client_connection(stream, request_limit, response_limit, h, child_stop)
                    .await;
            });
        }
        active.store(false, Ordering::Release);
        jobs.abort_all();
        while jobs.join_next().await.is_some() {}
    });

    Ok(PipeServerHandle { running, stop })
}

pub(crate) async fn read_bounded_line(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
    limit: usize,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    loop {
        let mut chunk = [0u8; 8192];
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        bytes.extend_from_slice(&chunk[..n]);
        if bytes.len() > limit {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        if let Some(at) = bytes.iter().position(|b| *b == b'\n') {
            if at + 1 != bytes.len() {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            return Ok(bytes);
        }
    }
}

async fn handle_client_connection<Request, Response, F, Fut>(
    mut stream: NamedPipeServer,
    request_limit: usize,
    response_limit: usize,
    handler: Arc<F>,
    mut stopped: watch::Receiver<bool>,
) where
    Request: serde::de::DeserializeOwned + Send,
    Response: serde::Serialize + Send,
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response> + Send + 'static,
{
    let bytes = tokio::select! {
        _ = stopped.changed() => return,
        res = tokio::time::timeout(PIPE_IO_TIMEOUT, read_bounded_line(&mut stream, request_limit)) => match res {
            Ok(Ok(bytes)) => bytes,
            _ => return,
        }
    };

    let Ok(req) = serde_json::from_slice::<Request>(&bytes) else {
        warn!("Invalid IPC request JSON");
        return;
    };

    let resp = tokio::select! {
        _ = stopped.changed() => return,
        resp = handler(req) => resp,
    };

    let Ok(mut payload) = serde_json::to_vec(&resp) else {
        return;
    };
    payload.push(b'\n');
    if payload.len() > response_limit {
        warn!("IPC response exceeded {response_limit} bytes; dropping");
        return;
    }
    let _ = tokio::time::timeout(PIPE_IO_TIMEOUT, async {
        let _ = stream.write_all(&payload).await;
        let _ = stream.flush().await;
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[tokio::test]
    async fn dacl_named_pipe_round_trip() {
        let pipe_name = format!(r"\\.\pipe\agent-hud-test-{}", Uuid::new_v4());
        let _server = start_pipe_server(pipe_name.clone(), |req| async move {
            match req {
                IpcRequest::Ping => IpcResponse::Pong {
                    version: "test".into(),
                },
                _ => IpcResponse::Ack,
            }
        })
        .expect("pipe server should bind");

        let resp = send_ipc_request(
            &pipe_name,
            &IpcRequest::Ping,
            Duration::from_secs(1),
            Duration::from_secs(1),
        )
        .await
        .expect("client should receive pong");

        match resp {
            IpcResponse::Pong { version } => assert_eq!(version, "test"),
            other => panic!("unexpected response: {other:?}"),
        }
    }

    #[tokio::test]
    async fn oversized_request_is_rejected_client_and_server_side() {
        let pipe_name = format!(r"\\.\pipe\agent-hud-limit-{}", Uuid::new_v4());
        let _server = start_pipe_server_with_limits(pipe_name.clone(), 64, 64, |_| async {
            IpcResponse::Ack
        })
        .unwrap();

        let huge_req = IpcRequest::LifecycleEvent {
            agent: hud_core::AgentKind::Codex,
            session_id: "s1".into(),
            event_name: "PreToolUse".into(),
            cwd: None,
            pid: None,
            title_hint: None,
            tool_name: None,
            summary: Some("x".repeat(256)),
            reply_preview: None,
            status_hint: None,
            source: None,
        };
        let err = send_ipc_request_with_limits(
            &pipe_name,
            &huge_req,
            64,
            64,
            Duration::from_secs(1),
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert!(err.contains("exceeds"));
    }

    #[test]
    fn pipe_name_is_deterministic_per_dir_and_channel() {
        let dir = Path::new(r"C:\Temp\agent-hud-test-dir");
        let a = pipe_name_for(dir, "ipc").unwrap();
        let b = pipe_name_for(dir, "ipc").unwrap();
        let c = pipe_name_for(dir, "instance").unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with(r"\\.\pipe\agenthud-ipc-"));
    }
}
