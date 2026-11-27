use super::{BrowserCapture, Inspector};
use std::{io, sync::Arc, time::Duration};
use tauri::AppHandle;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

const PORT: u16 = 47832;
const ORIGIN: &str = "chrome-extension://mdfkeeedabbbkfncljameoghlljoieea";
const MAX_HEADER: usize = 8 * 1024;
const MAX_BODY: usize = 6 * 1024 * 1024;

pub(super) async fn listen(inspector: Inspector, app: AppHandle) -> io::Result<()> {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(listener) => listener,
        Err(err) if err.kind() == io::ErrorKind::AddrInUse => {
            TcpListener::bind(("127.0.0.1", 0)).await?
        }
        Err(err) => return Err(err),
    };
    *inspector
        .port
        .lock()
        .map_err(|_| io::Error::other("Inspector port lock failed"))? =
        Some(listener.local_addr()?.port());
    let limits = Arc::new(Semaphore::new(8));
    loop {
        let (stream, _) = listener.accept().await?;
        if let Ok(slot) = limits.clone().try_acquire_owned() {
            let inspector = inspector.clone();
            let app = app.clone();
            tokio::spawn(async move {
                let _slot = slot;
                let _ = tokio::time::timeout(
                    Duration::from_secs(8),
                    serve(stream, inspector.token.as_str(), |capture| {
                        inspector.receive(&app, capture)
                    }),
                )
                .await;
            });
        }
    }
}

async fn serve(
    mut stream: TcpStream,
    token: &str,
    receive: impl FnOnce(BrowserCapture) -> Result<(), String>,
) -> io::Result<()> {
    let mut request = Vec::new();
    let mut chunk = [0; 4096];
    let header_end = loop {
        let count = stream.read(&mut chunk).await?;
        if count == 0 {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..count]);
        if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            if end > MAX_HEADER {
                return response(
                    &mut stream,
                    "431 Request Header Fields Too Large",
                    "",
                    false,
                )
                .await;
            }
            break end;
        }
        if request.len() > MAX_HEADER {
            return response(
                &mut stream,
                "431 Request Header Fields Too Large",
                "",
                false,
            )
            .await;
        }
    };
    let Ok(header) = std::str::from_utf8(&request[..header_end]) else {
        return response(&mut stream, "400 Bad Request", "", false).await;
    };
    let mut lines = header.lines();
    let mut target = lines.next().unwrap_or_default().split_ascii_whitespace();
    let method = target.next().unwrap_or_default();
    let path = target.next().unwrap_or_default();
    let mut origin = None;
    let mut auth = None;
    let mut content_type = None;
    let mut length = None;
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        match name.to_ascii_lowercase().as_str() {
            "origin" => origin = Some(value.trim()),
            "authorization" => auth = value.trim().strip_prefix("Bearer "),
            "content-type" => content_type = Some(value.trim()),
            "content-length" => length = value.trim().parse::<usize>().ok(),
            _ => {}
        }
    }
    if path != "/capture" || origin != Some(ORIGIN) {
        return response(&mut stream, "403 Forbidden", "", false).await;
    }
    if method == "OPTIONS" {
        return response(&mut stream, "204 No Content", "", true).await;
    }
    if method != "POST" || token.is_empty() || auth != Some(token) {
        return response(
            &mut stream,
            "403 Forbidden",
            "Invalid Inspector token",
            true,
        )
        .await;
    }
    if content_type != Some("application/json") {
        return response(&mut stream, "415 Unsupported Media Type", "", true).await;
    }
    let Some(length) = length.filter(|n| (1..=MAX_BODY).contains(n)) else {
        return response(&mut stream, "413 Content Too Large", "", true).await;
    };
    let start = header_end + 4;
    let mut body = vec![0; length];
    let received = (request.len() - start).min(length);
    body[..received].copy_from_slice(&request[start..start + received]);
    stream.read_exact(&mut body[received..]).await?;
    let capture = serde_json::from_slice::<BrowserCapture>(&body)
        .map_err(|_| "Invalid Inspector capture".to_owned())
        .and_then(receive);
    match capture {
        Ok(()) => response(&mut stream, "204 No Content", "", true).await,
        Err(err) => response(&mut stream, "400 Bad Request", &err, true).await,
    }
}

async fn response(stream: &mut TcpStream, status: &str, body: &str, cors: bool) -> io::Result<()> {
    let headers = if cors {
        format!(
            "Access-Control-Allow-Origin: {ORIGIN}\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Private-Network: true\r\nVary: Origin\r\n"
        )
    } else {
        String::new()
    };
    stream.write_all(format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ).as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn request(method: &str, origin: &str, token: &str, body: &str) -> (String, bool) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let mut stream = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (accepted, _) = listener.accept().await.unwrap();
        let task = tokio::spawn(async move {
            let mut called = false;
            serve(accepted, "test-key", |capture| {
                called = true;
                assert_eq!(capture.text, "example");
                Ok(())
            })
            .await
            .unwrap();
            called
        });
        let request = format!(
            "{method} /capture HTTP/1.1\r\nOrigin: {origin}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut output = String::new();
        stream.read_to_string(&mut output).await.unwrap();
        (output, task.await.unwrap())
    }

    #[tokio::test]
    async fn capture_requires_extension_origin_and_token_and_preserves_preflight() {
        let body = r#"{"text":"example"}"#;
        for (origin, token) in [("https://example.com", "test-key"), (ORIGIN, "invalid")] {
            let (response, called) = request("POST", origin, token, body).await;
            assert!(response.starts_with("HTTP/1.1 403"));
            assert!(!called);
        }
        let (response, called) = request("OPTIONS", ORIGIN, "", "").await;
        assert!(response.starts_with("HTTP/1.1 204"));
        assert!(response.contains("Access-Control-Allow-Origin: chrome-extension:"));
        assert!(!called);
        let (response, called) = request("POST", ORIGIN, "test-key", body).await;
        assert!(response.starts_with("HTTP/1.1 204"));
        assert!(called);
    }
}
