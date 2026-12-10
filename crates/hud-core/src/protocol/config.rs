//! Persistent HUD configuration (`HudConfig`) and its serde defaults.
//! Split from `protocol.rs` for file-size hygiene; re-exported via `protocol::*`.

use super::{
    AppearanceMode, CustomPrice, DockSide, GlowEffect, GlowMode, GlowStyle, HudMode, MotionLevel,
    PanelDensity, PriceRegion, QuotaDisplay, RailSnapMode, ScreenLayoutOverride, ThemePreset,
    UsageStyle, DEFAULT_APPROVAL_TIMEOUT_SECS, DEFAULT_WSL_BRIDGE_PORT,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_true() -> bool { true }
fn default_rail_y_ratio() -> f64 { 0.42 }
fn default_screen_id() -> Option<String> { None }
fn default_timeout_secs() -> u64 { DEFAULT_APPROVAL_TIMEOUT_SECS }
fn default_daily_budget_usd() -> f64 { 10.0 }
fn default_wsl_bridge_port() -> u16 { DEFAULT_WSL_BRIDGE_PORT }
fn default_surface_opacity() -> f64 { 0.92 }
fn default_glow_warn_pct() -> u8 { 70 }
fn default_glow_danger_pct() -> u8 { 90 }
fn default_hotkey_toggle_drawer() -> String { "Alt+Shift+H".to_string() }
fn default_hotkey_approve_top() -> String { "Alt+Shift+Y".to_string() }
fn default_hotkey_deny_top() -> String { "Alt+Shift+N".to_string() }
fn default_hotkey_toggle_dock() -> String { "Alt+Shift+S".to_string() }
fn default_language() -> String { "system".to_string() }
fn default_fx_cny_per_usd() -> f64 { 7.2 }
fn default_ledger_retention_days() -> u32 { 365 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudConfig {
    #[serde(default)]
    pub dock_side: DockSide,
    #[serde(default = "default_rail_y_ratio")]
    pub rail_y_ratio: f64,
    #[serde(default)]
    pub dnd: bool,
    #[serde(default = "default_timeout_secs")]
    pub approval_timeout_secs: u64,
    #[serde(default)]
    pub drawer_pinned: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub toast_enabled: bool,
    #[serde(default)]
    pub auto_approve_safe: bool,
    #[serde(default)]
    pub global_allow_tools: Vec<String>,
    #[serde(default)]
    pub monitor_index: usize,
    /// Persistent display identity (`windows-display:<device path>`); preferred
    /// over the session-only `monitor_index` when the display is connected.
    #[serde(default = "default_screen_id")]
    pub screen_id: Option<String>,
    /// Show the rail on every connected display, not only the target one.
    #[serde(default)]
    pub hud_on_all_screens: bool,
    /// Per-screen layout overrides keyed by `MonitorInfoView.screen_id`.
    #[serde(default)]
    pub screen_overrides: BTreeMap<String, ScreenLayoutOverride>,
    #[serde(default = "default_true")]
    pub hide_on_fullscreen: bool,
    #[serde(default = "default_daily_budget_usd")]
    pub daily_budget_usd: f64,
    #[serde(default = "default_true")]
    pub wsl_bridge_enabled: bool,
    #[serde(default = "default_wsl_bridge_port")]
    pub wsl_bridge_port: u16,
    #[serde(default)]
    pub wsl_scan_enabled: bool,
    #[serde(default)]
    pub hud_mode: HudMode,
    #[serde(default)]
    pub appearance: AppearanceMode,
    #[serde(default)]
    pub glow_style: GlowStyle,
    #[serde(default)]
    pub glow_effect: GlowEffect,
    #[serde(default = "default_true")]
    pub living_bots: bool,
    #[serde(default)]
    pub theme: ThemePreset,
    #[serde(default = "default_surface_opacity")]
    pub surface_opacity: f64,
    #[serde(default)]
    pub motion_level: MotionLevel,
    #[serde(default)]
    pub glow_mode: GlowMode,
    #[serde(default = "default_glow_warn_pct")]
    pub glow_warn_pct: u8,
    #[serde(default = "default_glow_danger_pct")]
    pub glow_danger_pct: u8,
    #[serde(default)]
    pub rail_auto_hide: bool,
    #[serde(default)]
    pub rail_snap_mode: RailSnapMode,
    #[serde(default = "default_true")]
    pub hotkeys_enabled: bool,
    #[serde(default = "default_hotkey_toggle_drawer")]
    pub hotkey_toggle_drawer: String,
    #[serde(default = "default_hotkey_approve_top")]
    pub hotkey_approve_top: String,
    #[serde(default = "default_hotkey_deny_top")]
    pub hotkey_deny_top: String,
    #[serde(default = "default_hotkey_toggle_dock")]
    pub hotkey_toggle_dock: String,
    #[serde(default)]
    pub clipboard_watch: bool,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub relay_settings: BTreeMap<String, crate::agents::eco::plans_relays::RelaySettings>,
    #[serde(default)]
    pub antigravity_quota_engine: crate::agents::antigravity::quota_source::QuotaEngine,
    #[serde(default)]
    pub price_region: PriceRegion,
    #[serde(default = "default_fx_cny_per_usd")]
    pub fx_cny_per_usd: f64,
    /// Custom unit prices keyed by `model` (or `model#provider`), per 1M tokens.
    #[serde(default)]
    pub custom_prices: BTreeMap<String, CustomPrice>,
    /// Per-provider price multipliers for relayed traffic (0 < x <= 100).
    #[serde(default)]
    pub relay_multipliers: BTreeMap<String, f64>,
    /// Ledger retention window in days (usage events are pruned beyond it).
    #[serde(default = "default_ledger_retention_days")]
    pub ledger_retention_days: u32,
    // --- Agent HUD 0.7.1 resting HUD & HoverPanel visual settings ---
    #[serde(default)]
    pub usage_style: UsageStyle,
    #[serde(default = "super::visuals::default_mark_size")]
    pub mark_size: u16,
    #[serde(default = "super::visuals::default_logo_spacing")]
    pub logo_spacing: u16,
    #[serde(default = "super::visuals::default_ring_width")]
    pub ring_width: f32,
    #[serde(default)]
    pub separates_agents: bool,
    #[serde(default)]
    pub grey_numbers: bool,
    #[serde(default = "super::visuals::default_grey_number_opacity")]
    pub grey_number_opacity: f32,
    #[serde(default)]
    pub shortest_window_first: bool,
    #[serde(default)]
    pub panel_density: PanelDensity,
    #[serde(default = "super::visuals::default_panel_sections")]
    pub panel_sections: Vec<String>,
    #[serde(default = "default_true")]
    pub panel_show_reset: bool,
    #[serde(default)]
    pub agent_order: Vec<String>,
    #[serde(default)]
    pub quota_display: QuotaDisplay,
    #[serde(default = "default_true")]
    pub show_messages: bool,
    #[serde(default = "default_true")]
    pub show_requests: bool,
    #[serde(default = "default_true")]
    pub show_agent_flights: bool,
    #[serde(default)]
    pub auto_install_updates: bool,
    /// Per-client switches keyed by client id (`codex`, `codex-desktop`, …).
    /// Missing entries keep the historical default for that client.
    #[serde(default)]
    pub client_prefs: BTreeMap<String, ClientPreference>,
}

/// Saved switches for one client. `None` means “inherit the client default”.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientPreference {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub live: Option<bool>,
    #[serde(default)]
    pub notify_done: Option<bool>,
    #[serde(default)]
    pub answer: Option<bool>,
    #[serde(default)]
    pub auto_approve: Option<bool>,
    /// Absolute program path the person set for this client; it wins over
    /// automatic discovery until cleared. Old config files keep loading
    /// without it.
    #[serde(default)]
    pub program_path: Option<String>,
}

impl Default for ClientPreference {
    fn default() -> Self {
        Self { enabled: true, live: None, notify_done: None, answer: None, auto_approve: None, program_path: None }
    }
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            dock_side: DockSide::Right,
            rail_y_ratio: 0.42,
            dnd: false,
            approval_timeout_secs: DEFAULT_APPROVAL_TIMEOUT_SECS,
            drawer_pinned: false,
            sound_enabled: true,
            toast_enabled: true,
            auto_approve_safe: false,
            global_allow_tools: Vec::new(),
            monitor_index: 0,
            screen_id: default_screen_id(),
            hud_on_all_screens: false,
            screen_overrides: Default::default(),
            hide_on_fullscreen: true,
            daily_budget_usd: 10.0,
            wsl_bridge_enabled: true,
            wsl_bridge_port: DEFAULT_WSL_BRIDGE_PORT,
            wsl_scan_enabled: false,
            hud_mode: HudMode::Simple,
            appearance: AppearanceMode::System,
            glow_style: GlowStyle::Blur,
            glow_effect: GlowEffect::Breathe,
            living_bots: true,
            theme: ThemePreset::Obsidian,
            surface_opacity: 0.92,
            motion_level: MotionLevel::Full,
            glow_mode: GlowMode::Hybrid,
            glow_warn_pct: 70,
            glow_danger_pct: 90,
            rail_auto_hide: false,
            rail_snap_mode: RailSnapMode::Free,
            hotkeys_enabled: true,
            hotkey_toggle_drawer: default_hotkey_toggle_drawer(),
            hotkey_approve_top: default_hotkey_approve_top(),
            hotkey_deny_top: default_hotkey_deny_top(),
            hotkey_toggle_dock: default_hotkey_toggle_dock(),
            clipboard_watch: false,
            language: default_language(),
            relay_settings: Default::default(),
            antigravity_quota_engine: Default::default(),
            price_region: PriceRegion::International,
            fx_cny_per_usd: default_fx_cny_per_usd(),
            custom_prices: Default::default(),
            relay_multipliers: Default::default(),
            ledger_retention_days: default_ledger_retention_days(),
            usage_style: UsageStyle::Segments,
            mark_size: super::visuals::default_mark_size(),
            logo_spacing: super::visuals::default_logo_spacing(),
            ring_width: super::visuals::default_ring_width(),
            separates_agents: false,
            grey_numbers: false,
            grey_number_opacity: super::visuals::default_grey_number_opacity(),
            shortest_window_first: false,
            panel_density: PanelDensity::Normal,
            panel_sections: super::visuals::default_panel_sections(),
            panel_show_reset: true,
            agent_order: Vec::new(),
            quota_display: QuotaDisplay::Used,
            show_messages: true,
            show_requests: true,
            show_agent_flights: true,
            auto_install_updates: false,
            client_prefs: BTreeMap::new(),
        }
    }
}
