//! End-to-end envelope protocol. Companion peers exchange their one-time
//! public keys out of band. No long-lived key material is stored.

mod transport;

use std::sync::Mutex;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hud_core::lan::seal;
use ring::{agreement::EphemeralPrivateKey, hkdf};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::workspace::{canonical_id, store::error, Store};

const VERSION: u8 = 1;
const BODY_LIMIT: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Status,
    Configure { endpoint: Option<String> },
    Offer,
    Pin { peer: String, public_key: String },
    Seal { payload: Value },
    Open { envelope: Wire },
    Exchange { payload: Value },
}

#[derive(Default)]
pub(super) struct Client {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    offer: Option<Offer>,
    session: Option<Session>,
}

struct Offer {
    id: String,
    public: Vec<u8>,
    private: EphemeralPrivateKey,
}

struct Session {
    id: String,
    peer: String,
    send_key: [u8; 32],
    receive_key: [u8; 32],
    sent: u64,
    received: u64,
}

/// Only the protocol marker, random nonce and AEAD ciphertext are on the wire.
/// Sender, recipient, version and counter are authenticated inside the payload.
#[derive(Deserialize, Serialize)]
pub(crate) struct Wire {
    version: u8,
    nonce: String,
    ciphertext: String,
}

#[derive(Deserialize, Serialize)]
struct Envelope {
    version: u8,
    from: String,
    to: String,
    seq: u64,
    payload: Value,
}

impl Client {
    pub fn command(&self, store: &Store, action: Action) -> Result<Value, String> {
        let mut state = self.state.lock().map_err(|_| "Relay state unavailable.")?;
        match action {
            Action::Status => Ok(
                json!({"endpoint":endpoint(store)?,"peer":state.session.as_ref().map(|session| &session.peer)}),
            ),
            Action::Configure { endpoint } => {
                let endpoint = endpoint
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    .map(transport::endpoint)
                    .transpose()?;
                if let Some(url) = &endpoint {
                    store.connect()?.execute("INSERT INTO remote_relay VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET endpoint=excluded.endpoint",
                        [url.as_str()]).map_err(error)?;
                } else {
                    store
                        .connect()?
                        .execute("DELETE FROM remote_relay WHERE singleton=1", [])
                        .map_err(error)?;
                }
                *state = State::default();
                Ok(json!({"endpoint":endpoint.map(|url| url.to_string())}))
            }
            Action::Offer => {
                if endpoint(store)?.is_none() {
                    return Err("Configure the optional relay first.".into());
                }
                let offer = Offer::new()?;
                let result = json!({"id":offer.id,"publicKey":URL_SAFE_NO_PAD.encode(&offer.public)});
                state.offer = Some(offer);
                state.session = None;
                Ok(result)
            }
            Action::Pin { peer, public_key } => {
                let peer = canonical_id(&peer)?;
                let public = URL_SAFE_NO_PAD
                    .decode(public_key)
                    .map_err(|_| "Invalid relay public key.")?;
                if public.len() != 32 {
                    return Err("Invalid relay public key.".into());
                }
                let offer = state.offer.take().ok_or("Create a new relay key offer first.")?;
                state.session = Some(offer.connect(peer, &public)?);
                Ok(json!({"paired":true}))
            }
            Action::Seal { payload } => {
                serde_json::to_value(session(&mut state)?.seal(payload)?).map_err(|error| error.to_string())
            }
            Action::Open { envelope } => session(&mut state)?.open(envelope),
            Action::Exchange { payload } => {
                let url = endpoint(store)?.ok_or("The relay is disabled.")?;
                let url = transport::endpoint(&url)?;
                let session = session(&mut state)?;
                let encrypted = session.seal(payload)?;
                let response = transport::exchange(&url, &encrypted)?;
                session.open(response)
            }
        }
    }
}

fn session(state: &mut State) -> Result<&mut Session, String> {
    state
        .session
        .as_mut()
        .ok_or_else(|| "Confirm your peer's relay public key first.".into())
}

