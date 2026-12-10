use super::Outcome;
use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

const PRODUCT: &str = "kimi-code-desktop";

#[derive(Deserialize)]
struct Instance {
    pid: u32,
    host: String,
    port: u16,
    started_at: f64,
    product: String,
}

impl Instance {
    fn origin(&self) -> Option<String> {
        let host = match self.host.trim_matches(['[', ']']) {
            "localhost" | "0.0.0.0" => "127.0.0.1".to_owned(),
            "::" => "[::1]".to_owned(),
            name => match name.parse::<IpAddr>().ok()? {
                IpAddr::V4(address) if address.is_loopback() => address.to_string(),
                IpAddr::V6(address) if address.is_loopback() => format!("[{address}]"),
                _ => return None,
            },
        };
        (self.product == PRODUCT && self.port != 0 && self.pid != 0 && self.started_at.is_finite())
            .then(|| format!("http://{host}:{}", self.port))
    }
}

pub(super) struct Kap {
    client: Client,
    origin: String,
    token: String,
}

pub(super) enum KapError {
    Refused,
    Unconfirmed,
}

impl std::fmt::Debug for KapError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self { Self::Refused => "Refused", Self::Unconfirmed => "Unconfirmed" })
    }
}

impl Kap {
    pub(super) fn open() -> Option<Self> {
        let home = std::env::var_os("KIMI_CODE_HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .or_else(|| super::super::user_home().map(|home| home.join(".kimi-code")))?;
        let token = read_small(&home.join("server.token"), 8192)?
            .trim()
            .to_owned();
        if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
            return None;
        }
        let mut instances: Vec<Instance> = fs::read_dir(home.join("server/instances"))
            .ok()?
            .take(100)
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                if path.extension()?.to_str()? != "json" {
                    return None;
                }
                serde_json::from_str(&read_small(&path, 16_384)?).ok()
            })
            .filter(|instance: &Instance| instance.origin().is_some())
            .collect();
        instances.sort_by(|left, right| right.started_at.total_cmp(&left.started_at));
        let pids = hud_platform_win::jump_back::snapshot_processes();
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_millis(350))
            .timeout(Duration::from_secs(3))
            .build()
            .ok()?;
        for instance in instances.into_iter().take(4) {
            if !pids.iter().any(|process| {
                let process_name = process.name.to_ascii_lowercase();
                process.pid == instance.pid
                    && (process_name.starts_with("kimi") || process_name == "kap-server.exe")
            }) {
                continue;
            }
            let kap = Self {
                client: client.clone(),
                origin: instance.origin()?,
                token: token.clone(),
            };
            if kap
                .get("/api/v1/meta")
                .is_ok_and(|meta| meta["product"] == PRODUCT)
            {
                return Some(kap);
            }
        }
        None
    }

    pub(super) fn get(&self, path: &str) -> Result<Value, KapError> {
        Self::decode(
            self.client
                .get(format!("{}{path}", self.origin))
                .bearer_auth(&self.token)
                .send(),
        )
    }

    pub(super) fn post(&self, path: &str, body: &Value) -> Result<Value, KapError> {
        Self::decode(
            self.client
                .post(format!("{}{path}", self.origin))
                .bearer_auth(&self.token)
                .json(body)
                .send(),
        )
    }

    fn decode(response: Result<Response, reqwest::Error>) -> Result<Value, KapError> {
        let response = response.map_err(|_| KapError::Unconfirmed)?;
        let status = response.status();
        if status.is_client_error() {
            return Err(KapError::Refused);
        }
        if !status.is_success() {
            return Err(KapError::Unconfirmed);
        }
        let mut bytes = Vec::new();
        response
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| KapError::Unconfirmed)?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(KapError::Unconfirmed);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| KapError::Unconfirmed)?;
        match value["code"].as_i64() {
            Some(0) if value["data"].is_object() => Ok(value["data"].clone()),
            Some(code) if (40000..50000).contains(&code) => Err(KapError::Refused),
            _ => Err(KapError::Unconfirmed),
        }
    }

    pub(super) fn submit(&self, session: &str, id: &str, text: &str) -> Outcome {
        let reply = self.post(
            &format!("/api/v1/sessions/{session}/prompts"),
            &json!({
                "prompt_id": id,
                "content": [{"type":"text","text":text}]
            }),
        );
        match reply {
            Ok(value) if value["status"] == "running" => Outcome::success("started"),
            Ok(value) if value["status"] == "queued" => Outcome::success("queued"),
            Err(KapError::Refused) => Outcome::failed("Kimi Code Desktop rejected the prompt."),
            _ => Outcome::uncertain(
                "Kimi Code Desktop did not confirm the prompt. Check the session before retrying.",
            ),
        }
    }
}

