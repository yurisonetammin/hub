//! Codex Desktop Windows Named Pipe IPC bridge (`\\.\pipe\codex-ipc`).
//! Connects with same-user Windows SID verification, 4-byte LE JSON framing,
//! native request forwarding, and fail-open reconnect backoff.
use serde_json::{json, Value};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use windows_sys::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE};
use windows_sys::Win32::Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

mod cards;
mod requests;
mod steer;
mod stream;
mod thread_state;
#[cfg(test)]
mod interaction_tests;
pub use stream::start_codex_desktop_ipc;
pub use steer::{codex_owner_available, steer_codex_turn, SteerError};

pub const CODEX_DESKTOP_PIPE: &str = r"\\.\pipe\codex-ipc";
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

async fn connect_same_user_pipe(path: &str) -> io::Result<(NamedPipeClient, u32)> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let pipe = loop {
        match ClientOptions::new().open(path) {
            Ok(pipe) => break pipe,
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                if Instant::now() >= deadline {
                    return Err(io::Error::from(io::ErrorKind::TimedOut));
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(err) => return Err(err),
        }
    };
    let pid = validate_server_same_user(pipe.as_raw_handle())?;
    Ok((pipe, pid))
}

pub(crate) fn validate_server_same_user(pipe: HANDLE) -> io::Result<u32> {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(pipe, &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let proc_handle = unsafe { OwnedHandle::from_raw_handle(proc_handle) };
    let server_buf = query_token_user(proc_handle.as_raw_handle())?;
    let current_buf = query_token_user(unsafe { GetCurrentProcess() })?;
    let server = unsafe { &*server_buf.as_ptr().cast::<TOKEN_USER>() };
    let current = unsafe { &*current_buf.as_ptr().cast::<TOKEN_USER>() };
    if unsafe { EqualSid(server.User.Sid, current.User.Sid) } == 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "foreign pipe server"));
    }
    Ok(pid)
}

fn query_token_user(process: HANDLE) -> io::Result<Vec<usize>> {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut len = 0u32;
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, std::ptr::null_mut(), 0, &mut len) };
    if (len as usize) < std::mem::size_of::<TOKEN_USER>() {
        return Err(io::Error::last_os_error());
    }
    let mut buf = vec![0usize; (len as usize).div_ceil(std::mem::size_of::<usize>())];
    let ok = unsafe {
        GetTokenInformation(token.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf)
}

fn encode_frame(value: &Value) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if payload.is_empty() || payload.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame size out of bounds"));
    }
    let mut buf = Vec::with_capacity(4 + payload.len());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(&payload);
    Ok(buf)
}

async fn write_frame(pipe: &mut (impl AsyncWrite + Unpin), value: &Value) -> io::Result<()> {
    pipe.write_all(&encode_frame(value)?).await
}

async fn read_frame(pipe: &mut (impl AsyncRead + Unpin)) -> io::Result<Value> {
    let mut header = [0u8; 4];
    pipe.read_exact(&mut header).await?;
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid frame length"));
    }
    let mut payload = vec![0u8; len];
    pipe.read_exact(&mut payload).await?;
    let val: Value = serde_json::from_slice(&payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    val.is_object()
        .then_some(val)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "expected JSON object"))
}

fn build_discovery_decline(msg: &Value) -> Option<Value> {
    if msg["type"] != "client-discovery-request" {
        return None;
    }
    let id = msg["requestId"].as_str()?;
    Some(json!({ "type": "client-discovery-response", "requestId": id, "response": { "canHandle": false } }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_length_prefixed_frame_and_declines_discovery() {
        let msg = json!({ "type": "client-discovery-request", "requestId": "req-9" });
        let decline = build_discovery_decline(&msg).unwrap();
        assert_eq!(decline["type"], "client-discovery-response");
        assert_eq!(decline["response"]["canHandle"], false);
        let frame = encode_frame(&decline).unwrap();
        let len = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        assert_eq!(len, frame.len() - 4);
    }

}
