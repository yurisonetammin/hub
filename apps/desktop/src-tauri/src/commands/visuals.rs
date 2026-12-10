//! Tauri commands for Agent HUD 0.7.1 visual & HoverPanel configuration patches.

use crate::{hud_screens, position_windows, AppSharedState};
use hud_core::{apply_visual_patch, HudSnapshot, VisualConfigPatch};
use hud_platform_win::window::snap_rail_y_ratio;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn set_screen_notch_bubbles(
    state: State<'_, AppSharedState>,
    screen_id: String,
    merged: bool,
) -> HudSnapshot {
    if state.manager.screens().iter().any(|screen| screen.screen_id == screen_id) {
        state.manager.update_config(|config| {
            config.screen_overrides.entry(screen_id).or_default().merge_notch_bubbles = Some(merged);
        });
    }
    state.manager.snapshot()
}

/// Applies a partial visual/display/panel config patch, persists to `config.json`,
/// reconciles window layout if needed, and emits the updated snapshot.
#[tauri::command]
pub fn update_hud_visual_config(
    app: AppHandle,
    state: State<'_, AppSharedState>,
    patch: VisualConfigPatch,
) -> HudSnapshot {
    let mode_changed = patch.hud_mode.is_some();
    let snap_changed = patch.rail_snap_mode;
    let layout_changed = mode_changed
        || patch.mark_size.is_some()
        || patch.logo_spacing.is_some()
        || patch.usage_style.is_some()
        || patch.rail_auto_hide.is_some()
        || snap_changed.is_some();

    let cfg = state.manager.update_config(|c| {
        apply_visual_patch(c, patch);
        if let Some(snap_mode) = snap_changed {
            c.rail_y_ratio = snap_rail_y_ratio(c.rail_y_ratio, snap_mode);
        }
    });

    if !cfg.rail_auto_hide {
        let _ = state.manager.set_rail_collapsed(false);
    }
    if mode_changed {
        hud_screens::reconcile(&app, &state.manager);
    }
    if layout_changed {
        position_windows(&app, &cfg, state.manager.is_rail_collapsed());
    }
    state.manager.snapshot()
}
