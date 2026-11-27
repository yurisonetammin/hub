use crate::protocol::{AgentKind, SessionSource, SessionStatus, SessionView};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuotaStatus {
    Ok,
    #[default]
    Unavailable,
    AuthRequired,
    RateLimited,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub label: String,
    #[serde(default)]
    pub used_pct: Option<f64>,
    #[serde(default)]
    pub remaining_pct: Option<f64>,
    #[serde(default)]
    pub used: Option<f64>,
    #[serde(default)]
    pub limit: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub resets_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountQuotaView {
    pub id: String,
    pub agent: AgentKind,
    pub provider: String,
    #[serde(default)]
    pub account_label: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    pub status: QuotaStatus,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub balance: Option<f64>,
    #[serde(default)]
    pub balance_currency: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    pub updated_at_ms: i64,
}

/// Shared environment snapshot handed to every agent scanner and account reader.
#[derive(Debug, Clone)]
pub struct ScanContext {
    /// All candidate user home directories (Windows home + optional WSL2 homes).
    pub homes: Vec<PathBuf>,
    /// Primary host home directory (`USERPROFILE` / `HOME`).
    pub primary_home: Option<PathBuf>,
    /// Roaming AppData directory (`%APPDATA%` on Windows).
    pub appdata: Option<PathBuf>,
    /// Local AppData directory (`%LOCALAPPDATA%` on Windows).
    pub local_appdata: Option<PathBuf>,
    /// Current UTC timestamp in milliseconds.
    pub now_ms: i64,
}

impl ScanContext {
    pub fn from_env(extra_homes: Vec<PathBuf>, now_ms: i64) -> Self {
        let primary_home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        let mut homes = Vec::new();
        if let Some(ref h) = primary_home {
            homes.push(h.clone());
        }
        for h in extra_homes {
            if !homes.contains(&h) {
                homes.push(h);
            }
        }
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        let local_appdata = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        Self {
            homes,
            primary_home,
            appdata,
            local_appdata,
            now_ms,
        }
    }
}

/// Incremental file reading cursor for JSONL/log files.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileCursor {
    pub byte_offset: u64,
    pub line_no: u64,
    pub file_size: u64,
    pub modified_ms: i64,
    pub file_id: Option<String>,
}

/// Cached per-session metadata persisted across incremental scans.
#[derive(Debug, Clone, Default)]
pub struct SessionMeta {
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub model_provider: Option<String>,
    pub is_local_free: bool,
    pub client_surface: Option<String>,
    pub parent_session_id: Option<String>,
    pub context_window: Option<u64>,
    pub compacted: bool,
    pub rate_limited: bool,
    pub active_tools: Vec<String>,
    pub last_duration_ms: Option<u64>,
}

/// Mutable state retained across 2-second watcher ticks.
#[derive(Debug, Default)]
pub struct TrackerState {
    pub cursors: HashMap<PathBuf, FileCursor>,
    /// Cumulative token counters keyed by session/file ID:
    /// `(input, output, reasoning, cache_read, cache_write)`.
    pub cumulative_tokens: HashMap<String, (u64, u64, u64, u64, u64)>,
    pub session_meta: HashMap<String, SessionMeta>,
    pub seen_ids: HashSet<String>,
    pub custom_kv: HashMap<String, String>,
}

/// Session state update emitted by an agent scanner.
#[derive(Debug, Clone)]
pub struct SessionDelta {
    pub agent: AgentKind,
    pub session_id: String,
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    pub title_hint: Option<String>,
    pub status: SessionStatus,
    pub activity: String,
    pub source: SessionSource,
    pub updated_at_ms: i64,
    pub parent_session_id: Option<String>,
    pub subagent_count: Option<usize>,
    pub client_surface: Option<String>,
    pub model: Option<String>,
    pub context_window: Option<u64>,
    pub compacted: bool,
    pub rate_limited: bool,
    pub active_tools: Vec<String>,
    pub last_duration_ms: Option<u64>,
}

