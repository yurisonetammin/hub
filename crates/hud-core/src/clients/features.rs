use super::catalog::{
    ClientDef, F_ANSWER, F_AUTO, F_LAUNCH, F_LIVE, F_LOG, F_NOTIFY, F_PLAN, F_QUOTA,
    F_UNVERIFIED, F_VENDOR_OFF,
};
use super::discover::Presence;
use crate::protocol::{AccountQuotaView, ClientPreference, HudConfig};

#[derive(Clone, Debug, serde::Serialize)]
pub struct FeatureRow {
    pub id: String,
    pub state: String,
    pub operable: bool,
    pub value: Option<bool>,
    pub reason: Option<String>,
}

pub fn rows(
    client: &ClientDef,
    config: &HudConfig,
    presence: &Presence,
    accounts: &[AccountQuotaView],
    stale: bool,
    log_verified: bool,
    manus_ready: bool,
) -> Vec<FeatureRow> {
    let pref = config.client_prefs.get(client.id);
    let enabled = pref.map(|item| item.enabled).unwrap_or(true);
    let mut out = vec![flag_row("enabled", enabled, true, if enabled { "ready" } else { "off" }, None)];
    out.push(live_row(client, pref, enabled, presence, stale, log_verified));
    out.push(notify_row(client, pref, enabled));
    out.push(answer_row(client, pref, enabled));
    out.push(auto_row(client, pref, enabled, config.auto_approve_safe));
    out.push(quota_row(client, accounts, manus_ready));
    out
}

fn live_row(
    client: &ClientDef,
    pref: Option<&ClientPreference>,
    enabled: bool,
    presence: &Presence,
    stale: bool,
    log_verified: bool,
) -> FeatureRow {
    let stored = pref.and_then(|item| item.live).unwrap_or(true);
    if client.flags & F_VENDOR_OFF != 0 && client.flags & F_LIVE == 0 {
        return flag_row("live", false, false, "unsupported", Some("vendor_disabled".into()));
    }
    if client.flags & F_UNVERIFIED != 0 && client.flags & F_LOG == 0 && client.flags & F_LIVE == 0 {
        return flag_row("live", stored, false, "unverified", Some("unverified".into()));
    }
    if client.flags & F_LOG != 0 && (client.flags & F_UNVERIFIED != 0 || !log_verified) {
        return flag_row("live", stored, false, "unverified", Some("needs_sample".into()));
    }
    if !enabled {
        return flag_row("live", stored, true, "off", Some("client_disabled".into()));
    }
    let reason = if stale {
        Some("stale_status".into())
    } else if presence.state == "not_installed" {
        Some("not_installed".into())
    } else {
        None
    };
    let state = if !stored { "off" } else if stale { "read_failed" } else { "ready" };
    flag_row("live", stored, true, state, reason)
}

fn notify_row(client: &ClientDef, pref: Option<&ClientPreference>, enabled: bool) -> FeatureRow {
    let stored = pref.and_then(|item| item.notify_done).unwrap_or(true);
    let live_on = pref.and_then(|item| item.live).unwrap_or(true);
    if client.flags & (F_NOTIFY | F_LIVE | F_LOG) == 0 {
        return flag_row("notify", stored, false, "unverified", Some("unverified".into()));
    }
    if !live_on {
        return flag_row("notify", stored, true, "depends", Some("depends_on_live".into()));
    }
    if !enabled {
        return flag_row("notify", stored, true, "off", Some("client_disabled".into()));
    }
    flag_row("notify", stored, client.flags & F_UNVERIFIED == 0, if stored { "ready" } else { "off" }, None)
}

fn answer_row(client: &ClientDef, pref: Option<&ClientPreference>, enabled: bool) -> FeatureRow {
    let stored = pref.and_then(|item| item.answer).unwrap_or(true);
    if client.flags & F_VENDOR_OFF != 0 || client.flags & F_ANSWER == 0 {
        let reason = if client.flags & F_VENDOR_OFF != 0 { "vendor_disabled" } else { "unverified" };
        return flag_row("answer", false, false, if client.flags & F_ANSWER == 0 { "unverified" } else { "unsupported" }, Some(reason.into()));
    }
    if !enabled {
        return flag_row("answer", stored, true, "off", Some("client_disabled".into()));
    }
    flag_row("answer", stored, true, if stored { "ready" } else { "off" }, None)
}

fn auto_row(client: &ClientDef, pref: Option<&ClientPreference>, enabled: bool, global: bool) -> FeatureRow {
    let stored = pref.and_then(|item| item.auto_approve).unwrap_or(global);
    if client.flags & F_AUTO == 0 || client.flags & F_VENDOR_OFF != 0 {
        return flag_row("auto_approve", false, false, "unsupported", Some("manual_only".into()));
    }
    let answer_on = pref.and_then(|item| item.answer).unwrap_or(true);
    if !answer_on || !enabled {
        return flag_row("auto_approve", stored, true, "depends", Some("depends_on_answer".into()));
    }
    flag_row("auto_approve", stored, true, if stored { "ready" } else { "off" }, None)
}

fn quota_row(client: &ClientDef, accounts: &[AccountQuotaView], manus_ready: bool) -> FeatureRow {
    if client.id == "manus" && !manus_ready {
        return flag_row("quota", false, false, "needs_config", Some("api_key".into()));
    }
    if !accounts.is_empty() {
        return flag_row("quota", true, false, "ready", None);
    }
    if client.flags & (F_QUOTA | F_PLAN) != 0 {
        return flag_row("quota", false, false, "needs_config", Some("pending_read".into()));
    }
    if client.flags & F_LAUNCH != 0 {
        return flag_row("quota", false, false, "unverified", Some("unverified".into()));
    }
    flag_row("quota", false, false, "unsupported", Some("unsupported".into()))
}

fn flag_row(id: &str, value: bool, operable: bool, state: &str, reason: Option<String>) -> FeatureRow {
    FeatureRow {
        id: id.to_string(),
        state: state.to_string(),
        operable,
        value: Some(value),
        reason,
    }
}
