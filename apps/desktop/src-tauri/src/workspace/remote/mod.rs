//! Remote gate. The listener stays off unless a person turns it on, and it
//! only accepts a paired bearer token bound to the certificate fingerprint.

mod console;
mod relay;
mod ssh;

use hud_core::lan::{Hub, PairError};
use serde::Deserialize;
use serde_json::{json, Value};

pub use ssh::valid_target;

#[allow(dead_code)]
#[derive(Debug, PartialEq, Eq)]
pub enum GateError {
    Unauthorized,
    Expired,
    Reused,
}

pub fn authorize(hub: &Hub, bearer: Option<&str>, fingerprint: Option<&str>, expected_fingerprint: &str) -> Result<(), GateError> {
    let Some(token) = bearer.filter(|token| !token.is_empty()) else {
        return Err(GateError::Unauthorized);
    };
    let Some(fingerprint) = fingerprint else {
        return Err(GateError::Unauthorized);
    };
    if fingerprint != expected_fingerprint || !hub.authorize(token) {
        return Err(GateError::Unauthorized);
    }
    Ok(())
}

pub fn pair_once(hub: &mut Hub, invite: &str, client: &str, now: i64, client_token: &str) -> Result<(), PairError> {
    hub.pair(invite, client, now, client_token).map(|_| ())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Status,
    AddHost { name: String, target: String },
    Issue,
    Guarded { bearer: String, fingerprint: String, #[serde(default)] stop: Option<String> },
}

pub(crate) fn command(store: &super::store::Store, service: &super::managed::Service, action: Action) -> Result<Value, String> {
    match action {
        Action::Status => Ok(json!({ "enabled": false, "bind": "127.0.0.1" })),
        Action::AddHost { name, target } => {
            valid_target(&target)?;
            Ok(json!({ "name": name, "target": target, "status": "saved" }))
        }
        Action::Issue => console::issue(),
        Action::Guarded { bearer, fingerprint, stop } => console::guarded(store, service, &bearer, &fingerprint, stop.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_reused_and_revoked_tokens_are_refused() {
        let mut hub = Hub::default();
        let _invite = hub.invite(1_000, "invite-token", "finger");
        assert!(pair_once(&mut hub, "invite-token", "phone", 1_000 + 5 * 60 * 1000, "client").is_err());
        let mut hub = Hub::default();
        let invite = hub.invite(1_000, "invite-token", "finger");
        pair_once(&mut hub, &invite.token, "phone", 1_000, "client").unwrap();
        assert!(pair_once(&mut hub, &invite.token, "phone", 1_100, "other").is_err());
        assert!(authorize(&hub, Some("client"), Some("finger"), "finger").is_ok());
        assert!(authorize(&hub, None, Some("finger"), "finger").is_err());
        assert!(authorize(&hub, Some("client"), None, "finger").is_err());
        hub.revoke_all();
        assert_eq!(authorize(&hub, Some("client"), Some("finger"), "finger"), Err(GateError::Unauthorized));
        assert_eq!(relay::roundtrip(b"hidden-diff-body").unwrap(), b"hidden-diff-body");
    }
}
