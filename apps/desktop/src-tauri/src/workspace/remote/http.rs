use std::{
    collections::HashMap,
    io::{self, Read, Write},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use hud_core::lan::auth::Scope;
use serde_json::{json, Value};

use super::{
    api,
    server::{Context, Transport},
    websocket,
};

const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 64 * 1024;

pub(super) struct Request {
    pub method: String,
    pub route: String,
    query: String,
    pub headers: HashMap<String, String>,
    pub prefix: Vec<u8>,
    body: Vec<u8>,
}

impl Request {
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers.get(key).map(String::as_str)
    }

    pub fn query(&self, key: &str) -> Option<String> {
        url::form_urlencoded::parse(self.query.as_bytes())
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
    }

    fn json(&self) -> Result<Value, ()> {
        if !self
            .header("content-type")
            .is_some_and(|value| value.split(';').next() == Some("application/json"))
        {
            return Err(());
        }
        serde_json::from_slice(&self.body).map_err(|_| ())
    }
}

pub(super) fn serve(context: &Context, stream: &mut Transport) -> io::Result<()> {
    let request = match read(stream) {
        Ok(request) => request,
        Err(_) => return json_response(stream, 400, json!({"error":"bad_request"})),
    };
    if !context.running.load(Ordering::Acquire) {
        return json_response(stream, 503, json!({"error":"gateway_stopped"}));
    }
    if request.header("host") != Some(context.host.as_str())
        || request
            .header("origin")
            .is_some_and(|origin| origin != context.origin)
    {
        return json_response(stream, 403, json!({"error":"origin_denied"}));
    }
    if request.method == "GET" {
        if let Some((content_type, body)) = resource(&request.route) {
            return reply(stream, 200, content_type, body, Some(&context.host));
        }
        if request.route == "/identity" {
            return json_response(stream, 200, json!({"fingerprint":context.gate.fingerprint}));
        }
        if request.route == "/ws" {
            return websocket::upgrade(context, stream, &request);
        }
    }
    if request.method == "POST" && request.route == "/pair" {
        return pair(context, stream, &request);
    }
    let Some(session) = context.gate.authenticate(
        request.header("authorization"),
        request.header("x-agent-hud-fingerprint"),
    ) else {
        return json_response(stream, 401, json!({"error":"unauthorized"}));
    };
    if request.method == "POST" && request.route == "/ws-ticket" {
        if session.allows(Scope::Timeline).is_err() {
            return json_response(stream, 403, json!({"error":"scope_denied"}));
        }
        return match context.gate.ticket(session) {
            Some(ticket) => json_response(stream, 200, json!({"ticket":ticket})),
            None => json_response(stream, 429, json!({"error":"ticket_unavailable"})),
        };
    }
    let response = if request.method == "POST" {
        let Ok(payload) = request.json() else {
            return json_response(stream, 400, json!({"error":"bad_request"}));
        };
        api::post(context, &session, &request.route, payload)
    } else if request.method == "GET" {
        api::get(context, &session, &request)
    } else {
        Err(api::Failure::new(405, "method_denied"))
    };
    match response {
        Ok(value) => json_response(stream, 200, value),
        Err(error) => json_response(
            stream,
            error.status,
            json!({"error":error.code,"message":error.message}),
        ),
    }
}

fn pair(context: &Context, stream: &mut Transport, request: &Request) -> io::Result<()> {
    let Ok(body) = request.json() else {
        return json_response(stream, 400, json!({"error":"bad_request"}));
    };
    let code = body["code"].as_str().unwrap_or_default();
    let name = body["name"].as_str().unwrap_or_default();
    let fingerprint = body["fingerprint"].as_str().unwrap_or_default();
    match context.gate.pair(&context.store, code, name, fingerprint) {
        Ok(value) => json_response(stream, 200, value),
        Err(_) => json_response(stream, 401, json!({"error":"pairing_denied"})),
    }
}

