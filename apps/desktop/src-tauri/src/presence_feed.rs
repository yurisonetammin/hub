//! Once a second, fold a lightweight desktop sample into the icon table.
//! A failed sample never starts a client and never keeps icons forever.

use hud_core::HudStateManager;
use hud_platform_win::agent_presence;
use std::time::Duration;

pub fn spawn(manager: HudStateManager) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let manager = manager.clone();
            let sampled = tauri::async_runtime::spawn_blocking(agent_presence::sample).await;
            match sampled {
                Ok(Ok(live)) => {
                    let seen = live.into_iter().map(|item| hud_core::state::PollSight {
                        agent: item.agent,
                        client_id: item.client_id.to_owned(),
                        instance_id: item.instance_id,
                        generation: item.generation,
                    }).collect();
                    manager.apply_presence(hud_core::state::PresenceEvent::Poll { seen });
                }
                _ => {
                    let at_ms = chrono::Utc::now().timestamp_millis();
                    manager.apply_presence(hud_core::state::PresenceEvent::ObserverFailed { at_ms });
                }
            }
        }
    });
}
