//! Per-screen HUD state: the monitor catalog the host pushes, the per-screen
//! snapshot view, and the runtime rail collapse of non-target screens.
//! Split from `state.rs` for size.
use super::HudStateInner;
use crate::protocol::{hud_screen_window_label, AgentKind, DockSide, HudConfig, MonitorInfoView, ScreenHudView, ScreenLayoutOverride};
use crate::state::HudStateManager;

impl HudStateManager {
    /// Host pushes its monitor catalog; the per-screen snapshot view and the
    /// target resolution follow it. Broadcasts only when the view changed.
    pub fn sync_screens(&self, monitors: Vec<MonitorInfoView>) -> Vec<ScreenHudView> {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let changed = guard.monitors != monitors;
        guard.monitors = monitors;
        let screens = Self::build_screens_locked(&guard);
        if changed || screens != guard.screens {
            guard.screens = screens.clone();
            self.broadcast_locked(&mut guard);
        }
        guard.screens.clone()
    }

    pub fn screens(&self) -> Vec<ScreenHudView> {
        self.inner
            .lock()
            .expect("HudStateInner mutex poisoned")
            .screens
            .clone()
    }

    /// Runtime rail collapse of a non-target screen (the target one goes
    /// through `set_rail_collapsed`).
    pub fn set_screen_collapsed(&self, screen_id: &str, collapsed: bool) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.screen_collapsed.get(screen_id) == Some(&collapsed) {
            return false;
        }
        guard.screen_collapsed.insert(screen_id.to_string(), collapsed);
        self.broadcast_locked(&mut guard);
        true
    }

    pub fn is_screen_collapsed(&self, screen_id: &str) -> bool {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.config.screen_id.as_deref() == Some(screen_id) {
            return guard.rail_collapsed;
        }
        guard
            .screen_collapsed
            .get(screen_id)
            .copied()
            .unwrap_or(false)
    }

    /// Expands or collapses one screen's in-canvas drawer.
    pub fn set_screen_drawer_open(&self, screen_id: &str, open: bool) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.screen_drawer_open.get(screen_id) == Some(&open) {
            return false;
        }
        guard.screen_drawer_open.insert(screen_id.to_string(), open);
        self.broadcast_locked(&mut guard);
        true
    }

    /// Whether any screen's drawer is expanded right now.
    pub fn is_any_drawer_open(&self) -> bool {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.screen_drawer_open.values().any(|open| *open)
    }

    /// Narrows one screen's rail to these agents; an empty list shows all.
    pub fn set_screen_agent_filter(&self, screen_id: &str, agents: Vec<AgentKind>) -> HudConfig {
        self.update_config(|config| {
            let entry = config
                .screen_overrides
                .entry(screen_id.to_string())
                .or_default();
            entry.agent_filter = (!agents.is_empty()).then_some(agents);
            if *entry == ScreenLayoutOverride::default() {
                config.screen_overrides.remove(screen_id);
            }
        })
    }

    /// Enables or disables the rail on one display.
    pub fn set_screen_enabled(&self, screen_id: &str, enabled: bool) -> HudConfig {
        self.update_config(|config| {
            let entry = config
                .screen_overrides
                .entry(screen_id.to_string())
                .or_default();
            entry.enabled = Some(enabled);
        })
    }

    /// Writes one display's layout override; `None` leaves the field as is.
    pub fn set_screen_layout(
        &self,
        screen_id: &str,
        dock_side: Option<DockSide>,
        rail_y_ratio: Option<f64>,
        drawer_pinned: Option<bool>,
    ) -> HudConfig {
        self.update_config(|config| {
            let entry = config
                .screen_overrides
                .entry(screen_id.to_string())
                .or_default();
            if dock_side.is_some() {
                entry.dock_side = dock_side;
            }
            if let Some(ratio) = rail_y_ratio {
                entry.rail_y_ratio = Some(ratio.clamp(0.05, 0.92));
            }
            if drawer_pinned.is_some() {
                entry.drawer_pinned = drawer_pinned;
            }
            if *entry == ScreenLayoutOverride::default() {
                config.screen_overrides.remove(screen_id);
            }
        })
    }

    /// Rebuilds the per-screen HUD view from the host's monitor catalog, the
    /// per-screen config overrides, and the runtime rail states.
    pub(super) fn build_screens_locked(guard: &HudStateInner) -> Vec<ScreenHudView> {
        let last_index = guard.monitors.len().saturating_sub(1);
        guard
            .monitors
            .iter()
            .map(|monitor| {
                let is_target = match guard.config.screen_id.as_deref() {
                    Some(id) => monitor.screen_id == id,
                    None => monitor.index == guard.config.monitor_index.min(last_index),
                };
                let fallback = guard.config.screen_overrides.get(&monitor.screen_id);
                let enabled = fallback
                    .and_then(|o| o.enabled)
                    .unwrap_or(guard.config.hud_on_all_screens || is_target);
                let agent_filter = fallback
                    .and_then(|o| o.agent_filter.clone())
                    .unwrap_or_default();
                ScreenHudView {
                    screen_id: monitor.screen_id.clone(),
                    window_label: if is_target {
                        "hud-rail".to_string()
                    } else {
                        hud_screen_window_label("hud-rail", &monitor.screen_id)
                    },
                    index: monitor.index,
                    name: monitor.name.clone(),
                    is_primary: monitor.is_primary,
                    enabled,
                    merge_notch_bubbles: fallback.and_then(|o| o.merge_notch_bubbles).unwrap_or(true),
                    is_target,
                    dock_side: fallback
                        .and_then(|o| o.dock_side)
                        .unwrap_or(guard.config.dock_side),
                    rail_y_ratio: fallback
                        .and_then(|o| o.rail_y_ratio)
                        .unwrap_or(guard.config.rail_y_ratio),
                    drawer_pinned: fallback
                        .and_then(|o| o.drawer_pinned)
                        .unwrap_or(guard.config.drawer_pinned),
                    rail_collapsed: if is_target {
                        guard.rail_collapsed
                    } else {
                        guard
                            .screen_collapsed
                            .get(&monitor.screen_id)
                            .copied()
                            .unwrap_or(false)
                    },
                    drawer_open: guard
                        .screen_drawer_open
                        .get(&monitor.screen_id)
                        .copied()
                        .unwrap_or(false),
                    agent_filter,
                }
            })
            .collect()
    }

}
