//! The global hotkey callback (moved out of `lib.rs` for the file-size limit):
//! every action the HotkeyManager reports is handled here.
use crate::{position_windows, toggle_drawer};
use hud_core::{HotkeyAction, HudStateManager};
use hud_l10n::tr;
use hud_platform_win::{hotkey::HotkeyManager, notify::show_windows_toast};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) fn start(app: &AppHandle, manager: &HudStateManager) -> Arc<HotkeyManager> {
    let app_hk = app.clone();
    let mgr_hk = manager.clone();
    Arc::new(HotkeyManager::start(move |action| match action {
        HotkeyAction::CaptureClipboard => crate::inspector::clipboard::shortcut(app_hk.clone()),
        HotkeyAction::ToggleDrawer => {
            toggle_drawer(&app_hk, &mgr_hk);
        }
        HotkeyAction::ApproveTop => match crate::hud_attention::claim_hotkey(&mgr_hk, app_hk.try_state::<crate::workspace::Workspace>().as_deref(), true) {
            Ok(summary) => {
                let _ = app_hk.emit("hud://toast", tr!("hotkey.approved", summary = summary));
            }
            Err(msg) => {
                let _ = mgr_hk.set_rail_collapsed(false);
                let cfg = mgr_hk.config();
                position_windows(&app_hk, &cfg, false);
                if let Some(screen) = mgr_hk.screens().into_iter().find(|s| s.is_target) {
                    let _ = mgr_hk.set_screen_drawer_open(&screen.screen_id, true);
                }
                let _ = app_hk.emit("hud://toast", &msg);
                if cfg.toast_enabled && !cfg.dnd {
                    show_windows_toast(&tr!("hotkey.security_block_title"), &msg);
                }
            }
        },
        HotkeyAction::DenyTop => match crate::hud_attention::claim_hotkey(&mgr_hk, app_hk.try_state::<crate::workspace::Workspace>().as_deref(), false) {
            Ok(summary) => {
                let _ = app_hk.emit("hud://toast", tr!("hotkey.denied", summary = summary));
            }
            Err(msg) => {
                let _ = app_hk.emit("hud://toast", &msg);
            }
        },
        HotkeyAction::ToggleDock => {
            let _ = mgr_hk.set_rail_collapsed(false);
            let cfg = mgr_hk.update_config(|c| {
                c.dock_side = c.dock_side.next();
            });
            position_windows(&app_hk, &cfg, false);
        }
    }))
}
