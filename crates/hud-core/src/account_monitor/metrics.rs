//! Per-window quota metric types (`budget`, `sampling`, `reply_rate`, `consumed`)
//! and SQLite-ledger enrichment for `WindowOutlook`.
use super::WindowOutlook;
use crate::agents::types::{AccountQuotaView, QuotaWindow};
use crate::ledger::UsageLedger;
use crate::protocol::AgentKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowBudgetStatus {
    Ahead,
    Behind,
    OnTrack,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowBudget {
    pub expected_used_pct: f64,
    pub pace_delta_pct: f64,
    pub status: WindowBudgetStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSampling {
    pub elapsed_secs: f64,
    pub required_secs: f64,
    pub after_reset: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowReplyRate {
    pub tokens_per_second: f64,
    pub calls: u64,
    pub tokens_out: u64,
    pub lower_bound: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowConsumed {
    pub used: f64,
    pub capacity: Option<f64>,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_hour: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_from_ms: Option<i64>,
}

/// Optional model-family scope for windows covering only a subset of an agent's models.
pub(super) fn window_model_scope(agent: AgentKind, label: &str) -> Option<&'static str> {
    let lower = label.to_ascii_lowercase();
    match agent {
        AgentKind::ClaudeCode => {
            for fam in ["sonnet", "opus", "haiku", "fable", "mythos"] {
                if lower.contains(fam) {
                    return Some(fam);
                }
            }
            None
        }
        AgentKind::Antigravity => {
            if lower.contains("gemini") {
                Some("gemini")
            } else if lower.contains("3rd-party") || lower.contains("claude") {
                Some("claude")
            } else {
                None
            }
        }
        AgentKind::Codex => lower.contains("spark").then_some("spark"),
        _ => None,
    }
}

/// Enriches `outlook` with real per-window `reply_rate` and `consumed` from SQLite
/// (or native provider `used`/`limit` when reported). Excludes DeepSeek prepaid balance.
pub(super) fn enrich_window_metrics(
    account: &AccountQuotaView,
    window: &QuotaWindow,
    outlook: &mut WindowOutlook,
    duration_ms: Option<i64>,
    ledger: &UsageLedger,
    now_ms: i64,
) {
    if account.agent == AgentKind::DeepSeek {
        return;
    }
    let window_start_ms = duration_ms
        .zip(window.resets_at_ms)
        .filter(|&(span, reset)| span > 0 && now_ms < reset && now_ms >= reset - span)
        .map(|(span, reset)| reset - span);

    let scope = window_model_scope(account.agent, &window.label);
    let ledger_metrics = ledger.window_usage_metrics(account.agent, scope, window_start_ms, now_ms);

    outlook.reply_rate = ledger_metrics.reply_rate.map(|r| WindowReplyRate {
        tokens_per_second: r.tokens_per_second,
        calls: r.calls,
        tokens_out: r.tokens_out,
        lower_bound: r.lower_bound,
    });

    if let Some(native_used) = window.used.filter(|u| u.is_finite() && *u >= 0.0) {
        outlook.consumed = Some(WindowConsumed {
            used: native_used,
            capacity: window.limit.filter(|l| l.is_finite() && *l >= 0.0),
            unit: window
                .unit
                .as_deref()
                .filter(|u| !u.trim().is_empty() && *u != "%")
                .unwrap_or("requests")
                .to_owned(),
            calls: None,
            tokens_per_hour: None,
            observed_from_ms: window_start_ms,
        });
    } else if let Some(c) = ledger_metrics.consumed {
        outlook.consumed = Some(WindowConsumed {
            used: c.total_tokens as f64,
            capacity: None,
            unit: "tokens".to_owned(),
            calls: Some(c.calls),
            tokens_per_hour: c.tokens_per_hour,
            observed_from_ms: c.observed_from_ms,
        });
    } else {
        outlook.consumed = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account_monitor::AccountMonitor;
    use crate::agents::types::QuotaStatus;
    use chrono::Utc;

    #[test]
    fn account_monitor_populates_burn_budget_reply_rate_and_5h_vs_7d_consumed_excluding_deepseek() {
        let now = Utc::now().timestamp_millis();
        let mut ledger = UsageLedger::load(None);
        // 1 older call inside 7d but outside 5h, plus 3 timed calls inside 5h.
        ledger.record_detailed(
            "old-1".into(), now - 24 * 3_600_000, AgentKind::Codex, "s-old".into(), "hud".into(),
            "gpt-5.4".into(), 10_000, 1_000, 0, 0, 0, Some("openai".into()), false, Some(2_000), None, false,
        );
        for i in 0..3i64 {
            ledger.record_detailed(
                format!("cur-{i}"), now - (3 - i) * 60_000, AgentKind::Codex, "s-cur".into(), "hud".into(),
                "gpt-5.4".into(), 2_000, 400, 0, 1_000, 0, Some("openai".into()), false, Some(4_000), None, false,
            );
        }

        let mut monitor = AccountMonitor::new(None);
        let mut reading = vec![
            AccountQuotaView {
                id: "codex:ws:1".into(),
                agent: AgentKind::Codex,
                provider: "openai".into(),
                account_label: Some("u@example.com".into()),
                plan: Some("plus".into()),
                status: QuotaStatus::Ok,
                windows: vec![
                    QuotaWindow {
                        label: "5h".into(),
                        used_pct: Some(50.0),
                        remaining_pct: Some(50.0),
                        used: None,
                        limit: None,
                        unit: Some("%".into()),
                        resets_at_ms: Some(now + 2 * 3_600_000), // 3h elapsed out of 5h (60%)
                    },
                    QuotaWindow {
                        label: "Weekly".into(),
                        used_pct: Some(20.0),
                        remaining_pct: Some(80.0),
                        used: None,
                        limit: None,
                        unit: Some("%".into()),
                        resets_at_ms: Some(now + 5 * 24 * 3_600_000), // 2d elapsed out of 7d
                    },
                ],
                balance: None,
                balance_currency: None,
                note: None,
                updated_at_ms: now,
                reset_credits: None,
            },
            AccountQuotaView {
                id: "deepseek:api:1".into(),
                agent: AgentKind::DeepSeek,
                provider: "DeepSeek".into(),
                account_label: Some("DeepSeek API".into()),
                plan: Some("Pay-as-you-go".into()),
                status: QuotaStatus::Ok,
                windows: Vec::new(),
                balance: Some(42.5),
                balance_currency: Some("CNY".into()),
                note: None,
                updated_at_ms: now,
                reset_credits: None,
            },
        ];

        monitor.update(&mut reading, &[], &ledger);
        let snap = monitor.snapshot();
        let codex = snap.accounts.get("codex:ws:1").expect("codex detail");
        assert_eq!(codex.windows.len(), 2);

        let w5 = &codex.windows[0];
        let w7 = &codex.windows[1];
        assert_eq!(w5.window_duration_ms, Some(5 * 3_600_000));
        assert_eq!(w7.window_duration_ms, Some(7 * 24 * 3_600_000));
        assert!(w5.burn_pct_per_hour.is_some());
        assert!(w5.projected_pct.is_some());
        assert_eq!(w5.budget.as_ref().map(|b| b.status), Some(WindowBudgetStatus::Behind));

        let rr = w5.reply_rate.as_ref().expect("timed reply rate");
        assert!(!rr.lower_bound);
        assert_eq!(rr.calls, 3);
        assert!((rr.tokens_per_second - 100.0).abs() < 1e-6);

        let c5 = w5.consumed.as_ref().expect("5h consumed");
        let c7 = w7.consumed.as_ref().expect("7d consumed");
        assert_eq!(c5.unit, "tokens");
        assert_eq!(c5.used as u64, 3 * 3_400);
        assert_eq!(c7.used as u64, 3 * 3_400 + 11_000);

        let ds = snap.accounts.get("deepseek:api:1").expect("deepseek detail");
        assert!(ds.windows.is_empty());

        let mut rl = reading[0].clone();
        rl.status = QuotaStatus::RateLimited;
        rl.windows[0].used_pct = Some(100.0);
        rl.windows[0].remaining_pct = Some(0.0);
        let mut rl_slice = vec![rl];
        monitor.update(&mut rl_slice, &[], &ledger);
        let rl_snap = monitor.snapshot();
        assert!(!rl_snap.accounts["codex:ws:1"].stale);
    }
}
