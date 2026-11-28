//! Codex 5-token call metering, request/reply duration tracking, context window
//! extraction, provider billing classification, and deterministic `event_key`s.
use super::providers::{classify_provider, CodexProvider};
use crate::agents::common::{make_event_key, parse_rfc3339_ms, project_from_cwd};
use crate::agents::types::{TrackerState, UsageDelta};
use crate::protocol::AgentKind;
use serde_json::Value;

/// Raw 5-token counters from a Codex `token_count` event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodexTokens {
    pub input: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl CodexTokens {
    fn from_value(v: &Value) -> Self {
        let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        Self {
            input: num("input_tokens"),
            output: num("output_tokens"),
            reasoning: num("reasoning_output_tokens"),
            cache_read: num("cached_input_tokens"),
            cache_write: num("cache_write_input_tokens"),
        }
    }

    fn tuple(self) -> (u64, u64, u64, u64, u64) {
        (
            self.input,
            self.output,
            self.reasoning,
            self.cache_read,
            self.cache_write,
        )
    }

    fn from_tuple(t: (u64, u64, u64, u64, u64)) -> Self {
        Self {
            input: t.0,
            output: t.1,
            reasoning: t.2,
            cache_read: t.3,
            cache_write: t.4,
        }
    }
}

/// Per-file call timing state persisted across incremental watcher ticks.
#[derive(Debug, Clone, Default)]
pub struct CallTiming {
    pub request_at_ms: Option<i64>,
    pub reply_durations: Vec<Option<u64>>,
}

impl CallTiming {
    pub fn load(tracker: &TrackerState, file_key: &str) -> Self {
        let req_key = format!("codex:req_at:{file_key}");
        let rep_key = format!("codex:replies:{file_key}");
        let request_at_ms = tracker
            .custom_kv
            .get(&req_key)
            .and_then(|s| s.parse::<i64>().ok());
        let reply_durations = tracker
            .custom_kv
            .get(&rep_key)
            .and_then(|s| serde_json::from_str::<Vec<Option<u64>>>(s).ok())
            .unwrap_or_default();
        Self {
            request_at_ms,
            reply_durations,
        }
    }

    pub fn save(&self, tracker: &mut TrackerState, file_key: &str) {
        let req_key = format!("codex:req_at:{file_key}");
        let rep_key = format!("codex:replies:{file_key}");
        if let Some(at) = self.request_at_ms {
            tracker.custom_kv.insert(req_key, at.to_string());
        } else {
            tracker.custom_kv.remove(&req_key);
        }
        if self.reply_durations.is_empty() {
            tracker.custom_kv.remove(&rep_key);
        } else if let Ok(s) = serde_json::to_string(&self.reply_durations) {
            tracker.custom_kv.insert(rep_key, s);
        }
    }

    /// Observes a non-inherited rollout line for request/reply timing.
    pub fn observe_line(&mut self, value: &Value) {
        let Some(at) = value["timestamp"].as_str().and_then(parse_rfc3339_ms) else {
            return;
        };
        if value["type"] == "token_usage_record" {
            let took = self
                .request_at_ms
                .and_then(|req| at.checked_sub(req))
                .and_then(|d| u64::try_from(d).ok());
            self.reply_durations.push(took);
            self.request_at_ms = Some(at);
            return;
        }
        if is_codex_request_side(value) {
            self.request_at_ms = Some(at);
        }
    }

    /// Consumes pending reply timings for a closing `token_count` event.
    /// Exactly 1 reply yields its duration; 0 or >1 replies yield `None`.
    pub fn take_duration_ms(&mut self) -> Option<u64> {
        let replies = std::mem::take(&mut self.reply_durations);
        match replies.as_slice() {
            [took] => *took,
            _ => None,
        }
    }
}

/// Returns `true` if the line marks the request side of an LLM round-trip.
pub fn is_codex_request_side(value: &Value) -> bool {
    let payload = &value["payload"];
    match (value["type"].as_str(), payload["type"].as_str()) {
        (Some("event_msg"), Some("task_started" | "user_message")) => true,
        (Some("event_msg"), Some("item_completed")) => payload["item"]["type"] == "UserMessage",
        (
            Some("response_item"),
            Some("function_call_output" | "custom_tool_call_output" | "local_shell_call_output"),
        ) => true,
        (Some("response_item"), Some("message")) => payload["role"] == "user",
        _ => false,
    }
}

/// Context needed to emit a `UsageDelta` from a Codex `token_count` event.
pub struct MeterContext<'a> {
    pub segment: &'a str,
    pub line_no: u64,
    pub session_id: &'a str,
    pub cwd: Option<&'a str>,
    pub model: &'a str,
    pub provider_id: Option<&'a str>,
    pub default_provider: Option<&'a str>,
    pub configured_providers: &'a [CodexProvider],
    pub compacted: bool,
    pub inherited: bool,
    pub fallback_ts_ms: i64,
}

