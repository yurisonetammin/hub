use crate::agents::claude::routes::RouteInfo;
use crate::agents::common::{make_event_key, project_from_cwd, u64_at};
use crate::agents::types::{TrackerState, UsageDelta};
use crate::protocol::AgentKind;
use serde_json::Value;

/// Raw 5-token counters from a Claude `message.usage` object, normalized so that
/// `output` excludes `reasoning` (`thinking_tokens`) to prevent double-counting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClaudeTokens {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl ClaudeTokens {
    pub fn from_usage_obj(usage: &Value) -> Option<Self> {
        if !usage.is_object() {
            return None;
        }
        let raw_output = u64_at(usage, &["output_tokens"]).unwrap_or(0);
        let raw_thinking = u64_at(usage, &["output_tokens_details", "thinking_tokens"])
            .or_else(|| u64_at(usage, &["thinking_tokens"]))
            .unwrap_or(0);
        let reasoning = raw_thinking.min(raw_output);
        let tokens = Self {
            input: u64_at(usage, &["input_tokens"]).unwrap_or(0),
            output: raw_output.saturating_sub(reasoning),
            reasoning,
            cache_read: u64_at(usage, &["cache_read_input_tokens"]).unwrap_or(0),
            cache_write: u64_at(usage, &["cache_creation_input_tokens"]).unwrap_or(0),
        };
        (tokens.total() > 0).then_some(tokens)
    }

    pub fn total(self) -> u64 {
        self.input + self.output + self.reasoning + self.cache_read + self.cache_write
    }

    pub fn max_per_field(self, prev: (u64, u64, u64, u64, u64)) -> (u64, u64, u64, u64, u64) {
        (
            self.input.max(prev.0),
            self.output.max(prev.1),
            self.reasoning.max(prev.2),
            self.cache_read.max(prev.3),
            self.cache_write.max(prev.4),
        )
    }
}

/// Deduplicates streaming multi-block usage lines by `message.id` / `requestId`
/// and returns a `UsageDelta` when cumulative token counters advance.
pub fn extract_usage_delta(
    val: &Value,
    session_id: &str,
    file_stem: &str,
    line_no: u64,
    timestamp_ms: i64,
    cwd: Option<&str>,
    model: Option<&str>,
    route: &RouteInfo,
    duration_ms: Option<u64>,
    compacted: bool,
    tools: Vec<String>,
    tracker: &mut TrackerState,
) -> Option<UsageDelta> {
    let message = &val["message"];
    let tokens = ClaudeTokens::from_usage_obj(&message["usage"])?;

    let stable_id = message["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|id| format!("m:{id}"))
        .or_else(|| {
            val["requestId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|req| format!("r:{req}"))
        });
    let event_key = make_event_key(
        AgentKind::ClaudeCode,
        session_id,
        stable_id.as_deref(),
        file_stem,
        line_no,
    );
    let prev = tracker
        .cumulative_tokens
        .get(&event_key)
        .copied()
        .unwrap_or_default();
    let next = tokens.max_per_field(prev);
    if next == prev {
        return None;
    }
    tracker.cumulative_tokens.insert(event_key.clone(), next);
    let delta_in = next.0.saturating_sub(prev.0);
    let delta_out = next.1.saturating_sub(prev.1);
    let delta_reason = next.2.saturating_sub(prev.2);
    let delta_read = next.3.saturating_sub(prev.3);
    let delta_write = next.4.saturating_sub(prev.4);
    if delta_in + delta_out + delta_reason + delta_read + delta_write == 0 {
        return None;
    }
    let used_model = model.unwrap_or("claude-sonnet-4").to_string();
    Some(UsageDelta { tools,
        event_key,
        timestamp_ms,
        agent: AgentKind::ClaudeCode,
        session_id: session_id.to_string(),
        project: project_from_cwd(AgentKind::ClaudeCode, cwd),
        model: used_model,
        input_tokens: delta_in,
        output_tokens: delta_out,
        reasoning_tokens: delta_reason,
        cache_read_tokens: delta_read,
        cache_write_tokens: delta_write,
        model_provider: Some(route.provider.clone()),
        is_local_free: route.is_local_free,
        duration_ms,
        context_window: None,
        compacted,
    })
}