fn read(stream: &mut impl Read) -> io::Result<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0; 2048];
    let deadline = Instant::now() + Duration::from_secs(5);
    let end = loop {
        if buffer.len() >= HEADER_LIMIT || Instant::now() >= deadline {
            return Err(invalid());
        }
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return Err(invalid());
        }
        buffer.extend_from_slice(&chunk[..count]);
        if let Some(at) = buffer.windows(4).position(|slice| slice == b"\r\n\r\n") {
            let end = at + 4;
            if end > HEADER_LIMIT {
                return Err(invalid());
            }
            break end;
        }
    };
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut parsed = httparse::Request::new(&mut headers);
    if !parsed.parse(&buffer[..end]).map_err(|_| invalid())?.is_complete() || parsed.version != Some(1) {
        return Err(invalid());
    }
    let method = parsed.method.ok_or_else(invalid)?.to_owned();
    let target = parsed.path.ok_or_else(invalid)?;
    let (route, query) = target.split_once('?').unwrap_or((target, ""));
    if !route.starts_with('/') || route.len() > 128 || query.len() > 1024 {
        return Err(invalid());
    }
    let route = route.to_owned();
    let query = query.to_owned();
    let mut values = HashMap::new();
    for header in parsed.headers {
        let name = header.name.to_ascii_lowercase();
        let value = std::str::from_utf8(header.value).map_err(|_| invalid())?.trim();
        if values.insert(name, value.to_owned()).is_some() {
            return Err(invalid());
        }
    }
    if values.contains_key("transfer-encoding") {
        return Err(invalid());
    }
    let length = values
        .get("content-length")
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid())?
        .unwrap_or(0);
    if length > BODY_LIMIT || (length > 0 && method != "POST") || buffer.len() - end > length {
        return Err(invalid());
    }
    let mut body = buffer.split_off(end);
    while body.len() < length {
        if Instant::now() >= deadline {
            return Err(invalid());
        }
        let needed = (length - body.len()).min(chunk.len());
        let count = stream.read(&mut chunk[..needed])?;
        if count == 0 {
            return Err(invalid());
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Ok(Request {
        method,
        route,
        query,
        headers: values,
        prefix: buffer,
        body,
    })
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Malformed HTTP request")
}

pub(super) fn json_response(stream: &mut impl Write, status: u16, value: Value) -> io::Result<()> {
    reply(
        stream,
        status,
        "application/json; charset=utf-8",
        value.to_string().as_bytes(),
        None,
    )
}

fn reply(
    stream: &mut impl Write,
    status: u16,
    kind: &str,
    bytes: &[u8],
    gateway: Option<&str>,
) -> io::Result<()> {
    let websocket = gateway.map(|host| format!(" wss://{host}")).unwrap_or_default();
    let label = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    write!(stream,"HTTP/1.1 {status} {label}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'{websocket}; manifest-src 'self'; worker-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",bytes.len())?;
    stream.write_all(bytes)?;
    stream.flush()
}

fn resource(path: &str) -> Option<(&'static str, &'static [u8])> {
    let root = include_bytes!("../../../../src/windows/remote/mobile/index.html");
    let script = "text/javascript; charset=utf-8";
    let json = "application/json; charset=utf-8";
    Some(match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", root),
        "/app.js" => (
            script,
            include_bytes!("../../../../src/windows/remote/mobile/app.js"),
        ),
        "/view.js" => (
            script,
            include_bytes!("../../../../src/windows/remote/mobile/view.js"),
        ),
        "/timeline.js" => (
            script,
            include_bytes!("../../../../src/windows/remote/mobile/timeline.js"),
        ),
        "/styles.css" => (
            "text/css; charset=utf-8",
            include_bytes!("../../../../src/windows/remote/mobile/styles.css"),
        ),
        "/manifest.webmanifest" => (
            "application/manifest+json",
            include_bytes!("../../../../src/windows/remote/mobile/manifest.webmanifest"),
        ),
        "/icon.svg" => (
            "image/svg+xml",
            include_bytes!("../../../../src/windows/remote/mobile/icon.svg"),
        ),
        "/sw.js" => (
            script,
            include_bytes!("../../../../src/windows/remote/mobile/sw.js"),
        ),
        "/locales/en.json" => (json, include_bytes!("../../../../../../locales/en.json")),
        "/locales/zh-CN.json" => (json, include_bytes!("../../../../../../locales/zh-CN.json")),
        "/locales/ja.json" => (json, include_bytes!("../../../../../../locales/ja.json")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_only_serve_exact_embedded_routes() {
        assert!(resource("/app.js").is_some());
        assert!(resource("/locales/ja.json").is_some());
        for path in [
            "/../Cargo.toml",
            "/%2e%2e/workspace.sqlite",
            "/app.js/..",
            "/locales/../en.json",
            "//app.js",
            "/C:\\Windows",
        ] {
            assert!(resource(path).is_none(), "{path}");
        }
    }
}
