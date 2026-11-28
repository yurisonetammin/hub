//! Usage events, turn marks and scan output carriers shared by agent scanners.
use super::types::SessionDelta;
use crate::protocol::AgentKind;

/// Token usage record emitted by an agent scanner.
///
/// Convention: `output_tokens` and `reasoning_tokens` are additive (if an upstream
/// API reports total output including reasoning, subtract reasoning from `output_tokens`
/// before emitting `UsageDelta`). `is_local_free = true` zeroes cost estimation.
#[derive(Debug, Clone)]
pub struct UsageDelta {
    pub event_key: String,
    pub timestamp_ms: i64,
    pub agent: AgentKind,
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub model_provider: Option<String>,
    pub is_local_free: bool,
    pub duration_ms: Option<u64>,
    pub context_window: Option<u64>,
    pub compacted: bool,
    /// Tool names observed on this API call (best effort, used by call tables).
    pub tools: Vec<String>,
}

impl UsageDelta {
    pub fn new(event_key: impl Into<String>, timestamp_ms: i64, agent: AgentKind, session_id: impl Into<String>) -> Self {
        Self {
            event_key: event_key.into(),
            timestamp_ms,
            agent,
            session_id: session_id.into(),
            project: String::new(),
            model: String::new(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            model_provider: None,
            is_local_free: false,
            duration_ms: None,
            context_window: None,
            compacted: false,
            tools: Vec::new(),
        }
    }
}

/// A turn-boundary mark emitted by an agent scanner: either the start of a user
/// prompt (kind 0) or a context compaction event (kind 1). Only main-session
/// transcripts should emit marks — subagent timelines are attributed separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageMark {
    pub agent: AgentKind,
    pub session_id: String,
    pub at_ms: i64,
    /// 0 = prompt start, 1 = compaction. Kept as u8 to mirror the DB column.
    pub kind: u8,
}

impl UsageMark {
    pub const PROMPT: u8 = 0;
    pub const COMPACTION: u8 = 1;

    pub fn prompt(agent: AgentKind, session_id: impl Into<String>, at_ms: i64) -> Self {
        Self { agent, session_id: session_id.into(), at_ms, kind: Self::PROMPT }
    }

    pub fn compaction(agent: AgentKind, session_id: impl Into<String>, at_ms: i64) -> Self {
        Self { agent, session_id: session_id.into(), at_ms, kind: Self::COMPACTION }
    }
}

#[derive(Debug, Default)]
pub struct ScanOutput {
    pub sessions: Vec<SessionDelta>,
    pub usages: Vec<UsageDelta>,
    pub marks: Vec<UsageMark>,
}

impl ScanOutput {
    pub fn extend(&mut self, other: ScanOutput) {
        self.sessions.extend(other.sessions);
        self.usages.extend(other.usages);
        self.marks.extend(other.marks);
    }
}
