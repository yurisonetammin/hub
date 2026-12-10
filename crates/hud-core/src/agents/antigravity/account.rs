use super::gemini_roots;
use super::quota_source::{self, QuotaEngine};
use super::quotas::{antigravity_account_id, parse_service_account};
use super::service::{self, ServiceReading};
use super::statusline::{discover_reports, parse_report, StatuslineAccount};
use super::{cli, os_probe};
use crate::agents::types::{AccountQuotaView, QuotaStatus, ScanContext};
use crate::AgentKind;
use serde_json::Value;
use std::collections::BTreeMap;

const MAX_OAUTH_JSON_BYTES: u64 = 64 * 1024;

pub fn poll_accounts(ctx: &ScanContext, engine: QuotaEngine) -> Vec<AccountQuotaView> {
    let (mut readings, provider, missing) = match engine {
        QuotaEngine::StatusLine => (
            resolve_accounts(Vec::new(), &discover_reports(ctx), None, ctx.now_ms, || None),
            quota_source::STATUS_LINE,
            "No Antigravity CLI status-line report was found.",
        ),
        QuotaEngine::LanguageServer => {
            let processes = os_probe::discover_processes();
            let daemons = service::load_saved_daemons(ctx);
            let servers = service::build_service_candidates(&processes, &daemons, os_probe::listening_ports);
            (
                resolve_accounts(service::query_service_candidates(&servers), &[], None, ctx.now_ms, || None),
                quota_source::LANGUAGE_SERVER,
                "No Antigravity language server returned quota information.",
            )
        }
        QuotaEngine::CliUsage => {
            let custom = crate::clients::saved_program_path("antigravity-cli").map(std::path::PathBuf::from)
                .filter(|path| path.is_absolute() && path.is_file());
            let executable = custom.or_else(|| {
                let running = service::running_cli_executable(&os_probe::discover_processes());
                cli::find_agy_executable(ctx, running.as_deref())
            });
            let mut reading = executable
                .and_then(|path| cli::invoke_cli_usage(&path, &cli_scope_path(ctx), ctx.now_ms).ok());
            if let Some(view) = reading.as_mut() {
                if let Some(email) = read_cli_email(ctx) {
                    view.id = antigravity_account_id(&[&email.to_ascii_lowercase(), ""]);
                    view.account_label = Some(email);
                }
            }
            (
                reading.into_iter().collect(),
                quota_source::CLI_USAGE,
                "Antigravity CLI /usage returned no quota information. Check the program and its sign-in.",
            )
        }
    };
    if readings.is_empty() && engine != QuotaEngine::StatusLine {
        readings.push(AccountQuotaView {
            id: format!("antigravity:unavailable:{provider}"),
            agent: AgentKind::Antigravity,
            provider: provider.into(),
            account_label: None,
            plan: None,
            status: QuotaStatus::Unavailable,
            windows: Vec::new(),
            balance: None,
            balance_currency: None,
            note: Some(missing.into()),
            updated_at_ms: ctx.now_ms,
            reset_credits: None,
        });
    }
    for reading in &mut readings {
        if quota_source::label(reading, ctx.now_ms).stale {
            reading.status = QuotaStatus::Unavailable;
            reading.windows.clear();
        }
    }
    readings
}

/// Pure, deterministic 3-tier merge & fallback resolver (directly unit-testable).
pub fn resolve_accounts(
    service_readings: Vec<ServiceReading>,
    raw_reports: &[Value],
    cli_email_hint: Option<&str>,
    now_ms: i64,
    cli_fallback: impl FnOnce() -> Option<AccountQuotaView>,
) -> Vec<AccountQuotaView> {
    let mut reports_by_email: BTreeMap<String, StatuslineAccount> = BTreeMap::new();
    for raw in raw_reports {
        if let Some(parsed) = parse_report(raw, now_ms) {
            let replace = reports_by_email
                .get(&parsed.email_lower)
                .is_none_or(|old| parsed.observed_at_ms > old.observed_at_ms);
            if replace {
                reports_by_email.insert(parsed.email_lower.clone(), parsed);
            }
        }
    }

    let mut merged: Vec<AccountQuotaView> = Vec::new();

    // Parse and deduplicate Tier-1 service accounts (prefer richer/more-used readings).
    for reading in service_readings {
        let Ok(mut svc) = parse_service_account(
            &reading.scope,
            &reading.status,
            reading.summary.as_ref(),
            now_ms,
        ) else {
            continue;
        };
        let email_lower = svc.account_label.as_deref().map(str::to_ascii_lowercase);

        // Fresh CLI status-line exact windows supersede legacy Tier-1 totals for the same
        // email; stale CLI reports yield to the live language server reading.
        if let Some(ref em) = email_lower {
            if let Some(rep) = reports_by_email.get(em) {
                if !rep.is_stale && !rep.view.windows.is_empty() && reading.summary.is_none() {
                    if rep.view.plan.is_some() || svc.plan.is_none() {
                        svc.plan = rep.view.plan.clone().or(svc.plan);
                    }
                    svc.windows = rep.view.windows.clone();
                    svc.status = rep.view.status;
                    svc.note = rep.view.note.clone();
                }
                reports_by_email.remove(em);
            }
        }

        if let Some(existing) = merged.iter_mut().find(|a| a.id == svc.id) {
            if svc.windows.len() > existing.windows.len()
                || max_used_pct(&svc) > max_used_pct(existing)
            {
                *existing = svc;
            }
        } else {
            merged.push(svc);
        }
    }

    // Add remaining Tier-2 accounts not covered by a running service.
    for (_, rep) in reports_by_email {
        if !merged.iter().any(|a| a.id == rep.view.id) {
            merged.push(rep.view);
        }
    }

    // Tier 3: Invoke `agy /usage` only when Tiers 1 & 2 yielded no account.
    if merged.is_empty() {
        if let Some(mut cli_account) = cli_fallback() {
            if let Some(email) = cli_email_hint {
                cli_account.account_label = Some(email.to_string());
            }
            merged.push(cli_account);
        }
    }

    merged
}

fn max_used_pct(account: &AccountQuotaView) -> f64 {
    account
        .windows
        .iter()
        .filter_map(|w| w.used_pct)
        .fold(0.0_f64, f64::max)
}

/// Reads only `id_token_email` (never tokens) from saved CLI sign-in metadata.
pub fn read_cli_email(ctx: &ScanContext) -> Option<String> {
    for root in gemini_roots(ctx) {
        let path = root.join("antigravity-cli").join("antigravity-oauth-token");
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_OAUTH_JSON_BYTES {
            continue;
        }
        let Some(val) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if let Some(email) = val["id_token_email"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(email.to_owned());
        }
    }
    None
}

fn cli_scope_path(ctx: &ScanContext) -> String {
    gemini_roots(ctx)
        .into_iter()
        .next()
        .map(|r| r.join("antigravity-cli").to_string_lossy().into_owned())
        .unwrap_or_else(|| "antigravity-cli".to_string())
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
