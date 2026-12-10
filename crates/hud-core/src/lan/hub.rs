//! Pairing store: one-time invitations, pinned fingerprints, per-device
//! scopes, expiry, revocation, and the persisted state that lets a paired
//! browser come back after the host restarts.

use super::auth::{AuthContext, AuthError, Scope};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub token: String,
    pub expires_at_ms: i64,
    pub fingerprint: String,
    pub used: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    pub client_id: String,
    pub token_hash: String,
    pub paired_at_ms: i64,
    pub revoked: bool,
    #[serde(default)]
    pub fingerprint: String,
    /// What this browser may ask for. A scope that is not listed is refused.
    #[serde(default)]
    pub scopes: Vec<Scope>,
    /// `None` means the grant lasts until it is revoked.
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub last_seen_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub body: String,
    pub sequence: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HubState {
    pub invitation: Option<StoredInvite>,
    pub devices: Vec<Device>,
    pub records: Vec<Record>,
    pub sequence: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredInvite {
    pub token_hash: String,
    pub expires_at_ms: i64,
    pub fingerprint: String,
    pub used: bool,
}

#[derive(Clone, Debug)]
pub struct Paired {
    pub client_token: String,
    pub fingerprint: String,
    pub scopes: Vec<Scope>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairError {
    Invalid,
    Gone,
}

/// The scopes a freshly paired browser gets. `Stop` is left out on purpose:
/// the desktop has no reachable stop entry yet, so no grant offers it until
/// the integrator turns it on with [`Hub::set_scopes`].
pub fn default_scopes() -> Vec<Scope> {
    vec![
        Scope::Sessions,
        Scope::Timeline,
        Scope::Files,
        Scope::Media,
        Scope::Send,
        Scope::Start,
        Scope::Answer,
    ]
}

const INVITE_LIFETIME_MS: i64 = 5 * 60 * 1000;

#[derive(Clone, Debug, Default)]
pub struct Hub {
    state: HubState,
}

impl Default for HubState {
    fn default() -> Self {
        Self { invitation: None, devices: Vec::new(), records: Vec::new(), sequence: 0 }
    }
}

impl Hub {
    pub fn invite(&mut self, now_ms: i64, token: impl Into<String>, fingerprint: impl Into<String>) -> Invitation {
        let token = token.into();
        let fingerprint = fingerprint.into();
        let expires_at_ms = now_ms + INVITE_LIFETIME_MS;
        self.state.invitation = Some(StoredInvite {
            token_hash: hash_token(&token),
            expires_at_ms,
            fingerprint: fingerprint.clone(),
            used: false,
        });
        Invitation { token, expires_at_ms, fingerprint, used: false }
    }

    pub fn pair(&mut self, token: &str, client_id: &str, now_ms: i64, client_token: impl Into<String>) -> Result<Paired, PairError> {
        self.pair_with_scopes(token, client_id, now_ms, client_token, default_scopes())
    }

    pub fn pair_with_scopes(
        &mut self,
        token: &str,
        client_id: &str,
        now_ms: i64,
        client_token: impl Into<String>,
        scopes: Vec<Scope>,
    ) -> Result<Paired, PairError> {
        let invite = self.state.invitation.as_mut().ok_or(PairError::Gone)?;
        if invite.used || invite.expires_at_ms <= now_ms || invite.token_hash != hash_token(token) {
            return Err(PairError::Gone);
        }
        if client_id.trim().is_empty() || client_id.len() > 120 {
            return Err(PairError::Invalid);
        }
        invite.used = true;
        let client_token = client_token.into();
        let fingerprint = invite.fingerprint.clone();
        self.state.devices.push(Device {
            client_id: client_id.to_string(),
            token_hash: hash_token(&client_token),
            paired_at_ms: now_ms,
            revoked: false,
            fingerprint: fingerprint.clone(),
            scopes: scopes.clone(),
            expires_at_ms: None,
            last_seen_ms: Some(now_ms),
        });
        Ok(Paired { client_token, fingerprint, scopes })
    }

    pub fn revoke_all(&mut self) {
        for device in &mut self.state.devices {
            device.revoked = true;
        }
    }

    /// Revokes one browser. The next request from it answers `Revoked`, so
    /// the page can say the grant is gone instead of retrying forever.
    pub fn revoke(&mut self, client_id: &str) -> bool {
        let mut hit = false;
        for device in self.state.devices.iter_mut().filter(|device| device.client_id == client_id) {
            device.revoked = true;
            hit = true;
        }
        hit
    }

    /// Replaces what one browser may ask for. Used to turn `Stop` on once the
    /// desktop has a reachable stop entry, and to take scopes away again.
    pub fn set_scopes(&mut self, client_id: &str, scopes: Vec<Scope>) -> bool {
        let mut hit = false;
        for device in self.state.devices.iter_mut().filter(|device| device.client_id == client_id) {
            device.scopes = scopes.clone();
            hit = true;
        }
        hit
    }

    pub fn set_expiry(&mut self, client_id: &str, expires_at_ms: Option<i64>) -> bool {
        let mut hit = false;
        for device in self.state.devices.iter_mut().filter(|device| device.client_id == client_id) {
            device.expires_at_ms = expires_at_ms;
            hit = true;
        }
        hit
    }

    pub fn devices(&self) -> &[Device] {
        &self.state.devices
    }

    pub fn authorize(&self, token: &str) -> bool {
        let hashed = hash_token(token);
        self.state.devices.iter().any(|device| !device.revoked && super::auth::ct_eq(&device.token_hash, &hashed))
    }

    /// Answers a request's bearer token: who it is, and whether the grant is
    /// still good. Unknown, revoked and expired tokens are told apart so the
    /// page can ask for a new invitation only when pairing is really needed.
    pub fn authenticate(&mut self, token: Option<&str>, now_ms: i64) -> Result<AuthContext, AuthError> {
        let token = token.ok_or(AuthError::Missing)?;
        let hashed = hash_token(token);
        let device = self
            .state
            .devices
            .iter_mut()
            .find(|device| super::auth::ct_eq(&device.token_hash, &hashed))
            .ok_or(AuthError::Unknown)?;
        if device.revoked {
            return Err(AuthError::Revoked);
        }
        if device.expires_at_ms.is_some_and(|at| at <= now_ms) {
            return Err(AuthError::Expired);
        }
        device.last_seen_ms = Some(now_ms);
        Ok(AuthContext {
            client_id: device.client_id.clone(),
            fingerprint: device.fingerprint.clone(),
            scopes: device.scopes.iter().copied().collect(),
        })
    }

    pub fn publish(&mut self, id: impl Into<String>, body: impl Into<String>) {
        self.state.sequence += 1;
        self.state.records.push(Record { id: id.into(), body: body.into(), sequence: self.state.sequence });
    }

    pub fn snapshot_revision(&self) -> String {
        hash_token(&serde_json::to_string(&self.state.records).unwrap_or_default())
    }

    pub fn changes_since(&self, sequence: u64) -> Vec<Record> {
        self.state.records.iter().filter(|record| record.sequence > sequence).cloned().collect()
    }

    pub fn state(&self) -> &HubState {
        &self.state
    }

    pub fn restore(state: HubState) -> Self {
        Self { state }
    }

    /// Reads the pairing store back after a host restart. A missing or
    /// unreadable file starts an empty store rather than refusing to start;
    /// every browser then has to pair again, which is the safe direction.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<HubState>(&raw).ok())
            .map(Self::restore)
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string(&self.state).map_err(std::io::Error::other)?;
        std::fs::write(path, raw)
    }
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
