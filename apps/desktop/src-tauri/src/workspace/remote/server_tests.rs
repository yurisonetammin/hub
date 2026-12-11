use std::{
    io,
    net::{Ipv4Addr, TcpStream},
    sync::Arc,
    time::Duration,
};

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::{pem::PemObject, CertificateDer, ServerName};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tungstenite::{client::IntoClientRequest, http::HeaderValue, Message};

use crate::workspace::{events::WorkspaceEvent, managed::Service, runtime::Handle, Store};

use super::server;

struct Fixture {
    directory: crate::test_support::TempDir,
    store: Store,
    runtime: Handle,
    running: server::Running,
    tls: Arc<ClientConfig>,
    address: String,
    pin: String,
}

impl Fixture {
    fn new() -> Self {
        let directory = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(directory.path().join("workspace.sqlite")).unwrap();
        let runtime = Handle::new();
        assert!(store.1.set(Arc::clone(&runtime.0)).is_ok());
        let running = server::start(&store, &Service::default(), None, Ipv4Addr::LOCALHOST, 0).unwrap();
        let status = running.status().unwrap();
        let address = status["bind"].as_str().unwrap().to_owned();
        let pin = status["fingerprint"].as_str().unwrap().to_owned();
        let certificate =
            CertificateDer::from_pem_slice(status["certificate"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(
            status["trustFingerprint"],
            format!("{:x}", Sha256::digest(&certificate))
        );
        let mut roots = RootCertStore::empty();
        roots.add(certificate).unwrap();
        let tls = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Self {
            directory,
            store,
            runtime,
            running,
            tls: Arc::new(tls),
            address,
            pin,
        }
    }

    async fn http(
        &self,
        method: &str,
        route: &str,
        body: Option<Value>,
        bearer: Option<&str>,
    ) -> (u16, String) {
        let socket = tokio::net::TcpStream::connect(&self.address).await.unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::clone(&self.tls));
        let mut stream = connector
            .connect(ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()), socket)
            .await
            .unwrap_or_else(|error| panic!("{method} {route} TLS handshake failed: {error}"));
        let leaf = &stream.get_ref().1.peer_certificates().unwrap()[0];
        assert_eq!(self.pin, format!("{:x}", Sha256::digest(leaf)));
        let auth = bearer
            .map(|bearer| {
                format!(
                    "Authorization: Bearer {bearer}\r\nX-Agent-HUD-Fingerprint: {}\r\n",
                    self.pin
                )
            })
            .unwrap_or_default();
        let body = body.map(|body| body.to_string()).unwrap_or_default();
        let head = format!("{method} {route} HTTP/1.1\r\nHost: {}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            self.address,body.len());
        stream
            .write_all(format!("{head}{body}").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut reply))
            .await
            .unwrap()
            .unwrap_or_else(|error| panic!("{method} {route} read failed: {error}"));
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, body.to_owned())
    }

    async fn pair(&self, name: &str) -> Value {
        let invite = self.running.issue().unwrap();
        let (status, result) = self
            .http(
                "POST",
                "/pair",
                Some(json!({"name":name,"code":invite["code"],"fingerprint":self.pin})),
                None,
            )
            .await;
        assert_eq!(status, 200);
        let result: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            self.http(
                "POST",
                "/pair",
                Some(json!({"name":name,"code":invite["code"],"fingerprint":self.pin})),
                None
            )
            .await
            .0,
            401
        );
        result
    }

    fn socket(
        &self,
        query: &str,
        credential: WsAuth<'_>,
    ) -> Result<tungstenite::WebSocket<StreamOwned<ClientConnection, TcpStream>>, Box<tungstenite::Error>>
    {
        let stream = TcpStream::connect(&self.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let tls = ClientConnection::new(
            Arc::clone(&self.tls),
            ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()),
        )
        .unwrap();
        let mut request = format!("wss://{}/ws?{query}", self.address)
            .into_client_request()
            .unwrap();
        match credential {
            WsAuth::None => {}
            WsAuth::Unpinned(bearer) => {
                request.headers_mut().insert(
                    "Authorization",
                    HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap(),
                );
            }
            WsAuth::Ticket(ticket) => {
                request
                    .headers_mut()
                    .insert("Origin", format!("https://{}", self.address).parse().unwrap());
                let protocols = format!("agent-hud-v1, ticket.{ticket}, fp.{}", self.pin);
                request
                    .headers_mut()
                    .insert("Sec-WebSocket-Protocol", protocols.parse().unwrap());
            }
        }
        tungstenite::client::client(request, StreamOwned::new(tls, stream))
            .map(|(ws, _)| ws)
            .map_err(|error| match error {
                tungstenite::HandshakeError::Failure(error) => Box::new(error),
                tungstenite::HandshakeError::Interrupted(_) => {
                    panic!("blocking websocket handshake interrupted")
                }
            })
    }
}