fn endpoint(store: &Store) -> Result<Option<String>, String> {
    store
        .connect()?
        .query_row("SELECT endpoint FROM remote_relay WHERE singleton=1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(error)
}

impl Offer {
    fn new() -> Result<Self, String> {
        let (private, public) = seal::ephemeral()?;
        Ok(Self {
            private,
            public,
            id: uuid::Uuid::new_v4().to_string(),
        })
    }

    fn connect(self, peer: String, public: &[u8]) -> Result<Session, String> {
        if peer == self.id || public == self.public {
            return Err("A relay session needs a separate peer.".into());
        }
        let material = seal::agree(self.private, public)?;
        let send_key = key(&material, &self.id, &peer)?;
        let receive_key = key(&material, &peer, &self.id)?;
        Ok(Session {
            id: self.id,
            peer,
            send_key,
            receive_key,
            sent: 0,
            received: 0,
        })
    }
}

fn key(material: &[u8], from: &str, to: &str) -> Result<[u8; 32], String> {
    struct KeySize;
    impl hkdf::KeyType for KeySize {
        fn len(&self) -> usize {
            32
        }
    }
    let key = hkdf::Salt::new(hkdf::HKDF_SHA256, b"agent-hud/relay/v1").extract(material);
    let info = [from.as_bytes(), to.as_bytes()];
    let mut derived = [0; 32];
    key.expand(&info, KeySize)
        .and_then(|secret| secret.fill(&mut derived))
        .map_err(|_| "Relay key derivation failed.")?;
    Ok(derived)
}

impl Session {
    fn seal(&mut self, payload: Value) -> Result<Wire, String> {
        let seq = self
            .sent
            .checked_add(1)
            .ok_or("Change your relay pairing before sending more data.")?;
        let envelope = Envelope {
            version: VERSION,
            from: self.id.clone(),
            to: self.peer.clone(),
            seq,
            payload,
        };
        let plaintext = serde_json::to_vec(&envelope).map_err(|error| error.to_string())?;
        if plaintext.len() > BODY_LIMIT {
            return Err("The relay payload exceeds 64 KB.".into());
        }
        let sealed = seal::seal(&self.send_key, &plaintext)?;
        self.sent = seq;
        Ok(Wire {
            version: VERSION,
            nonce: URL_SAFE_NO_PAD.encode(sealed.nonce),
            ciphertext: URL_SAFE_NO_PAD.encode(sealed.ciphertext),
        })
    }

    fn open(&mut self, wire: Wire) -> Result<Value, String> {
        if wire.version != VERSION || wire.ciphertext.len() > (BODY_LIMIT + 16) * 4 / 3 + 4 {
            return Err("Unsupported relay envelope.".into());
        }
        let nonce = URL_SAFE_NO_PAD
            .decode(wire.nonce)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("Invalid relay nonce.")?;
        let ciphertext = URL_SAFE_NO_PAD
            .decode(wire.ciphertext)
            .map_err(|_| "Invalid relay ciphertext.")?;
        let bytes = seal::open(&self.receive_key, nonce, ciphertext)?;
        let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|_| "Invalid sealed message.")?;
        if envelope.version != VERSION
            || envelope.from != self.peer
            || envelope.to != self.id
            || envelope.seq <= self.received
        {
            return Err("The sealed message has the wrong peer, version or sequence.".into());
        }
        self.received = envelope.seq;
        Ok(envelope.payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_replays_reflections_and_tampering_without_consuming_the_sequence() {
        let a = Offer::new().unwrap();
        let b = Offer::new().unwrap();
        let a_id = a.id.clone();
        let a_public = a.public.clone();
        let mut alice = a.connect(b.id.clone(), &b.public).unwrap();
        let mut bob = b.connect(a_id, &a_public).unwrap();
        let wire = serde_json::to_value(alice.seal(json!({"text":"confidential diff"})).unwrap()).unwrap();
        assert!(!wire.to_string().contains("confidential"));
        let parse = |value| serde_json::from_value(value).unwrap();
        let mut tampered = wire.clone();
        let mut bytes = URL_SAFE_NO_PAD
            .decode(tampered["ciphertext"].as_str().unwrap())
            .unwrap();
        bytes[0] ^= 1;
        tampered["ciphertext"] = json!(URL_SAFE_NO_PAD.encode(bytes));
        assert!(bob.open(parse(tampered)).is_err());
        assert!(alice.open(parse(wire.clone())).is_err());
        assert_eq!(
            bob.open(parse(wire.clone())).unwrap()["text"],
            "confidential diff"
        );
        assert!(bob.open(parse(wire)).is_err());
        let valid = bob.seal(json!("ok")).unwrap();
        assert_eq!(alice.open(valid).unwrap(), "ok");
    }
}
