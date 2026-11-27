//! Official Codex account & quota reader: merges live `codex app-server`
//! (`limits_rpc.rs`), `auth.json` JWT identity claims, and rollout `token_count`
//! session limits across all discovered `CODEX_HOME` directories.
pub use super::limits_rpc::find_codex_executable;
use super::limits_rpc::query_app_server_home;
use super::providers::discover_codex_homes;
use super::session_limits::{
    canonical_codex_account_id, parse_rate_limits_to_view, read_home_session_limits,
};
use crate::agents::types::{AccountQuotaView, QuotaStatus, ScanContext};
use crate::protocol::AgentKind;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Polls Codex accounts across all discovered `CODEX_HOME` directories, merging
/// live `codex app-server` rate limits with session-log fallback readings.
pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let homes = discover_codex_homes(ctx);
    if homes.is_empty() {
        return Vec::new();
    }
    let codex_bin = find_codex_executable();
    let mut merged: Vec<AccountQuotaView> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();

    for home in &homes {
        let home_views = poll_single_home(home, codex_bin.as_deref(), ctx.now_ms);
        for view in home_views {
            merge_account_view(&mut merged, &mut index_by_id, view);
        }
    }
    merged
}

/// Polls a single `CODEX_HOME` directory: live `app-server` if available, plus
/// rollout `token_count` session limits (standing in for Codex Desktop or when
/// CLI is unsigned/unavailable).
pub fn poll_single_home(
    codex_home: &Path,
    codex_bin: Option<&Path>,
    now_ms: i64,
) -> Vec<AccountQuotaView> {
    let session_views = read_home_session_limits(codex_home, now_ms);
    let live = codex_bin.and_then(|exe| query_app_server_home(exe, codex_home, now_ms));

    let mut out = Vec::new();
    let mut seen = HashMap::new();
    if let Some(live_view) = live {
        // When the CLI has no ChatGPT plan (API key / custom provider / unsigned)
        // and Desktop sessions already recorded a valid account, let sessions lead.
        let keep_live = !live_view.windows.is_empty() || session_views.is_empty();
        if keep_live {
            merge_account_view(&mut out, &mut seen, live_view);
        }
    }
    for view in session_views {
        merge_account_view(&mut out, &mut seen, view);
    }
    out
}

fn merge_account_view(
    out: &mut Vec<AccountQuotaView>,
    index_by_id: &mut HashMap<String, usize>,
    incoming: AccountQuotaView,
) {
    if let Some(&idx) = index_by_id.get(&incoming.id) {
        let existing = &mut out[idx];
        if existing.windows.is_empty() && !incoming.windows.is_empty() {
            existing.windows = incoming.windows;
            existing.status = incoming.status;
        }
        if existing.account_label.as_deref().is_none_or(|l| !l.contains('@'))
            && incoming.account_label.as_deref().is_some_and(|l| l.contains('@'))
        {
            existing.account_label = incoming.account_label;
        }
        if existing.plan.is_none() {
            existing.plan = incoming.plan;
        }
        if incoming.updated_at_ms > existing.updated_at_ms {
            existing.updated_at_ms = incoming.updated_at_ms;
        }
        return;
    }
    let idx = out.len();
    index_by_id.insert(incoming.id.clone(), idx);
    out.push(incoming);
}

/// Extracts `(account_id, email)` from `<codex_home>/auth.json` without sending
/// any credentials over the network.
pub fn read_auth_identity(codex_home: &Path) -> (Option<String>, Option<String>) {
    let Ok(bytes) = fs::read(codex_home.join("auth.json")) else {
        return (None, None);
    };
    let Ok(auth) = serde_json::from_slice::<Value>(&bytes) else {
        return (None, None);
    };
    let tokens = &auth["tokens"];
    let workspace = tokens["account_id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let email = tokens["id_token"]
        .as_str()
        .and_then(decode_jwt_claims)
        .and_then(|claims| claims["email"].as_str().map(str::trim).map(str::to_owned))
        .filter(|s| !s.is_empty());
    (workspace, email)
}

/// Decodes the middle payload segment of a JWT into JSON claims.
pub fn decode_jwt_claims(token: &str) -> Option<Value> {
    let payload_b64 = token.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&decoded).ok()
}

/// Completes missing `(workspace, email)` from `auth.json` only when they match
/// the same account, preventing accidental merging of unrelated workspaces.
pub fn complete_identity(
    codex_home: &Path,
    workspace: Option<&str>,
    email: Option<&str>,
) -> (Option<String>, Option<String>) {
    let mut ws = workspace
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut em = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if ws.is_some() && em.is_some() {
        return (ws, em);
    }
    let (own_ws, own_em) = read_auth_identity(codex_home);
    if ws.is_none()
        && (em.is_none()
            || own_em
                .as_deref()
                .zip(em.as_deref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
    {
        ws = own_ws.clone();
    }
    if em.is_none() && ws.is_some() && ws == own_ws {
        em = own_em;
    }
    (ws, em)
}

/// Parses `codex app-server` JSON-RPC outputs (`limits`, `account`, `refused`,
/// `requires_openai_auth`) into an `AccountQuotaView`.
pub fn interpret_app_server_result(
    codex_home: &Path,
    limits: Option<&Value>,
    account: &Value,
    refused: Option<&str>,
    requires_openai_auth: Option<bool>,
    now_ms: i64,
) -> Option<AccountQuotaView> {
    if let Some(lim) = limits {
        let (ws, em) = complete_identity(
            codex_home,
            lim["accountId"].as_str(),
            account["email"].as_str(),
        );
        let mut enriched_limits = lim.clone();
        if enriched_limits["accountId"]
            .as_str()
            .is_none_or(str::is_empty)
        {
            if let Some(ref w) = ws {
                enriched_limits["accountId"] = json!(w);
            }
        }
        return parse_rate_limits_to_view(
            &enriched_limits,
            account,
            em.as_deref(),
            None,
            codex_home,
            now_ms,
        );
    }

    let error_msg = refused?;
    let id = canonical_codex_account_id(None, account["email"].as_str(), codex_home);
    if requires_openai_auth == Some(true) && account.is_null() {
        return Some(AccountQuotaView {
            id,
            agent: AgentKind::Codex,
            provider: "openai".to_string(),
            account_label: Some("Codex CLI".to_string()),
            plan: None,
            status: QuotaStatus::AuthRequired,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some("Codex is not signed in. Run `codex login` with ChatGPT.".to_string()),
            updated_at_ms: now_ms,
        });
    }
    let note = match account["type"].as_str() {
        Some("apiKey") => Some("Signed in with API key (no ChatGPT plan limits)".to_string()),
        Some("amazonBedrock") => {
            Some("Running on Amazon Bedrock (no ChatGPT plan limits)".to_string())
        }
        None if requires_openai_auth == Some(false) => {
            Some("Using custom model provider (no ChatGPT plan limits)".to_string())
        }
        _ => Some(format!("Codex: {error_msg}")),
    };
    let status = if matches!(account["type"].as_str(), Some("apiKey" | "amazonBedrock"))
        || requires_openai_auth == Some(false)
    {
        QuotaStatus::Unavailable
    } else {
        QuotaStatus::Error
    };
    Some(AccountQuotaView {
        id,
        agent: AgentKind::Codex,
        provider: "openai".to_string(),
        account_label: account["email"].as_str().map(str::to_owned),
        plan: account["planType"].as_str().map(str::to_owned),
        status,
        windows: Vec::new(),
        balance: None,
        balance_currency: None,
        note,
        updated_at_ms: now_ms,
    })
}
