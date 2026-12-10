//! Local preview of the remote console. The network listener stays off.
//! Attention and stop go through the same bearer check as a paired device.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use hud_core::lan::Hub;
use serde_json::{json, Value};

use super::{authorize, pair_once};
use crate::workspace::{managed, store::Store};

const FINGERPRINT: &str = "local-preview";

struct Gate {
    hub: Hub,
}

fn gate() -> &'static Mutex<Gate> {
    static GATE: OnceLock<Mutex<Gate>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(Gate { hub: Hub::default() }))
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis() as i64).unwrap_or(0)
}

pub fn issue() -> Result<Value, String> {
    let mut gate = gate().lock().map_err(|err| err.to_string())?;
    let now = now_ms();
    let invite = gate.hub.invite(now, uuid::Uuid::new_v4().to_string(), FINGERPRINT);
    let bearer = uuid::Uuid::new_v4().to_string();
    pair_once(&mut gate.hub, &invite.token, "workbench-console", now, &bearer).map_err(|_| "The console token could not be paired.".to_owned())?;
    Ok(json!({ "bearer": bearer, "fingerprint": FINGERPRINT, "enabled": false, "bind": "127.0.0.1" }))
}

pub fn guarded(store: &Store, service: &managed::Service, bearer: &str, fingerprint: &str, stop: Option<&str>) -> Result<Value, String> {
    {
        let gate = gate().lock().map_err(|err| err.to_string())?;
        authorize(&gate.hub, Some(bearer), Some(fingerprint), FINGERPRINT).map_err(|_| "Unauthorized.".to_owned())?;
    }
    if let Some(chat) = stop.filter(|chat| !chat.is_empty()) {
        service.command(store, managed::Action::Stop { chat: chat.to_owned() })?;
    }
    let mut attention = store.attention(&std::collections::HashMap::new())?;
    attention.extend(store.inbox_extra()?);
    Ok(json!({ "authorized": true, "enabled": false, "bind": "127.0.0.1", "attention": attention }))
}
