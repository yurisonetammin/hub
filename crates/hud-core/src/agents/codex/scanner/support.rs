//! Support helpers for the Codex rollout scanner (split for file-size limits).
use crate::agents::types::{SessionDelta, TrackerState};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) fn is_usage_limit_error(error: &Value) -> bool {
    let info = &error["codex_error_info"];
    info == "usage_limit_exceeded"
        || info
            .as_object()
            .is_some_and(|m| m.contains_key("usage_limit_exceeded"))
}

pub(super) fn attach_subagent_counts(tracker: &TrackerState, sessions: &mut [SessionDelta]) {
    let mut children_by_parent: HashMap<String, HashSet<String>> = HashMap::new();
    for (sid, meta) in &tracker.session_meta {
        if let Some(parent) = &meta.parent_session_id {
            children_by_parent
                .entry(parent.clone())
                .or_default()
                .insert(sid.clone());
        }
    }
    for delta in sessions {
        if let Some(children) = children_by_parent.get(&delta.session_id) {
            delta.subagent_count = Some(children.len());
        }
    }
}

/// Turn marks only apply to main threads: subagent/thread-spawn rollouts and
/// internal guardian threads must not contribute to the main turn timeline.
pub(super) fn marks_enabled(tracker: &TrackerState, session_id: &str, is_internal: bool) -> bool {
    !is_internal
        && !tracker
            .session_meta
            .get(session_id)
            .is_some_and(|m| m.parent_session_id.is_some())
}

/// Tool names observed since the previous `token_count` event, attached to the
/// next emitted `UsageDelta`. Persisted across incremental ticks like CallTiming.
pub(super) fn pending_tools_key(file_key: &str) -> String {
    format!("codex:pend_tools:{file_key}")
}

pub(super) fn load_pending_tools(tracker: &TrackerState, pend_kv: &str) -> Vec<String> {
    tracker
        .custom_kv
        .get(pend_kv)
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .unwrap_or_default()
}
