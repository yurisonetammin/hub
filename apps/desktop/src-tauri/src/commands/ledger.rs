//! Ledger analytics + pricing commands (split for file-size limits).
use crate::AppSharedState;
use hud_core::{AgentKind, HudSnapshot};
use tauri::State;

#[tauri::command]
pub fn ledger_statistics(
    state: State<'_, AppSharedState>,
    query: Option<hud_core::StatisticsQuery>,
) -> hud_core::StatisticsResponse {
    state
        .manager
        .ledger_statistics(&query.unwrap_or_default())
}

#[tauri::command]
pub fn ledger_session_usage(
    state: State<'_, AppSharedState>,
    limit: Option<usize>,
    client: Option<String>,
) -> Vec<hud_core::SessionUsageRef> {
    let limit = limit.unwrap_or(60).clamp(1, 300);
    match client {
        Some(id) => hud_core::clients::by_id(&id)
            .map(|client| state.manager.ledger_client_session_refs(limit, &client))
            .unwrap_or_default(),
        None => state.manager.ledger_session_refs(limit),
    }
}

#[tauri::command]
pub fn ledger_session_detail(
    state: State<'_, AppSharedState>,
    agent: AgentKind,
    session_id: String,
) -> Option<hud_core::SessionUsageDetail> {
    state.manager.ledger_session_detail(agent, &session_id)
}

#[tauri::command]
pub fn ledger_heatmap(state: State<'_, AppSharedState>) -> hud_core::HeatmapResponse {
    state.manager.ledger_heatmap()
}

#[tauri::command]
pub fn ledger_price_list(state: State<'_, AppSharedState>) -> hud_core::PriceListResponse {
    state.manager.ledger_price_list()
}

#[tauri::command]
pub fn set_ledger_pricing(
    state: State<'_, AppSharedState>,
    custom_prices: Option<std::collections::BTreeMap<String, hud_core::CustomPrice>>,
    relay_multipliers: Option<std::collections::BTreeMap<String, f64>>,
    price_region: Option<hud_core::PriceRegion>,
    fx_cny_per_usd: Option<f64>,
    ledger_retention_days: Option<u32>,
) -> HudSnapshot {
    let _ = state.manager.update_config(|c| {
        if let Some(v) = custom_prices {
            c.custom_prices = v;
        }
        if let Some(v) = relay_multipliers {
            c.relay_multipliers = v;
        }
        if let Some(v) = price_region {
            c.price_region = v;
        }
        if let Some(v) = fx_cny_per_usd {
            c.fx_cny_per_usd = v;
        }
        if let Some(v) = ledger_retention_days {
            c.ledger_retention_days = v;
        }
    });
    state.manager.snapshot()
}
