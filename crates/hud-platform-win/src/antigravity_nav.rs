//! Navigate an already-running Antigravity Desktop to one of its
//! conversations, through its local DevTools port. The port file alone is
//! not an authority: only a loopback `page` whose URL and WebSocket address
//! both match the port is trusted, the conversation id must be a UUID, and
//! the navigation is verified before the window is brought forward.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

/// Whether `id` is a conversation UUID Antigravity accepts.
fn is_uuid(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok()
}

fn devtools_port_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("Antigravity").join("DevToolsActivePort"))
}

/// The DevTools port: the first line of Antigravity's port file.
pub fn devtools_port() -> Option<u16> {
    let text = std::fs::read_to_string(devtools_port_file()?).ok()?;
    let port: u16 = text.lines().next()?.trim().parse().ok()?;
    (port > 0).then_some(port)
}

struct DevtoolsPage {
    ws_url: String,
}

/// Minimal localhost HTTP GET returning the parsed JSON body. Only used
/// against `127.0.0.1:<port>` DevTools endpoints.
fn http_get_json(port: u16, path: &str) -> Option<Value> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = Vec::new();
    stream.take(1024 * 1024).read_to_end(&mut response).ok()?;
    let text = String::from_utf8_lossy(&response);
    let (headers, body) = text.split_once("\r\n\r\n")?;
    let chunked = headers.to_ascii_lowercase().contains("transfer-encoding: chunked");
    let body = if chunked {
        decode_chunked(body)
    } else {
        body.to_string()
    };
    serde_json::from_str(body.trim_start()).ok()
}

/// Decodes a chunked transfer body; sizes are hex lines between CRLFs.
fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size_line, remainder)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size_line.trim().split(';').next().unwrap_or("0"), 16)
            .unwrap_or(0);
        if size == 0 || remainder.len() < size {
            break;
        }
        let (chunk, tail) = remainder.split_at(size);
        out.push_str(chunk);
        rest = tail.strip_prefix("\r\n").unwrap_or(tail);
    }
    out
}

/// The pages eligible for a trusted navigation: exactly a loopback page whose
/// socket address matches the DevTools port.
fn eligible_pages(port: u16) -> Vec<DevtoolsPage> {
    let Some(Value::Array(list)) = http_get_json(port, "/json/list") else {
        return Vec::new();
    };
    let ws_prefix = format!("ws://127.0.0.1:{port}/devtools/page/");
    let url_prefix = format!("https://127.0.0.1:{port}/");
    list.into_iter()
        .filter(|page| page["type"] == "page")
        .filter_map(|page| {
            let url = page["url"].as_str()?;
            let ws_url = page["webSocketDebuggerUrl"].as_str()?;
            (url.starts_with(&url_prefix) && ws_url.starts_with(&ws_prefix))
                .then(|| DevtoolsPage {
                    ws_url: ws_url.to_owned(),
                })
        })
        .collect()
}

/// Sends `Page.navigate` over the page's WebSocket and waits for the
/// command's result: a `frameId` and no `errorText`.
fn navigate(_port: u16, ws_url: &str, target: &str) -> Result<(), String> {
    use tungstenite::{connect, Message};
    let (mut socket, _response) =
        connect(ws_url).map_err(|error| format!("DevTools socket: {error}"))?;
    if let tungstenite::stream::MaybeTlsStream::Plain(tcp) = socket.get_ref() {
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    }
    socket
        .send(Message::text(
            json!({"id": 1, "method": "Page.navigate", "params": {"url": target}}).to_string(),
        ))
        .map_err(|error| format!("DevTools send: {error}"))?;
    loop {
        let message = socket
            .read()
            .map_err(|error| format!("DevTools read: {error}"))?;
        let Value::Object(reply) = (match &message {
            Message::Text(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            _ => continue,
        }) else {
            continue;
        };
        if reply.get("id").and_then(Value::as_i64) != Some(1) {
            continue;
        }
        let frame = reply["result"]["frameId"].as_str().is_some();
        let failed = reply["result"]["errorText"]
            .as_str()
            .is_some_and(|text| !text.is_empty());
        return if frame && !failed {
            Ok(())
        } else {
            Err("Antigravity did not navigate".into())
        };
    }
}

/// Whether some page now shows the conversation URL.
fn navigated(port: u16, id: &str) -> bool {
    let path = format!("/c/{id}");
    let expected = format!("https://127.0.0.1:{port}{path}");
    http_get_json(port, "/json/list")
        .and_then(|list| list.as_array().cloned())
        .is_some_and(|pages| {
            pages
                .iter()
                .any(|page| page["url"].as_str() == Some(expected.as_str()))
        })
}

/// What a click on an Antigravity session does: open the conversation in the
/// one eligible Antigravity page and bring Antigravity forward. `Ok(false)`
/// means this host could not do it precisely and the caller falls back to
/// raising the window.
pub fn open_session(id: &str) -> Result<bool, String> {
    if !is_uuid(id) {
        return Ok(false);
    }
    let Some(port) = devtools_port() else {
        return Ok(false);
    };
    let pages = eligible_pages(port);
    let [page] = pages.as_slice() else {
        // No page or more than one: which page a navigation lands in is not
        // known, so refuse and let the caller raise the window instead.
        return Ok(false);
    };
    let target = format!("https://127.0.0.1:{port}/c/{id}");
    navigate(port, &page.ws_url, &target)?;
    for _ in 0..20 {
        if navigated(port, id) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let raised = super::jump_back::raise_agent_process(hud_core::AgentKind::Antigravity);
    Ok(raised)
}

#[cfg(not(windows))]
pub fn open_session(_id: &str) -> Result<bool, String> {
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_uuid_conversation_ids_are_navigable() {
        assert!(is_uuid("7b6f1a2e-0c1d-4f3a-9e2b-5c6d7e8f9a0b"));
        assert!(!is_uuid("../../etc/passwd"));
        assert!(!is_uuid(""));
        assert!(!is_uuid("codex"));
    }

    #[test]
    fn chunked_bodies_decode_by_hex_size() {
        let decoded = decode_chunked("4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n");
        assert_eq!(decoded, "Wikipedia");
    }

    #[test]
    fn port_file_is_absent_outside_a_real_install() {
        // The probe must fail closed: no file, no port, no navigation.
        let port = std::env::var("APPDATA")
            .ok()
            .map(PathBuf::from)
            .filter(|base| base.join("Antigravity/DevToolsActivePort").is_file())
            .is_none();
        if port {
            assert!(devtools_port().is_none());
        }
    }
}