fn read_small(path: &Path, limit: u64) -> Option<String> {
    let mut data = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut data)
        .ok()?;
    (data.len() <= limit as usize).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, net::TcpStream};

    /// One whole request: its head, and as many bytes as it says it sends.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let count = stream.read(&mut buffer).unwrap();
            assert_ne!(count, 0, "the client closed before its request ended");
            request.extend_from_slice(&buffer[..count]);
            let text = String::from_utf8_lossy(&request).into_owned();
            let Some(head) = text.find("\r\n\r\n") else { continue };
            let length = text[..head].lines()
                .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|value| value.trim().parse::<usize>().unwrap()))
                .unwrap_or(0);
            if request.len() >= head + 4 + length { return text; }
        }
    }

    fn kap(origin: String) -> Kap {
        Kap {
            client: Client::builder().no_proxy().timeout(Duration::from_secs(3)).build().unwrap(),
            origin,
            token: "local-fixture".into(),
        }
    }

    #[test]
    fn desktop_discovery_rejects_non_loopback_and_other_products() {
        let mut instance = Instance {
            pid: 42,
            host: "0.0.0.0".into(),
            port: 7777,
            started_at: 1.0,
            product: PRODUCT.into(),
        };
        assert_eq!(instance.origin().as_deref(), Some("http://127.0.0.1:7777"));
        instance.host = "::".into();
        assert_eq!(instance.origin().as_deref(), Some("http://[::1]:7777"));
        instance.host = "192.0.2.1".into();
        assert!(instance.origin().is_none());
        instance.host = "127.0.0.1".into();
        instance.product = "kimi-web".into();
        assert!(instance.origin().is_none());
    }

    #[test]
    fn kap_sends_a_single_bound_local_prompt_and_classifies_the_response() {
        for (code, reply, expected) in [
            (200, r#"{"code":0,"data":{"status":"queued"}}"#, "queued"),
            (409, r#"{"code":40943}"#, "failed"),
            (500, r#"{"code":50000}"#, "uncertain"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let count = stream.read(&mut buffer).unwrap();
                    assert_ne!(count, 0);
                    request.extend_from_slice(&buffer[..count]);
                    if request
                        .windows(b"fixture prompt".len())
                        .any(|bytes| bytes == b"fixture prompt")
                    {
                        break;
                    }
                }
                let request = String::from_utf8(request).unwrap();
                assert!(request.starts_with("POST /api/v1/sessions/s1/prompts "));
                assert!(request
                    .to_ascii_lowercase()
                    .contains("authorization: bearer local-fixture"));
                assert!(request.contains(r#""prompt_id":"m-fixture""#));
                write!(stream, "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            });
            let kap = Kap {
                client: Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap(),
                origin,
                token: "local-fixture".into(),
            };
            assert_eq!(
                kap.submit("s1", "m-fixture", "fixture prompt").state,
                expected
            );
            server.join().unwrap();
        }
    }

    /// A simulated Kimi Code Desktop KAP server, standing in for the real
    /// Windows client that is not available here: a new session, an idle one
    /// that takes the prompt at once, a busy one that queues it, and a
    /// repeated prompt id the server turns down. The real client's version
    /// and the steps that measure it stay to be recorded.
    #[test]
    fn a_simulated_kap_server_answers_start_idle_busy_and_a_repeated_prompt() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (code, reply) in [
                (200, r#"{"code":0,"data":{"product":"kimi-code-desktop"}}"#),
                (200, r#"{"code":0,"data":{"id":"s1","environment_id":"local","host_id":"local"}}"#),
                (200, r#"{"code":0,"data":{"status":"running"}}"#),
                (200, r#"{"code":0,"data":{"status":"queued"}}"#),
                (409, r#"{"code":40943}"#),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                seen.push(read_request(&mut stream));
                write!(stream, "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            }
            seen
        });
        let kap = kap(origin);
        assert_eq!(kap.get("/api/v1/meta").unwrap()["product"], PRODUCT);
        let created = kap.post("/api/v1/sessions", &json!({"workspace_root":"C:\\work","title":"Agent HUD handoff"})).unwrap();
        assert_eq!(created["id"], "s1", "the new session is the local one");
        assert_eq!(kap.submit("s1", "m-one", "first").state, "started", "an idle session takes the prompt at once");
        assert_eq!(kap.submit("s1", "m-two", "second").state, "queued", "a busy session queues it");
        assert_eq!(kap.submit("s1", "m-one", "first").state, "failed", "a repeated prompt id is turned down");
        let seen = server.join().unwrap();
        assert!(seen[1].starts_with("POST /api/v1/sessions "), "{}", seen[1]);
        // The start names no permission mode: Kimi Code's own default holds.
        assert!(!seen[1].contains("permission_mode"), "{}", seen[1]);
        assert!(seen[2].contains(r#""prompt_id":"m-one""#) && seen[4].contains(r#""prompt_id":"m-one""#));
        assert!(seen.iter().all(|request| request.to_ascii_lowercase().contains("authorization: bearer local-fixture")));
    }

    /// A service that is not there is told apart from one that refuses: the
    /// prompt may or may not have been read, so it stays uncertain.
    #[test]
    fn a_closed_kap_service_is_told_apart_from_a_refusal() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let kap = kap(origin);
        assert!(matches!(kap.get("/api/v1/meta"), Err(KapError::Unconfirmed)));
        assert_eq!(kap.submit("s1", "m-one", "first").state, "uncertain");
    }
}
