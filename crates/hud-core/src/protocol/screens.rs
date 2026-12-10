//! Per-screen HUD contracts: layout overrides, the snapshot's screen view,
//! and stable per-screen window labels. Split from `protocol.rs` for size.

use serde::{Deserialize, Serialize};

use super::{AgentKind, DockSide};

/// Per-screen HUD layout overrides, keyed by the screen id from
/// `MonitorInfoView.screen_id`. Absent fields inherit the global config.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScreenLayoutOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock_side: Option<DockSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_y_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawer_pinned: Option<bool>,
    /// Only these agents' sessions show as capsules on this screen's rail;
    /// None shows everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_filter: Option<Vec<AgentKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_notch_bubbles: Option<bool>,
}

/// One display's HUD view for the snapshot: identity, layout, and runtime
/// rail/drawer state. Rail and drawer render inside one fixed canvas window
/// per screen; the drawer grows out of the rail in-page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenHudView {
    pub screen_id: String,
    /// Canvas window label on this screen; the target screen keeps `hud-rail`.
    pub window_label: String,
    pub index: usize,
    pub name: String,
    pub is_primary: bool,
    pub enabled: bool,
    /// The screen the configured HUD is pinned to.
    pub is_target: bool,
    pub dock_side: DockSide,
    pub rail_y_ratio: f64,
    pub drawer_pinned: bool,
    pub rail_collapsed: bool,
    /// Whether this screen's in-canvas drawer is currently expanded.
    pub drawer_open: bool,
    /// Agent kinds this screen's rail shows; empty means every session.
    #[serde(default)]
    pub agent_filter: Vec<AgentKind>,
    pub merge_notch_bubbles: bool,
}

/// A stable, injective, Tauri-safe window label for a per-screen surface.
pub fn hud_screen_window_label(prefix: &str, screen_id: &str) -> String {
    let hex: String = screen_id
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{prefix}-{}", &hex[..hex.len().min(40)])
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfoView {
    pub index: usize,
    pub name: String,
    pub is_primary: bool,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi_scale: f64,
    /// Session-scoped identity that follows the enumeration order.
    #[serde(default)]
    pub runtime_id: String,
    /// Hardware-persistent device path (`windows-display:<path>`); survives
    /// display plug/unplug and enumeration-order changes. None when the OS
    /// denies the query (remote sessions, non-WDDM drivers).
    #[serde(default)]
    pub persistent_id: Option<String>,
    /// Stable key used to pin the HUD: `persistent_id` when known, else
    /// `runtime_id`.
    #[serde(default)]
    pub screen_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_stable_injective_and_tauri_safe() {
        let a = hud_screen_window_label("hud-rail", "windows-display://?a#1");
        let b = hud_screen_window_label("hud-rail", "windows-display://?b#2");
        assert_ne!(a, b);
        assert!(a.starts_with("hud-rail-"));
        // Only label-safe characters survive; everything else is hex bytes.
        assert!(a["hud-rail-".len()..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric()));
    }
}
