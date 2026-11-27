use hud_core::{IpcRequest, IpcResponse};
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tracing::warn;

pub fn load_or_create_bridge_token(config_dir: Option<&Path>) -> String {
    if let Some(dir) = config_dir {
        let token_path = dir.join("bridge.token");
        if let Ok(existing) = std::fs::read_to_string(&token_path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let token = uuid::Uuid::new_v4().to_string();
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&token_path, &token);
        token
    } else {
        uuid::Uuid::new_v4().to_string()
    }
}

pub async fn start_http_ipc_server<F, Fut>(
    port: u16,
    token: String,
    handler: F,
) -> tokio::io::Result<u16>
where
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let actual_port = listener.local_addr()?.port();
    let handler = Arc::new(handler);
    let token = Arc::new(token);

    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let h = Arc::clone(&handler);
                    let tok = Arc::clone(&token);
                    tokio::spawn(async move {
                        handle_http_conn(stream, tok, h).await;
                    });
                }
                Err(err) => {
                    warn!("HTTP IPC accept error: {err}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });

    Ok(actual_port)
}

async fn handle_http_conn<F, Fut>(mut stream: TcpStream, expected_token: Arc<String>, handler: Arc<F>)
where
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end: usize;

    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_double_crlf(&buf) {
                    header_end = pos;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    write_http_json(&mut stream, 413, r#"{"error":"header too large"}"#).await;
                    return;
                }
            }
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut content_length = 0usize;
    let mut auth_header: Option<String> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "content-length" {
                content_length = val.parse::<usize>().unwrap_or(0);
            } else if key == "authorization" {
                auth_header = Some(val.to_string());
            }
        }
    }

    let provided_token = auth_header
        .as_deref()
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim);

    if provided_token != Some(expected_token.as_str()) {
        write_http_json(&mut stream, 401, r#"{"error":"unauthorized"}"#).await;
        return;
    }

    if method == "GET" && path == "/health" {
        write_http_json(&mut stream, 200, r#"{"ok":true}"#).await;
        return;
    }

    if method != "POST" || path != "/ipc" {
        write_http_json(&mut stream, 404, r#"{"error":"not found"}"#).await;
        return;
    }

    if content_length > 256 * 1024 {
        write_http_json(&mut stream, 413, r#"{"error":"payload too large"}"#).await;
        return;
    }

    let body_start = header_end + 4;
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_length {
        match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
            Ok(Ok(n)) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(content_length);

    let req: IpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(err) => {
            let err_json = serde_json::json!({"error": format!("invalid json: {err}")}).to_string();
            write_http_json(&mut stream, 400, &err_json).await;
            return;
        }
    };

    let resp = handler(req).await;
    let resp_json = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_string());
    write_http_json(&mut stream, 200, &resp_json).await;
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_json(stream: &mut TcpStream, status: u16, json_body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

pub async fn check_http_bridge_health(port: u16, token: &str) -> bool {
    let Ok(Ok(mut stream)) =
        tokio::time::timeout(Duration::from_millis(300), TcpStream::connect(("127.0.0.1", port)))
            .await
    else {
        return false;
    };

    let req = format!(
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).await.is_err() {
        return false;
    }

    let mut resp = Vec::new();
    let _ = tokio::time::timeout(Duration::from_millis(300), stream.read_to_end(&mut resp)).await;
    let text = String::from_utf8_lossy(&resp);
    text.starts_with("HTTP/1.1 200")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn http_bridge_requires_token_and_routes_ipc() {
        let token = "secret-test-token".to_string();
        let port = start_http_ipc_server(0, token.clone(), |req| async move {
            match req {
                IpcRequest::Ping => IpcResponse::Pong {
                    version: "http-test".into(),
                },
                _ => IpcResponse::Ack,
            }
        })
        .await
        .expect("http bridge bound");

        assert!(check_http_bridge_health(port, &token).await);
        assert!(!check_http_bridge_health(port, "wrong-token").await);

        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let body = serde_json::to_string(&IpcRequest::Ping).unwrap();
        let req = format!(
            "POST /ipc HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 200"));
        assert!(resp.contains("http-test"));
    }
}
