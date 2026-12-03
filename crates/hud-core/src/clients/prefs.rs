use super::catalog::by_id;
use crate::protocol::ClientPreference;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct PrefPatch {
    pub enabled: Option<bool>,
    pub live: Option<bool>,
    pub notify_done: Option<bool>,
    pub answer: Option<bool>,
    pub auto_approve: Option<bool>,
}

pub fn apply_pref(prefs: &mut BTreeMap<String, ClientPreference>, id: &str, patch: &PrefPatch) -> Result<(), String> {
    if by_id(id).is_none() {
        return Err(format!("unknown client {id}"));
    }
    let pref = prefs.entry(id.to_string()).or_default();
    if let Some(value) = patch.enabled {
        pref.enabled = value;
    }
    if let Some(value) = patch.live {
        pref.live = Some(value);
    }
    if let Some(value) = patch.notify_done {
        pref.notify_done = Some(value);
    }
    if let Some(value) = patch.answer {
        pref.answer = Some(value);
    }
    if let Some(value) = patch.auto_approve {
        pref.auto_approve = Some(value);
    }
    Ok(())
}
