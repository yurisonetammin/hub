//! One-time pairing, pinned fingerprint, revoke, and read-only changes.
//! The HTTPS listener from the upstream LAN spec is not started here.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairError {
    Invalid,
    Gone,
}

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
        self.state.invitation = Some(StoredInvite {
            token_hash: hash_token(&token),
            expires_at_ms: now_ms + 5 * 60 * 1000,
            fingerprint: fingerprint.clone(),
            used: false,
        });
        Invitation { token, expires_at_ms: now_ms + 5 * 60 * 1000, fingerprint, used: false }
    }

    pub fn pair(&mut self, token: &str, client_id: &str, now_ms: i64, client_token: impl Into<String>) -> Result<Paired, PairError> {
        let invite = self.state.invitation.as_mut().ok_or(PairError::Gone)?;
        if invite.used || invite.expires_at_ms <= now_ms || invite.token_hash != hash_token(token) {
            return Err(PairError::Gone);
        }
        if client_id.trim().is_empty() {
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
        });
        Ok(Paired { client_token, fingerprint })
    }

    pub fn revoke_all(&mut self) {
        for device in &mut self.state.devices {
            device.revoked = true;
        }
    }

    pub fn authorize(&self, token: &str) -> bool {
        let hashed = hash_token(token);
        self.state.devices.iter().any(|device| !device.revoked && device.token_hash == hashed)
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
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