impl SessionDelta {
    pub fn new(
        agent: AgentKind,
        session_id: impl Into<String>,
        status: SessionStatus,
        activity: impl Into<String>,
        updated_at_ms: i64,
    ) -> Self {
        Self {
            agent,
            session_id: session_id.into(),
            cwd: None,
            pid: None,
            title_hint: None,
            status,
            activity: activity.into(),
            source: SessionSource::LogWatcher,
            updated_at_ms,
            parent_session_id: None,
            subagent_count: None,
            client_surface: None,
            model: None,
            context_window: None,
            compacted: false,
            rate_limited: false,
            active_tools: Vec::new(),
            last_duration_ms: None,
        }
    }

    pub fn into_session_view(self, title: String, has_pending: bool) -> SessionView {
        let mut view = SessionView::new_base(
            self.session_id,
            self.agent,
            title,
            self.cwd,
            self.pid,
            if has_pending { SessionStatus::WaitingApproval } else { self.status },
            self.activity,
            self.source,
            self.updated_at_ms,
        );
        view.parent_session_id = self.parent_session_id;
        view.subagent_count = self.subagent_count.unwrap_or(0);
        view.client_surface = self.client_surface;
        view.model = self.model;
        view.context_window = self.context_window;
        view.compacted = self.compacted;
        view.rate_limited = self.rate_limited;
        view.active_tools = self.active_tools;
        view.last_duration_ms = self.last_duration_ms;
        view
    }

    pub fn merge_into_existing(
        self,
        existing: &mut SessionView,
        has_pending: bool,
        derive_title_fn: impl Fn(AgentKind, Option<&str>, Option<&str>) -> String,
    ) -> bool {
        let mut changed = false;
        let effective_status = if has_pending { SessionStatus::WaitingApproval } else { self.status };
        if existing.activity != self.activity
            || existing.status != effective_status
            || existing.pid != self.pid
            || (self.updated_at_ms - existing.updated_at_ms).abs() > 1_000
        {
            changed = true;
        }
        if let Some(new_cwd) = self.cwd {
            if !new_cwd.trim().is_empty() && existing.cwd.as_deref() != Some(new_cwd.as_str()) {
                existing.cwd = Some(new_cwd);
                existing.title = derive_title_fn(self.agent, self.title_hint.as_deref(), existing.cwd.as_deref());
                changed = true;
            }
        } else if self.title_hint.is_some() {
            let next_title = derive_title_fn(self.agent, self.title_hint.as_deref(), existing.cwd.as_deref());
            if existing.title != next_title {
                existing.title = next_title;
                changed = true;
            }
        }
        if let Some(new_pid) = self.pid { existing.pid = Some(new_pid); }
        if self.parent_session_id.is_some() && existing.parent_session_id != self.parent_session_id {
            existing.parent_session_id = self.parent_session_id; changed = true;
        }
        if let Some(cnt) = self.subagent_count {
            if cnt > existing.subagent_count { existing.subagent_count = cnt; changed = true; }
        }
        if self.client_surface.is_some() && existing.client_surface != self.client_surface {
            existing.client_surface = self.client_surface; changed = true;
        }
        if self.model.is_some() && existing.model != self.model {
            existing.model = self.model; changed = true;
        }
        if self.context_window.is_some() && existing.context_window != self.context_window {
            existing.context_window = self.context_window; changed = true;
        }
        if self.compacted && !existing.compacted { existing.compacted = true; changed = true; }
        if existing.rate_limited != self.rate_limited { existing.rate_limited = self.rate_limited; changed = true; }
        if existing.active_tools != self.active_tools { existing.active_tools = self.active_tools; changed = true; }
        if self.last_duration_ms.is_some() && existing.last_duration_ms != self.last_duration_ms {
            existing.last_duration_ms = self.last_duration_ms; changed = true;
        }
        existing.updated_at_ms = existing.updated_at_ms.max(self.updated_at_ms);
        existing.activity = self.activity;
        existing.status = effective_status;
        changed
    }
}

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
}

/// Combined output returned by each agent module's `scan` function.
#[derive(Debug, Default)]
pub struct ScanOutput {
    pub sessions: Vec<SessionDelta>,
    pub usages: Vec<UsageDelta>,
}

impl ScanOutput {
    pub fn extend(&mut self, other: ScanOutput) {
        self.sessions.extend(other.sessions);
        self.usages.extend(other.usages);
    }
}
