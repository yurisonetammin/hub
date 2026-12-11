use std::{
    io::{self, Cursor, Read, Write},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use hud_core::lan::auth::Scope;
use serde_json::json;
use tungstenite::{
    handshake::server::{Callback, ErrorResponse, Request as Upgrade, Response},
    protocol::WebSocketConfig,
    Message,
};

use super::{
    http::{json_response, Request},
    server::{Context, Transport},
};

pub(super) fn upgrade(context: &Context, stream: &mut Transport, request: &Request) -> io::Result<()> {
    let protocols = request
        .header("sec-websocket-protocol")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>();
    let direct = context.gate.authenticate(
        request.header("authorization"),
        request.header("x-agent-hud-fingerprint"),
    );
    let browser = direct.is_none()
        && protocols.contains(&"agent-hud-v1")
        && request.header("origin") == Some(context.origin.as_str());
    let session = if browser {
        let ticket = protocols.iter().find_map(|part| part.strip_prefix("ticket."));
        let pin = protocols.iter().find_map(|part| part.strip_prefix("fp."));
        ticket
            .zip(pin)
            .and_then(|(ticket, pin)| context.gate.redeem(ticket, pin))
    } else {
        direct
    };
    let Some(session) = session else {
        return json_response(stream, 401, json!({"error":"unauthorized"}));
    };
    if session.allows(Scope::Timeline).is_err() {
        return json_response(stream, 403, json!({"error":"scope_denied"}));
    }
    let socket = stream.sock.try_clone()?;
    let Some(_connection) = context.gate.track(&session, socket) else {
        return json_response(stream, 401, json!({"error":"unauthorized"}));
    };
    let reader = Prefixed {
        bytes: Cursor::new(&request.prefix[..]),
        stream,
    };
    let config = WebSocketConfig {
        max_message_size: Some(2048),
        max_frame_size: Some(2048),
        max_write_buffer_size: 512 * 1024,
        ..WebSocketConfig::default()
    };
    let mut changes = context.changes.subscribe();
    let mut ws = tungstenite::accept_hdr_with_config(reader, Protocol(browser), Some(config))
        .map_err(|_| io::Error::other("WebSocket upgrade failed"))?;
    ws.get_mut()
        .stream
        .sock
        .set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut cursor = request
        .query("since")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let mut resync = request.query("epoch").as_deref() != Some(&context.epoch);
    let mut heartbeat = Instant::now();
    let mut pending = true;
    while context.running.load(Ordering::Acquire) {
        if pending
            || !matches!(
                changes.try_recv(),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            )
        {
            pending = false;
            let current = context.bus.current();
            let events = context.bus.since(cursor);
            resync |= cursor > current
                || events
                    .first()
                    .is_some_and(|event| event.seq() > cursor.saturating_add(1));
            if resync {
                ws.send(Message::Text(
                    json!({"type":"resync","seq":current,"epoch":context.epoch}).to_string(),
                ))
                .map_err(io::Error::other)?;
                cursor = current;
                resync = false;
            } else {
                for event in events {
                    ws.send(Message::Text(
                        json!({"type":"event","event":event,"epoch":context.epoch}).to_string(),
                    ))
                    .map_err(io::Error::other)?;
                    cursor = event.seq();
                }
            }
        }
        if heartbeat.elapsed() > Duration::from_secs(20) {
            ws.send(Message::Ping(Vec::new())).map_err(io::Error::other)?;
            heartbeat = Instant::now();
        }
        match ws.read() {
            Ok(Message::Pong(_)) => {}
            Ok(Message::Ping(_)) => ws.flush().map_err(io::Error::other)?,
            Ok(Message::Close(_)) => {
                let _ = ws.flush();
                break;
            }
            Ok(_) => break,
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {}
            Err(_) => break,
        }
    }
    Ok(())
}

struct Protocol(bool);

impl Callback for Protocol {
    fn on_request(self, _: &Upgrade, mut response: Response) -> Result<Response, ErrorResponse> {
        if self.0 {
            response.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                "agent-hud-v1".parse().expect("static protocol"),
            );
        }
        Ok(response)
    }
}

struct Prefixed<'a, 'b> {
    bytes: Cursor<&'a [u8]>,
    stream: &'b mut Transport,
}

impl Read for Prefixed<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let prefix = self.bytes.read(buf)?;
        if prefix > 0 {
            Ok(prefix)
        } else {
            self.stream.read(buf)
        }
    }
}

impl Write for Prefixed<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}
