//! What this client can do once its program is found. Each operation is
//! answered on its own: opening the client and starting a session in it are
//! two different operations, and neither is answered from whether a session
//! happens to be connected or from the person's per-client switches.
use super::findings::{self, ITEM_OPEN, ITEM_START};
use super::Installation;
use crate::clients::catalog::{
    ClientDef, F_ANSWER, F_AUTO, F_LAUNCH, F_LIVE, F_LOG, F_NOTIFY, F_PLAN, F_QUOTA, F_TOOLS, F_UNVERIFIED, F_VENDOR_OFF,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Capability {
    pub op: &'static str,
    pub supported: bool,
    pub reason: Option<&'static str>,
}

const OPS: &[(&str, u32)] = &[
    ("live", F_LIVE),
    ("notify", F_NOTIFY),
    ("answer", F_ANSWER),
    ("auto_approve", F_AUTO),
    ("tools", F_TOOLS),
    ("quota", F_QUOTA | F_PLAN),
    ("start", F_LAUNCH),
    ("usage_log", F_LOG),
];

pub fn capabilities(client: &ClientDef, install: &Installation) -> Vec<Capability> {
    let mut rows: Vec<Capability> = OPS.iter().map(|(op, flag)| {
        let declared = client.flags & flag != 0;
        let vendor_off = client.flags & F_VENDOR_OFF != 0;
        let supported = declared && !vendor_off && install.installed;
        let reason = if !declared {
            Some("unsupported")
        } else if vendor_off {
            Some("vendor_disabled")
        } else if !install.installed {
            install.unusable_reason.or(Some("not_installed"))
        } else if client.flags & F_UNVERIFIED != 0 {
            Some("unverified")
        } else {
            None
        };
        Capability { op, supported, reason }
    }).collect();
    // `open` and `start` are answered from the same findings the settings page
    // shows, so the two never disagree about which program is in use.
    for (op, item) in [("open", ITEM_OPEN), ("start", ITEM_START)] {
        let row = findings::find(&install.findings, item);
        let supported = row.is_some_and(findings::Finding::is_yes);
        let reason = row.and_then(|row| row.reason);
        match rows.iter_mut().find(|have| have.op == op) {
            Some(have) => {
                have.supported = supported;
                have.reason = reason;
            }
            None => rows.push(Capability { op, supported, reason }),
        }
    }
    rows
}
