//! Visual, appearance, motion, and form-factor configuration enums & patches.
//! Split from `protocol.rs` for file-size hygiene.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum HudMode {
    #[default]
    Simple,
    Notch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlowStyle {
    #[default]
    Blur,
    Dots,
    Ascii,
    Blocks,
    Braille,
    Binary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlowEffect {
    #[default]
    Breathe,
    Flow,
    Scan,
    Ripple,
    Shimmer,
    Boot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreset {
    #[default]
    Obsidian,
    Cyber,
    Slate,
    Warm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MotionLevel {
    #[default]
    Full,
    Subtle,
    Reduced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlowMode {
    #[default]
    Hybrid,
    Status,
    Quota,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RailSnapMode {
    #[default]
    Free,
    Thirds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UsageStyle {
    Rings,
    #[default]
    Segments,
    Bars,
    Numbers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PanelDensity {
    Comfortable,
    #[default]
    Normal,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum QuotaDisplay {
    #[default]
    Used,
    Remaining,
}

pub const VALID_PANEL_SECTIONS: &[&str] = &[
    "blocks",
    "tokens",
    "sessions",
    "quotaHistory",
    "planValue",
];

pub(crate) fn default_mark_size() -> u16 { 22 }
pub(crate) fn default_logo_spacing() -> u16 { 10 }
pub(crate) fn default_ring_width() -> f32 { 1.5 }
pub(crate) fn default_grey_number_opacity() -> f32 { 0.65 }
pub(crate) fn default_panel_sections() -> Vec<String> {
    vec!["blocks".into(), "tokens".into(), "sessions".into()]
}

/// Partial update payload for HUD visual, display, and hover-panel settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VisualConfigPatch {
    pub hud_mode: Option<HudMode>,
    pub appearance: Option<AppearanceMode>,
    pub glow_style: Option<GlowStyle>,
    pub glow_effect: Option<GlowEffect>,
    pub living_bots: Option<bool>,
    pub theme: Option<ThemePreset>,
    pub surface_opacity: Option<f64>,
    pub motion_level: Option<MotionLevel>,
    pub glow_mode: Option<GlowMode>,
    pub glow_warn_pct: Option<u8>,
    pub glow_danger_pct: Option<u8>,
    pub rail_auto_hide: Option<bool>,
    pub rail_snap_mode: Option<RailSnapMode>,
    pub usage_style: Option<UsageStyle>,
    pub mark_size: Option<u16>,
    pub logo_spacing: Option<u16>,
    pub ring_width: Option<f32>,
    pub separates_agents: Option<bool>,
    pub grey_numbers: Option<bool>,
    pub grey_number_opacity: Option<f32>,
    pub shortest_window_first: Option<bool>,
    pub panel_density: Option<PanelDensity>,
    pub panel_sections: Option<Vec<String>>,
    pub panel_show_reset: Option<bool>,
    pub agent_order: Option<Vec<String>>,
    pub quota_display: Option<QuotaDisplay>,
    pub show_messages: Option<bool>,
    pub show_requests: Option<bool>,
    pub show_agent_flights: Option<bool>,
}

/// Applies all present fields of `patch` onto `cfg` and clamps bounds.
pub fn apply_visual_patch(cfg: &mut super::HudConfig, patch: VisualConfigPatch) {
    if let Some(v) = patch.hud_mode { cfg.hud_mode = v; }
    if let Some(v) = patch.appearance { cfg.appearance = v; }
    if let Some(v) = patch.glow_style { cfg.glow_style = v; }
    if let Some(v) = patch.glow_effect { cfg.glow_effect = v; }
    if let Some(v) = patch.living_bots { cfg.living_bots = v; }
    if let Some(v) = patch.theme { cfg.theme = v; }
    if let Some(v) = patch.surface_opacity { cfg.surface_opacity = v; }
    if let Some(v) = patch.motion_level { cfg.motion_level = v; }
    if let Some(v) = patch.glow_mode { cfg.glow_mode = v; }
    if let Some(v) = patch.glow_warn_pct { cfg.glow_warn_pct = v; }
    if let Some(v) = patch.glow_danger_pct { cfg.glow_danger_pct = v; }
    if let Some(v) = patch.rail_auto_hide { cfg.rail_auto_hide = v; }
    if let Some(v) = patch.rail_snap_mode { cfg.rail_snap_mode = v; }
    if let Some(v) = patch.usage_style { cfg.usage_style = v; }
    if let Some(v) = patch.mark_size { cfg.mark_size = v; }
    if let Some(v) = patch.logo_spacing { cfg.logo_spacing = v; }
    if let Some(v) = patch.ring_width { cfg.ring_width = v; }
    if let Some(v) = patch.separates_agents { cfg.separates_agents = v; }
    if let Some(v) = patch.grey_numbers { cfg.grey_numbers = v; }
    if let Some(v) = patch.grey_number_opacity { cfg.grey_number_opacity = v; }
    if let Some(v) = patch.shortest_window_first { cfg.shortest_window_first = v; }
    if let Some(v) = patch.panel_density { cfg.panel_density = v; }
    if let Some(v) = patch.panel_sections { cfg.panel_sections = v; }
    if let Some(v) = patch.panel_show_reset { cfg.panel_show_reset = v; }
    if let Some(v) = patch.agent_order { cfg.agent_order = v; }
    if let Some(v) = patch.quota_display { cfg.quota_display = v; }
    if let Some(v) = patch.show_messages { cfg.show_messages = v; }
    if let Some(v) = patch.show_requests { cfg.show_requests = v; }
    if let Some(v) = patch.show_agent_flights { cfg.show_agent_flights = v; }
    sanitize_visual_config(cfg);
}

/// Enforces valid numeric ranges, known section ids, and deduplicated ordering.
pub fn sanitize_visual_config(cfg: &mut super::HudConfig) {
    cfg.mark_size = cfg.mark_size.clamp(16, 60);
    cfg.logo_spacing = cfg.logo_spacing.clamp(2, 32);
    cfg.ring_width = if cfg.ring_width.is_finite() {
        cfg.ring_width.clamp(1.0, 4.0)
    } else {
        default_ring_width()
    };
    cfg.grey_number_opacity = if cfg.grey_number_opacity.is_finite() {
        cfg.grey_number_opacity.clamp(0.25, 1.0)
    } else {
        default_grey_number_opacity()
    };

    let mut seen_sections = HashSet::new();
    cfg.panel_sections.retain(|item| {
        VALID_PANEL_SECTIONS.contains(&item.as_str()) && seen_sections.insert(item.clone())
    });

    let mut seen_agents = HashSet::new();
    cfg.agent_order = cfg
        .agent_order
        .iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty() && seen_agents.insert(item.clone()))
        .take(64)
        .collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::HudConfig;

    #[test]
    fn legacy_hud_config_json_deserializes_with_visual_defaults() {
        let legacy = r#"{"dock_side":"left","dnd":true,"theme":"cyber"}"#;
        let cfg: HudConfig = serde_json::from_str(legacy).expect("legacy config should parse");
        assert_eq!(cfg.hud_mode, HudMode::Simple);
        assert_eq!(cfg.appearance, AppearanceMode::System);
        assert_eq!(cfg.glow_style, GlowStyle::Blur);
        assert_eq!(cfg.glow_effect, GlowEffect::Breathe);
        assert!(cfg.living_bots);
        assert!(cfg.dnd);
        assert_eq!(cfg.theme, ThemePreset::Cyber);
        assert_eq!(cfg.usage_style, UsageStyle::Segments);
        assert_eq!(cfg.mark_size, 22);
        assert_eq!(cfg.logo_spacing, 10);
        assert!((cfg.ring_width - 1.5).abs() < 1e-6);
        assert!(!cfg.separates_agents);
        assert!(!cfg.grey_numbers);
        assert!((cfg.grey_number_opacity - 0.65).abs() < 1e-6);
        assert!(!cfg.shortest_window_first);
        assert_eq!(cfg.panel_density, PanelDensity::Normal);
        assert_eq!(cfg.panel_sections, vec!["blocks", "tokens", "sessions"]);
        assert!(cfg.panel_show_reset);
        assert!(cfg.agent_order.is_empty());
        assert_eq!(cfg.quota_display, QuotaDisplay::Used);
        assert!(cfg.show_messages);
        assert!(cfg.show_requests);
        assert!(cfg.show_agent_flights);
    }

    #[test]
    fn empty_hud_config_json_matches_default() {
        let cfg: HudConfig = serde_json::from_str("{}").expect("empty config should parse");
        let def = HudConfig::default();
        assert_eq!(cfg.hud_mode, def.hud_mode);
        assert_eq!(cfg.appearance, def.appearance);
        assert_eq!(cfg.glow_style, def.glow_style);
        assert_eq!(cfg.glow_effect, def.glow_effect);
        assert_eq!(cfg.living_bots, def.living_bots);
        assert_eq!(cfg.usage_style, def.usage_style);
        assert_eq!(cfg.mark_size, def.mark_size);
        assert_eq!(cfg.logo_spacing, def.logo_spacing);
        assert!((cfg.ring_width - def.ring_width).abs() < 1e-6);
        assert_eq!(cfg.panel_density, def.panel_density);
        assert_eq!(cfg.panel_sections, def.panel_sections);
        assert_eq!(cfg.quota_display, def.quota_display);
    }

    #[test]
    fn visual_enums_serialize_to_expected_lowercase_strings() {
        assert_eq!(serde_json::to_string(&HudMode::Notch).unwrap(), "\"notch\"");
        assert_eq!(serde_json::to_string(&HudMode::Simple).unwrap(), "\"simple\"");
        assert_eq!(serde_json::to_string(&AppearanceMode::System).unwrap(), "\"system\"");
        assert_eq!(serde_json::to_string(&AppearanceMode::Light).unwrap(), "\"light\"");
        assert_eq!(serde_json::to_string(&AppearanceMode::Dark).unwrap(), "\"dark\"");
        assert_eq!(serde_json::to_string(&GlowStyle::Braille).unwrap(), "\"braille\"");
        assert_eq!(serde_json::to_string(&GlowStyle::Binary).unwrap(), "\"binary\"");
        assert_eq!(serde_json::to_string(&GlowEffect::Shimmer).unwrap(), "\"shimmer\"");
        assert_eq!(serde_json::to_string(&GlowEffect::Boot).unwrap(), "\"boot\"");
        assert_eq!(serde_json::to_string(&UsageStyle::Rings).unwrap(), "\"rings\"");
        assert_eq!(serde_json::to_string(&UsageStyle::Segments).unwrap(), "\"segments\"");
        assert_eq!(serde_json::to_string(&UsageStyle::Bars).unwrap(), "\"bars\"");
        assert_eq!(serde_json::to_string(&UsageStyle::Numbers).unwrap(), "\"numbers\"");
        assert_eq!(serde_json::to_string(&PanelDensity::Comfortable).unwrap(), "\"comfortable\"");
        assert_eq!(serde_json::to_string(&PanelDensity::Normal).unwrap(), "\"normal\"");
        assert_eq!(serde_json::to_string(&PanelDensity::Compact).unwrap(), "\"compact\"");
        assert_eq!(serde_json::to_string(&QuotaDisplay::Used).unwrap(), "\"used\"");
        assert_eq!(serde_json::to_string(&QuotaDisplay::Remaining).unwrap(), "\"remaining\"");
    }

    #[test]
    fn visual_patch_clamps_bounds_and_sanitizes_lists() {
        let mut cfg = HudConfig::default();
        apply_visual_patch(
            &mut cfg,
            VisualConfigPatch {
                usage_style: Some(UsageStyle::Rings),
                mark_size: Some(200),
                logo_spacing: Some(0),
                ring_width: Some(9.5),
                grey_number_opacity: Some(0.05),
                panel_density: Some(PanelDensity::Compact),
                panel_sections: Some(vec![
                    "planValue".into(),
                    "unknownSection".into(),
                    "blocks".into(),
                    "planValue".into(),
                ]),
                agent_order: Some(vec![
                    " codex ".into(),
                    "".into(),
                    "claude_code".into(),
                    "codex".into(),
                ]),
                quota_display: Some(QuotaDisplay::Remaining),
                show_messages: Some(false),
                show_requests: Some(false),
                show_agent_flights: Some(false),
                ..Default::default()
            },
        );
        assert_eq!(cfg.usage_style, UsageStyle::Rings);
        assert_eq!(cfg.mark_size, 60);
        assert_eq!(cfg.logo_spacing, 2);
        assert!((cfg.ring_width - 4.0).abs() < 1e-6);
        assert!((cfg.grey_number_opacity - 0.25).abs() < 1e-6);
        assert_eq!(cfg.panel_density, PanelDensity::Compact);
        assert_eq!(cfg.panel_sections, vec!["planValue", "blocks"]);
        assert_eq!(cfg.agent_order, vec!["codex", "claude_code"]);
        assert_eq!(cfg.quota_display, QuotaDisplay::Remaining);
        assert!(!cfg.show_messages);
        assert!(!cfg.show_requests);
        assert!(!cfg.show_agent_flights);

        // Lower clamps & non-finite floats fall back safely.
        apply_visual_patch(
            &mut cfg,
            VisualConfigPatch {
                mark_size: Some(4),
                logo_spacing: Some(99),
                ring_width: Some(f32::NAN),
                grey_number_opacity: Some(f32::INFINITY),
                ..Default::default()
            },
        );
        assert_eq!(cfg.mark_size, 16);
        assert_eq!(cfg.logo_spacing, 32);
        assert!((cfg.ring_width - 1.5).abs() < 1e-6);
        assert!((cfg.grey_number_opacity - 0.65).abs() < 1e-6);
    }
}