enum WsAuth<'a> {
    None,
    Unpinned(&'a str),
    Ticket(&'a str),
}

fn denied(result: Result<impl Sized, Box<tungstenite::Error>>) {
    let error = result.err().expect("websocket upgrade unexpectedly allowed");
    assert!(matches!(*error,tungstenite::Error::Http(response) if response.status() == 401));
}

#[tokio::test]
async fn live_gateway_replays_events_and_revocation_closes_tls_sockets_and_returns_401() {
    let fixture = Fixture::new();
    assert_eq!(fixture.http("GET", "/snapshot", None, None).await.0, 401);
    assert_eq!(fixture.http("GET", "/timeline", None, None).await.0, 401);
    assert_eq!(fixture.http("GET", "/app.js", None, None).await.0, 200);
    assert_eq!(fixture.http("GET", "/timeline.js", None, None).await.0, 200);
    let phone = fixture.pair("Phone").await;
    let tablet = fixture.pair("Tablet").await;
    let bearer = phone["bearer"].as_str().unwrap();
    let room = fixture
        .store
        .open_project(fixture.directory.path(), "Remote test")
        .unwrap();
    let chat = fixture
        .store
        .create_chat(
            &room,
            "Agent",
            fixture.directory.path().to_str().unwrap(),
            "codex",
        )
        .unwrap();
    fixture.store.chat_state(&chat,"approval",None,Some(&json!({
        "token":"high-risk-token","description":"Restricted","allow":true,"kind":"command","high_risk":true
    }))).unwrap();
    let approval = json!({"kind":"managed_approval","id":chat,"token":"high-risk-token","accept":true});
    assert_eq!(
        fixture
            .http("POST", "/resolve", Some(approval), Some(bearer))
            .await
            .0,
        403
    );
    let (status, tl_body) = fixture
        .http("GET", &format!("/timeline?room={room}&chat={chat}"), None, Some(bearer))
        .await;
    assert_eq!(status, 200);
    assert!(serde_json::from_str::<Value>(&tl_body).unwrap()["lanes"].is_array());
    assert_eq!(
        fixture
            .http("GET", &format!("/files?room={room}"), None, Some(bearer))
            .await
            .0,
        200
    );
    assert_eq!(
        fixture
            .http("POST", "/chat/prefs", Some(json!({"chat":chat,"sandbox":"danger-full-access"})), Some(bearer))
            .await
            .0,
        403
    );
    assert_eq!(
        fixture
            .http("POST", "/chat/prefs", Some(json!({"chat":chat,"reasoning":"high","sandbox":"read-only"})), Some(bearer))
            .await
            .0,
        200
    );
    let other = tablet["bearer"].as_str().unwrap();
    let (status, body) = fixture.http("GET", "/snapshot", None, Some(bearer)).await;
    assert_eq!(status, 200);
    let snapshot: Value = serde_json::from_str(&body).unwrap();
    let epoch = snapshot["epoch"].as_str().unwrap();
    fixture.runtime.0.bus.emit(WorkspaceEvent::RoomChanged {
        seq: 0,
        room: "replay".into(),
    });
    denied(fixture.socket("", WsAuth::None));
    denied(fixture.socket("", WsAuth::Unpinned(bearer)));
    let since = snapshot["seq"].as_u64().unwrap();
    let (status, body) = fixture
        .http("POST", "/ws-ticket", Some(json!({})), Some(bearer))
        .await;
    assert_eq!(status, 200);
    let ticket: Value = serde_json::from_str(&body).unwrap();
    let ticket = ticket["ticket"].as_str().unwrap();
    let mut socket = fixture
        .socket(&format!("epoch={epoch}&since={since}"), WsAuth::Ticket(ticket))
        .unwrap();
    denied(fixture.socket("", WsAuth::Ticket(ticket)));
    let Message::Text(frame) = socket.read().unwrap() else {
        panic!("expected replay");
    };
    assert_eq!(
        serde_json::from_str::<Value>(&frame).unwrap()["event"]["room"],
        "replay"
    );
    fixture.runtime.0.bus.emit(WorkspaceEvent::RoomChanged {
        seq: 0,
        room: "live".into(),
    });
    let Message::Text(frame) = socket.read().unwrap() else {
        panic!("expected live event");
    };
    assert_eq!(
        serde_json::from_str::<Value>(&frame).unwrap()["event"]["room"],
        "live"
    );
    fixture
        .running
        .gate()
        .revoke(&fixture.store, phone["id"].as_str())
        .unwrap();
    let error = socket.read().unwrap_err();
    assert!(
        !matches!(error,tungstenite::Error::Io(ref error) if matches!(error.kind(),io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock))
    );
    assert_eq!(fixture.http("GET", "/snapshot", None, Some(bearer)).await.0, 401);
    assert_eq!(fixture.http("GET", "/snapshot", None, Some(other)).await.0, 200);
    fixture.running.gate().revoke(&fixture.store, None).unwrap();
    assert_eq!(fixture.http("GET", "/snapshot", None, Some(other)).await.0, 401);
}