/// Result of inspecting a `token_count` event: optional `UsageDelta` plus
/// `context_window` and `duration_ms` to reflect back onto the live session.
#[derive(Debug, Clone)]
pub struct MeterOutcome {
    pub usage: Option<UsageDelta>,
    pub context_window: Option<u64>,
    pub duration_ms: Option<u64>,
}

/// Meters a Codex `event_msg` (`payload.type == "token_count"`) line.
///
/// Updates cumulative counters in `tracker.cumulative_tokens` keyed by rollout
/// segment so rollback segments (`rollout-..._<seg>.jsonl`) and counter resets
/// are handled accurately without double-counting or dropping usage.
pub fn meter_token_count(
    value: &Value,
    ctx: &MeterContext<'_>,
    timing: &mut CallTiming,
    tracker: &mut TrackerState,
) -> Option<MeterOutcome> {
    if value["type"] != "event_msg" || value["payload"]["type"] != "token_count" {
        return None;
    }
    let info = &value["payload"]["info"];
    let total = &info["total_token_usage"];
    if !total["input_tokens"].is_u64() || !total["output_tokens"].is_u64() {
        return None;
    }

    let next = CodexTokens::from_value(total);
    let counter_key = format!("codex:seg:{}", ctx.segment);
    let previous = tracker
        .cumulative_tokens
        .insert(counter_key, next.tuple())
        .map(CodexTokens::from_tuple);

    let reset = previous.is_some_and(|p| {
        next.input < p.input || next.output < p.output || next.cache_read < p.cache_read
    });
    let delta = if let Some(prev) = previous.filter(|_| !reset) {
        CodexTokens {
            input: next.input.saturating_sub(prev.input),
            output: next.output.saturating_sub(prev.output),
            reasoning: next.reasoning.saturating_sub(prev.reasoning),
            cache_read: next.cache_read.saturating_sub(prev.cache_read),
            cache_write: next.cache_write.saturating_sub(prev.cache_write),
        }
    } else if info["last_token_usage"].is_object() {
        CodexTokens::from_value(&info["last_token_usage"])
    } else {
        next
    };

    let context_window = info["model_context_window"]
        .as_u64()
        .filter(|w| *w > 0);

    if delta.input == 0
        && delta.output == 0
        && delta.reasoning == 0
        && delta.cache_read == 0
        && delta.cache_write == 0
    {
        return Some(MeterOutcome {
            usage: None,
            context_window,
            duration_ms: None,
        });
    }

    let duration_ms = timing.take_duration_ms();
    if ctx.inherited {
        return Some(MeterOutcome {
            usage: None,
            context_window,
            duration_ms,
        });
    }

    let timestamp_ms = value["timestamp"]
        .as_str()
        .and_then(parse_rfc3339_ms)
        .unwrap_or(ctx.fallback_ts_ms);

    let (model_provider, is_local_free) = classify_provider(
        ctx.provider_id,
        ctx.default_provider,
        ctx.configured_providers,
    );

    // Additive token convention matching hud-core & agenthub:
    // subtract cached tokens from input, and subtract reasoning from output.
    let net_input = delta
        .input
        .saturating_sub(delta.cache_read.saturating_add(delta.cache_write));
    let net_output = delta.output.saturating_sub(delta.reasoning);

    // Deterministic, mtime-independent key identical before & after `.zst` compression.
    let stable_id = format!("{}:L{}", ctx.segment, ctx.line_no);
    let event_key = make_event_key(
        AgentKind::Codex,
        ctx.session_id,
        Some(&stable_id),
        ctx.segment,
        ctx.line_no,
    );

    let model = if ctx.model.trim().is_empty() || ctx.model == "Unknown" {
        "gpt-5-codex".to_string()
    } else {
        ctx.model.to_string()
    };

    Some(MeterOutcome {
        usage: Some(UsageDelta { tools: Vec::new(),
            event_key,
            timestamp_ms,
            agent: AgentKind::Codex,
            session_id: ctx.session_id.to_string(),
            project: project_from_cwd(AgentKind::Codex, ctx.cwd),
            model,
            input_tokens: net_input,
            output_tokens: net_output,
            reasoning_tokens: delta.reasoning,
            cache_read_tokens: delta.cache_read,
            cache_write_tokens: delta.cache_write,
            model_provider,
            is_local_free,
            duration_ms,
            context_window,
            compacted: ctx.compacted,
        }),
        context_window,
        duration_ms,
    })
}
