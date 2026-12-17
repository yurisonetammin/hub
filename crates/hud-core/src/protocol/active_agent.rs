use super::AgentKind;
use serde::{Deserialize, Serialize};

/// One open product on the resting HUD. The UI never sees a PID.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveAgentView {
    pub agent: AgentKind,
    pub instance_count: u32,
    pub epoch: u64,
    /// False while an observer outage is inside its short grace window.
    #[serde(default = "confirmed_by_default")]
    pub confirmed: bool,
}

fn confirmed_by_default() -> bool {
    true
}
