use std::{
    collections::HashMap,
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hud_core::lan::{
    auth::{bearer_token, ct_eq, AuthContext, Scope},
    hub::{hash_token, HubState},
    Device, Hub,
};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::workspace::{
    store::{error, time},
    Store,
};

#[derive(Default)]
struct State {
    hub: Hub,
    labels: HashMap<String, String>,
    tickets: HashMap<String, (AuthContext, Instant)>,
    sockets: HashMap<u64, (String, TcpStream)>,
    serial: u64,
    closed: bool,
}

#[derive(Deserialize, Serialize)]
struct Saved {
    devices: Vec<Device>,
    labels: HashMap<String, String>,
}

pub(super) struct Gate {
    state: Mutex<State>,
    pub fingerprint: String,
}

impl Gate {
    pub fn load(store: &Store, fingerprint: String) -> Result<Self, String> {
        let raw: Option<String> = store
            .connect()?
            .query_row(
                "SELECT devices_json FROM remote_pairing WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(error)?;
        let mut state = State::default();
        if let Some(raw) = raw {
            let saved: Saved = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
            state.hub = Hub::restore(HubState {
                devices: saved.devices,
                ..HubState::default()
            });
            state.labels = saved.labels;
        }
        Ok(Self {
            state: Mutex::new(state),
            fingerprint,
        })
    }

    pub fn invite(&self) -> Result<(String, i64), String> {
        self.invite_at(time(), token()?)
    }

    fn invite_at(&self, at: i64, token: String) -> Result<(String, i64), String> {
        let mut state = self.state.lock().map_err(lock_error)?;
        if state.closed {
            return Err("The gateway has stopped.".into());
        }
        let invite = state.hub.invite(at, token, &self.fingerprint);
        Ok((invite.token, invite.expires_at_ms))
    }

    pub fn pair(&self, store: &Store, code: &str, name: &str, fingerprint: &str) -> Result<Value, String> {
        self.pair_at(store, code, name, fingerprint, time())
    }

    fn pair_at(
        &self,
        store: &Store,
        code: &str,
        name: &str,
        fingerprint: &str,
        at: i64,
    ) -> Result<Value, String> {
        let name = crate::workspace::bounded(name, 80)?;
        if !ct_eq(fingerprint, &self.fingerprint) {
            return Err("Certificate fingerprint does not match.".into());
        }
        let bearer = token()?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut state = self.state.lock().map_err(lock_error)?;
        if state.closed
            || state
                .hub
                .devices()
                .iter()
                .filter(|device| !device.revoked)
                .count()
                >= 32
        {
            return Err("The gateway is unavailable or the device limit was reached.".into());
        }
        let mut next = state.hub.clone();
        let scopes = vec![
            Scope::Sessions,
            Scope::Timeline,
            Scope::Files,
            Scope::Media,
            Scope::Send,
            Scope::Stop,
            Scope::Answer,
        ];
        next.pair_with_scopes(code, &id, at, &bearer, scopes)
            .map_err(|_| "The pairing code is invalid, expired or already used.")?;
        let mut labels = state.labels.clone();
        labels.insert(id.clone(), name.into());
        persist(store, &next, &labels)?;
        state.hub = next;
        state.labels = labels;
        Ok(json!({"bearer":bearer,"fingerprint":self.fingerprint,"id":id}))
    }

    pub fn authenticate(
        &self,
        authorization: Option<&str>,
        fingerprint: Option<&str>,
    ) -> Option<AuthContext> {
        if !ct_eq(fingerprint?, &self.fingerprint) {
            return None;
        }
        let mut state = self.state.lock().ok()?;
        if state.closed {
            return None;
        }
        let context = state.hub.authenticate(bearer_token(authorization), time()).ok()?;
        ct_eq(&context.fingerprint, &self.fingerprint).then_some(context)
    }

    pub fn ticket(&self, context: AuthContext) -> Option<String> {
        let mut state = self.state.lock().ok()?;
        let now = Instant::now();
        state.tickets.retain(|_, (_, expiry)| *expiry > now);
        if !active(&state, &context.client_id) || state.tickets.len() >= 64 {
            return None;
        }
        let ticket = token().ok()?;
        state
            .tickets
            .insert(hash_token(&ticket), (context, now + Duration::from_secs(20)));
        Some(ticket)
    }

    pub fn redeem(&self, ticket: &str, fingerprint: &str) -> Option<AuthContext> {
        if !ct_eq(fingerprint, &self.fingerprint) {
            return None;
        }
        let mut state = self.state.lock().ok()?;
        let (context, expires) = state.tickets.remove(&hash_token(ticket))?;
        (expires > Instant::now() && active(&state, &context.client_id)).then_some(context)
    }

    pub fn track(self: &Arc<Self>, context: &AuthContext, socket: TcpStream) -> Option<Connection> {
        let mut state = self.state.lock().ok()?;
        if !active(&state, &context.client_id) {
            return None;
        }
        state.serial += 1;
        let serial = state.serial;
        state.sockets.insert(serial, (context.client_id.clone(), socket));
        Some(Connection {
            gate: Arc::downgrade(self),
            serial,
        })
    }

    pub fn devices(&self) -> Result<Value, String> {
        let state = self.state.lock().map_err(lock_error)?;
        Ok(
            json!(state.hub.devices().iter().filter(|device| !device.revoked).map(|device| json!({
            "id":device.client_id,"name":state.labels.get(&device.client_id),"pairedAt":device.paired_at_ms,
            "fingerprint":device.fingerprint
        })).collect::<Vec<_>>()),
        )
    }

    pub fn revoke(&self, store: &Store, device: Option<&str>) -> Result<(), String> {
        let mut state = self.state.lock().map_err(lock_error)?;
        let mut next = state.hub.clone();
        let selected = |id: &str| device.is_none_or(|device| device == id);
        if let Some(device) = device {
            next.revoke(device);
        } else {
            next.revoke_all();
        }
        let mut saved = next.state().clone();
        saved.devices.retain(|device| !device.revoked);
        // Revocation removes the hash and invalidates even an issued but unused ticket.
        let mut labels = state.labels.clone();
        labels.retain(|id, _| !selected(id));
        if device.is_none() {
            saved.invitation = None;
        }
        let next = Hub::restore(saved);
        persist(store, &next, &labels)?;
        state.hub = next;
        state.labels = labels;
        state
            .tickets
            .retain(|_, (context, _)| !selected(&context.client_id));
        state.sockets.retain(|_, (id, socket)| {
            if !selected(id) {
                return true;
            }
            let _ = socket.shutdown(Shutdown::Both);
            false
        });
        Ok(())
    }

    pub fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.tickets.clear();
            for (_, (_, socket)) in state.sockets.drain() {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }
}

fn active(state: &State, id: &str) -> bool {
    !state.closed
        && state.hub.devices().iter().any(|device| {
            device.client_id == id
                && !device.revoked
                && device.expires_at_ms.is_none_or(|expiry| expiry > time())
        })
}

fn persist(store: &Store, hub: &Hub, labels: &HashMap<String, String>) -> Result<(), String> {
    let saved = Saved {
        devices: hub.devices().to_vec(),
        labels: labels.clone(),
    };
    let raw = serde_json::to_string(&saved).map_err(|error| error.to_string())?;
    store.connect()?.execute("INSERT INTO remote_pairing VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET devices_json=excluded.devices_json",
        [raw]).map_err(error)?;
    Ok(())
}

fn token() -> Result<String, String> {
    let mut bytes = [0; 18];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Could not generate a gateway credential.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn lock_error<T>(_: std::sync::PoisonError<T>) -> String {
    "Gateway state unavailable.".into()
}

pub(super) struct Connection {
    gate: Weak<Gate>,
    serial: u64,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(gate) = self.gate.upgrade() {
            if let Ok(mut state) = gate.state.lock() {
                state.sockets.remove(&self.serial);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_and_consumes_codes_and_persists_only_token_hashes() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let gate = Gate::load(&store, "finger".into()).unwrap();
        gate.invite_at(1_000, "expired".into()).unwrap();
        assert!(gate
            .pair_at(&store, "expired", "phone", "finger", 301_000)
            .is_err());
        gate.invite_at(2_000, "once".into()).unwrap();
        assert!(gate.pair_at(&store, "once", "phone", "invalid", 2_001).is_err());
        let grant = gate.pair_at(&store, "once", "phone", "finger", 2_001).unwrap();
        assert!(gate.pair_at(&store, "once", "other", "finger", 2_002).is_err());
        let bearer = grant["bearer"].as_str().unwrap();
        let raw: String = store
            .connect()
            .unwrap()
            .query_row("SELECT devices_json FROM remote_pairing", [], |row| row.get(0))
            .unwrap();
        assert!(!raw.contains(bearer));
        assert!(raw.contains(&hash_token(bearer)));
        let restarted = Gate::load(&store, "finger".into()).unwrap();
        let header = format!("Bearer {bearer}");
        assert!(restarted.authenticate(Some(&header), Some("finger")).is_some());
        assert!(restarted.authenticate(Some(&header), None).is_none());
        restarted.revoke(&store, grant["id"].as_str()).unwrap();
        assert!(restarted.authenticate(Some(&header), Some("finger")).is_none());
    }
}
