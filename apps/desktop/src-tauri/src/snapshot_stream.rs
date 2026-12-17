//! Snapshot forwarder: broadcast receiver -> Tauri events with quiet-round
//! clock heartbeats (split from `lib.rs` for file-size limits).
use crate::HudStateManager;
use hud_core::{HudConfig, HudSnapshot, SessionStatus};
use hud_l10n::tr;
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::Receiver;

type PositionFn = fn(&AppHandle, &HudConfig, bool);

pub fn spawn_forwarder(
    app_handle: AppHandle,
    manager: HudStateManager,
    rx: Receiver<HudSnapshot>,
    position_windows: PositionFn,
    is_fullscreen_busy: fn() -> bool,
) {
    tauri::async_runtime::spawn(forward_loop(app_handle, manager, rx, position_windows, is_fullscreen_busy));
}

async fn forward_loop(
    app_handle: AppHandle,
    mgr_sub: HudStateManager,
    mut rx: Receiver<HudSnapshot>,
    position_windows: PositionFn,
    is_fullscreen_busy: fn() -> bool,
) {
    let mut previous_approvals = std::collections::HashSet::new();
    let mut previous_replies = std::collections::HashSet::new();
    let mut announced = std::collections::HashSet::new();
    let mut attention = crate::hud_attention::watch();
    // Quiet rounds: publish only a clock heartbeat instead of the
    // full JSON, so webviews keep their session array identity.
    let mut last_facts_json: Option<String> = None;
    loop {
        let snapshot = tokio::select! {
            _ = attention.recv() => {
                reveal_attention(&app_handle, &mgr_sub, position_windows, is_fullscreen_busy, &mut announced);
                continue;
            }
            incoming = rx.recv() => match incoming {
                Ok(snapshot) => snapshot,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => mgr_sub.snapshot(),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        };
        crate::hud_attention::ingest_snapshot(&snapshot);
        let approval_ids = snapshot.approvals.iter().map(|item| item.id.clone()).collect::<std::collections::HashSet<_>>();
        let cur_count = approval_ids.len();
        let replies = snapshot.sessions.iter().filter_map(|session| {
            session.reply_preview.as_ref().filter(|reply| !reply.dismissed)
                .map(|reply| reply.id.clone())
        }).collect::<std::collections::HashSet<_>>();
        let new_reply = replies.iter().any(|id| !previous_replies.contains(id));
        previous_replies = replies;
        if (cur_count > 0 || snapshot.config.drawer_pinned) && snapshot.rail_collapsed {
            let _ = mgr_sub.set_rail_collapsed(false);
            position_windows(&app_handle, &snapshot.config, false);
        }

        let added_approval = approval_ids.iter().any(|id| !previous_approvals.contains(id));
        if (added_approval || new_reply)
            && !snapshot.config.dnd
            && !(snapshot.config.hide_on_fullscreen && is_fullscreen_busy())
        {
            let _ = mgr_sub.set_rail_collapsed(false);
            let cfg = mgr_sub.config();
            position_windows(&app_handle, &cfg, false);
            if let Some(screen) = mgr_sub.screens().into_iter().find(|s| s.is_target) {
                let _ = mgr_sub.set_screen_drawer_open(&screen.screen_id, true);
            }
        }
        previous_approvals = approval_ids;

        if let Some(tray) = app_handle.tray_by_id("main-tray") {
            let pending = cur_count + crate::hud_attention::pending_count();
            let running = snapshot
                .sessions
                .iter()
                .filter(|s| s.status == SessionStatus::Running)
                .count();
            let cost_str = format!("{:.2}", snapshot.usage.today_cost_usd);
            let tooltip = if snapshot.config.dnd {
                tr!(
                    "tray.tooltip_dnd",
                    running = running,
                    pending = pending,
                    cost = cost_str
                )
            } else {
                tr!(
                    "tray.tooltip",
                    running = running,
                    pending = pending,
                    cost = cost_str
                )
            };
            let _ = tray.set_tooltip(Some(&tooltip));
        }

        // Fact-change detection: compare the projection with the
        // previous one, ignoring the volatile generated timestamp.
        let facts_json = match serde_json::to_value(&snapshot) {
            Ok(mut value) => {
                if let Some(obj) = value.as_object_mut() {
                    obj.remove("generated_at_ms");
                }
                serde_json::to_string(&value).unwrap_or_default()
            }
            Err(_) => String::new(),
        };
        let unchanged = last_facts_json.as_deref() == Some(facts_json.as_str());
        last_facts_json = Some(facts_json);
        if unchanged {
            let _ = app_handle.emit("hud://clock", &snapshot.generated_at_ms);
        } else {
            let _ = app_handle.emit("hud://snapshot", &snapshot);
        }
    }
}

fn reveal_attention(
    app: &AppHandle,
    manager: &HudStateManager,
    position_windows: PositionFn,
    fullscreen: fn() -> bool,
    announced: &mut std::collections::HashSet<String>,
) {
    let config = manager.config();
    if config.dnd || (config.hide_on_fullscreen && fullscreen()) { return; }
    let mut fresh = false;
    for card in crate::hud_attention::cards() {
        let waiting = card.source == "managed" && matches!(card.phase, crate::hud_attention::Phase::Open | crate::hud_attention::Phase::External);
        let unread = card.source == "task" && card.phase == crate::hud_attention::Phase::Finished && !card.seen;
        if (waiting || unread) && announced.insert(card.id.clone()) { fresh = true; }
    }
    if !fresh { return; }
    let _ = manager.set_rail_collapsed(false);
    position_windows(app, &config, false);
    if let Some(screen) = manager.screens().into_iter().find(|screen| screen.is_target) {
        let _ = manager.set_screen_drawer_open(&screen.screen_id, true);
    }
}
