use std::{
    io::Read,
    net::{TcpStream, ToSocketAddrs},
    sync::Arc,
    time::Duration,
};

use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use rustls_pki_types::ServerName;
use tungstenite::{protocol::WebSocketConfig, Message};
use url::Url;

use super::Wire;

const LIMIT: usize = 100 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

pub(super) fn endpoint(raw: &str) -> Result<Url, String> {
    if raw.len() > 1024 {
        return Err("The relay endpoint is too long.".into());
    }
    let url = Url::parse(raw.trim()).map_err(|_| "Enter a valid HTTPS or WSS relay endpoint.")?;
    if !matches!(url.scheme(), "https" | "wss")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
    {
        return Err(
            "Use an HTTPS or WSS relay URL without credentials, query parameters or a fragment.".into(),
        );
    }
    Ok(url)
}

pub(super) fn exchange(url: &Url, wire: &Wire) -> Result<Wire, String> {
    if url.scheme() == "https" {
        https(url, wire)
    } else {
        wss(url, wire)
    }
}

fn https(url: &Url, wire: &Wire) -> Result<Wire, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the relay connection.")?;
    let response = client
        .post(url.clone())
        .json(wire)
        .send()
        .and_then(|value| value.error_for_status())
        .map_err(|_| "The relay could not deliver the sealed request.")?;
    let mut body = Vec::new();
    response
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut body)
        .map_err(|_| "Could not read the sealed reply.")?;
    decode(&body)
}

fn wss(url: &Url, wire: &Wire) -> Result<Wire, String> {
    let host = url.host_str().ok_or("Relay host unavailable.")?;
    let port = url.port_or_known_default().ok_or("Relay port unavailable.")?;
    let name = ServerName::try_from(host.trim_matches(['[', ']']).to_owned())
        .map_err(|_| "Invalid TLS relay name.")?;
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| "TLS initialization failed.")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let session = ClientConnection::new(Arc::new(config), name).map_err(|_| "TLS initialization failed.")?;
    let mut addresses = (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .map_err(|_| "Could not resolve the relay host.")?;
    let address = addresses.next().ok_or("Relay address unavailable.")?;
    let socket =
        TcpStream::connect_timeout(&address, TIMEOUT).map_err(|_| "Could not connect to the relay.")?;
    socket
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|_| "Could not configure the relay socket.")?;
    socket
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|_| "Could not configure the relay socket.")?;
    let config = WebSocketConfig {
        max_frame_size: Some(LIMIT),
        max_message_size: Some(LIMIT),
        ..WebSocketConfig::default()
    };
    let (mut ws, _) = tungstenite::client::client_with_config(
        url.as_str(),
        StreamOwned::new(session, socket),
        Some(config),
    )
    .map_err(|_| "Could not open a trusted WSS relay connection.")?;
    let body = serde_json::to_string(wire).map_err(|_| "Could not encode the sealed envelope.")?;
    ws.send(Message::Text(body))
        .map_err(|_| "Could not deliver the sealed request.")?;
    let response = ws.read().map_err(|_| "Could not read the sealed relay reply.")?;
    let _ = ws.close(None);
    match response {
        Message::Text(text) => decode(text.as_bytes()),
        Message::Binary(bytes) => decode(&bytes),
        _ => Err("The relay did not return a sealed message.".into()),
    }
}

fn decode(body: &[u8]) -> Result<Wire, String> {
    if body.len() > LIMIT {
        return Err("The sealed relay reply exceeded the size limit.".into());
    }
    serde_json::from_slice(body).map_err(|_| "The relay did not return a valid sealed envelope.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_configuration_requires_tls_and_excludes_credentials() {
        assert!(endpoint("https://relay.test/inbox").is_ok());
        assert!(endpoint("wss://relay.test/channel").is_ok());
        for url in [
            "http://relay.test",
            "ws://relay.test",
            "https://secret@relay.test",
            "wss://relay.test?token=secret",
            "https://relay.test/#token",
        ] {
            assert!(endpoint(url).is_err());
        }
    }
}
