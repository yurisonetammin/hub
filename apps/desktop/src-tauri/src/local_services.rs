use crate::AppSharedState;
use hud_core::{state::IpcAction, ApprovalDecision, HudConfig, IpcResponse};
use hud_platform_win::http_ipc::{load_or_create_bridge_token, start_http_ipc_server};
use std::{path::Path, sync::Arc};

pub fn start_wsl_bridge(shared: &AppSharedState, config: &HudConfig, config_dir: Option<&Path>) {
    if !config.wsl_bridge_enabled {
        return;
    }
    let ipc = shared.manager.clone();
    let state = shared.manager.clone();
    let port = config.wsl_bridge_port;
    let token = load_or_create_bridge_token(config_dir);
    let port_store = Arc::clone(&shared.http_bridge_port);
    let token_store = Arc::clone(&shared.http_bridge_token);
    tauri::async_runtime::spawn(async move {
        match start_http_ipc_server(port, token.clone(), move |req| {
            let manager = ipc.clone();
            async move {
                match manager.handle_ipc_request(req) {
                    IpcAction::Immediate(response) => response,
                    IpcAction::AwaitApproval(rx) => {
                        let decision = rx.await.unwrap_or(ApprovalDecision::Fallback);
                        IpcResponse::ApprovalResult { decision }
                    }
                }
            }
        })
        .await
        {
            Ok(bound_port) => {
                let url = format!("http://127.0.0.1:{bound_port}");
                *port_store.lock().unwrap() = Some(bound_port);
                *token_store.lock().unwrap() = Some(token.clone());
                state.set_http_bridge_info(Some(url), Some(token));
            }
            Err(err) => tracing::warn!("WSL HTTP IPC bridge failed to bind: {err}"),
        }
    });
}
