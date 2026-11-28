//! Snapshot forwarder: broadcast receiver -> Tauri events with quiet-round
//! clock heartbeats (split from `lib.rs` for file-size limits).
use crate::HudStateManager;
use hud_core::{HudConfig, HudSnapshot, SessionStatus};
use hud_l10n::tr;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast::Receiver;

type PositionFn = fn(&AppHandle, &HudConfig, bool);

pub fn spawn_forwarder(
    app_handle: AppHandle,
    manager: HudStateManager,
    rx: Receiver<HudSnapshot>,
    position_windows: PositionFn,
    is_fullscreen_busy: fn() -> bool,
) {
    tokio::task::spawn(forward_loop(app_handle, manager, rx, position_windows, is_fullscreen_busy));
}

async fn forward_loop(
    app_handle: AppHandle,
    mgr_sub: HudStateManager,
    mut rx: Receiver<HudSnapshot>,
    position_windows: PositionFn,
    is_fullscreen_busy: fn() -> bool,
) {

            tokio::task::spawn(async move {
                let mut prev_approval_count = 0usize;
                let mut previous_replies = std::collections::HashSet::new();
                // Quiet rounds: publish only a clock heartbeat instead of the
                // full JSON, so webviews keep their session array identity.
                let mut last_facts_json: Option<String> = None;
                while let Ok(snapshot) = rx.recv().await {
                    let cur_count = snapshot.approvals.len();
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

                    if (cur_count > prev_approval_count || new_reply)
                        && !snapshot.config.dnd
                        && !(snapshot.config.hide_on_fullscreen && is_fullscreen_busy())
                    {
                        let _ = mgr_sub.set_rail_collapsed(false);
                        if let Some(drawer) = app_handle.get_webview_window("hud-drawer") {
                            let cfg = mgr_sub.config();
                            position_windows(&app_handle, &cfg, false);
                            let _ = drawer.show();
                        }
                    }
                    prev_approval_count = cur_count;

                    if let Some(tray) = app_handle.tray_by_id("main-tray") {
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
                                pending = cur_count,
                                cost = cost_str
                            )
                        } else {
                            tr!(
                                "tray.tooltip",
                                running = running,
                                pending = cur_count,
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
            });
}
