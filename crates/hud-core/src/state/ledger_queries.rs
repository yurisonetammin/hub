//! Ledger write/query accessors on `HudStateManager` (split for file-size limits).
use crate::agents::types::UsageDelta;
use crate::protocol::{
    ApprovalDecision, ApprovalInteraction, AgentKind, HeatmapResponse, HudSnapshot,
    PriceListResponse, RiskLevel, SessionUsageDetail, SessionUsageRef, StatisticsQuery,
    StatisticsResponse,
};
use std::path::PathBuf;

use super::HudStateManager;

impl HudStateManager {
    pub fn record_usage_delta(&self, delta: UsageDelta) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inserted = guard.ledger.record_delta(delta);
        if inserted {
            self.broadcast_locked(&mut guard);
        }
        inserted
    }

    /// Batch insert for a watcher pass: one SQLite transaction per round and a
    /// single broadcast instead of one per event.
    pub fn record_usage_deltas(&self, deltas: Vec<UsageDelta>) -> usize {
        if deltas.is_empty() {
            return 0;
        }
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inserted = guard.ledger.record_deltas(deltas);
        if inserted > 0 {
            self.broadcast_locked(&mut guard);
        }
        inserted
    }

    /// Batch insert for turn-boundary marks (prompt starts / compactions).
    pub fn record_usage_marks(&self, marks: Vec<crate::agents::types::UsageMark>) {
        if marks.is_empty() {
            return;
        }
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let changed = !marks.is_empty();
        guard.ledger.record_marks(marks);
        if changed {
            self.broadcast_locked(&mut guard);
        }
    }

    pub fn resolve_top_approval_via_hotkey(&self, approve: bool) -> Result<String, String> {
        let target = {
            let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            guard
                .approvals
                .values()
                .filter(|e| matches!(e.request.interaction, ApprovalInteraction::Tool))
                .min_by_key(|e| e.request.created_at_ms)
                .map(|e| e.request.clone())
        };

        let Some(req) = target else {
            return Err("当前没有待审批请求".to_string());
        };

        if approve && req.risk_level == RiskLevel::High {
            return Err("高危操作禁止快捷键直接放行，请在面板人工确认".to_string());
        }

        let decision = if approve {
            ApprovalDecision::AllowOnce
        } else {
            ApprovalDecision::Deny {
                reason: Some("全局快捷键快速拒绝".to_string()),
            }
        };

        if self.resolve_approval(&req.id, decision) {
            Ok(format!("[{}] {}", req.tool_name, req.summary))
        } else {
            Err("审批已被处理".to_string())
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_usage(
        &self,
        event_key: String,
        timestamp_ms: i64,
        agent: AgentKind,
        session_id: String,
        project: String,
        model: String,
        input_tokens: u64,
        output_tokens: u64,
        cache_read_tokens: u64,
        cache_write_tokens: u64,
    ) -> bool {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let inserted = guard.ledger.record(
            event_key,
            timestamp_ms,
            agent,
            session_id,
            project,
            model,
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens,
        );
        if inserted {
            self.broadcast_locked(&mut guard);
        }
        inserted
    }

    pub fn clear_ledger(&self) -> HudSnapshot {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.clear();
        self.broadcast_locked(&mut guard);
        self.build_snapshot_locked(&mut guard)
    }

    pub fn export_ledger_csv(&self) -> String {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard
            .ledger
            .export_csv_with_relays(&guard.config, Some(&guard.relay_readings))
    }

    // ---------------------------------------------------- analytics commands

    pub fn ledger_statistics(&self, query: &StatisticsQuery) -> StatisticsResponse {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard
            .ledger
            .statistics(&guard.config, Some(&guard.relay_readings), query)
    }

    pub fn ledger_session_refs(&self, limit: usize) -> Vec<SessionUsageRef> {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.session_refs(&guard.config, Some(&guard.relay_readings), limit)
    }

    pub fn ledger_session_detail(
        &self,
        agent: AgentKind,
        session_id: &str,
    ) -> Option<SessionUsageDetail> {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard
            .ledger
            .session_detail(&guard.config, Some(&guard.relay_readings), agent, session_id)
    }

    pub fn ledger_heatmap(&self) -> HeatmapResponse {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.heatmap(&guard.config, Some(&guard.relay_readings))
    }

    pub fn ledger_price_list(&self) -> PriceListResponse {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        let hosts: Vec<(String, f64)> = guard.config.relay_multipliers.iter().map(|(h, m)| (h.clone(), *m)).collect();
        guard
            .ledger
            .price_list(&guard.config, Some(&guard.relay_readings), &hosts)
    }

    // ------------------------------------- incremental-checkpoint persistence

    /// Persists file-read cursors so restarts resume parsing at the last offset.
    pub fn ledger_save_cursors(&self, cursors: &[(PathBuf, crate::agents::types::FileCursor)]) {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.save_cursors(cursors);
    }

    pub fn ledger_load_cursors(&self) -> Vec<(PathBuf, crate::agents::types::FileCursor)> {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.load_cursors()
    }

    /// Generic key/value blob storage (used for the tracker restore snapshot).
    pub fn ledger_save_blob(&self, key: &str, value: &str) {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.save_blob(key, value);
    }

    pub fn ledger_load_blob(&self, key: &str) -> Option<String> {
        let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.ledger.load_blob(key)
    }
}
