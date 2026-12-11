//! In-memory workspace event log. The desktop sink forwards each event to
//! the workbench window; a later remote gateway can attach its own sink.

use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const CAPACITY: usize = 500;

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkspaceEvent {
    ChatDelta { seq: u64, chat: String, key: String, delta: String, #[serde(default, skip_serializing_if = "Option::is_none")] role: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] kind: Option<String> },
    ChatItem { seq: u64, chat: String, item: Value },
    ChatState { seq: u64, chat: String, status: String, detail: Option<String>, approval: Option<Value> },
    RoomChanged { seq: u64, room: String },
    TaskUpdated { seq: u64, room: String, task: String, status: Option<String>, detail: Option<String>, result: Option<String> },
    MediaUpdated { seq: u64, room: String, job: String, state: Option<String>, detail: Option<String> },
    AttentionChanged { seq: u64 },
}

impl WorkspaceEvent {
    fn stamp(&mut self, seq: u64) {
        let slot = match self {
            Self::ChatDelta { seq, .. }
            | Self::ChatItem { seq, .. }
            | Self::ChatState { seq, .. }
            | Self::RoomChanged { seq, .. }
            | Self::TaskUpdated { seq, .. }
            | Self::MediaUpdated { seq, .. }
            | Self::AttentionChanged { seq } => seq,
        };
        *slot = seq;
    }

    #[allow(dead_code)]
    pub fn seq(&self) -> u64 {
        match self {
            Self::ChatDelta { seq, .. }
            | Self::ChatItem { seq, .. }
            | Self::ChatState { seq, .. }
            | Self::RoomChanged { seq, .. }
            | Self::TaskUpdated { seq, .. }
            | Self::MediaUpdated { seq, .. }
            | Self::AttentionChanged { seq } => *seq,
        }
    }
}

type Sink = Arc<dyn Fn(&WorkspaceEvent) + Send + Sync>;

#[derive(Default)]
pub struct Bus {
    next: AtomicU64,
    log: Mutex<VecDeque<WorkspaceEvent>>,
    sink: Mutex<Option<Sink>>,
}

impl Bus {
    pub fn set_sink(&self, sink: Sink) {
        *self.sink.lock().expect("event sink") = Some(sink);
    }

    pub fn current(&self) -> u64 {
        self.next.load(Ordering::Relaxed)
    }

    pub fn emit(&self, mut event: WorkspaceEvent) {
        let seq = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        event.stamp(seq);
        if let Ok(mut log) = self.log.lock() {
            if log.len() == CAPACITY {
                log.pop_front();
            }
            log.push_back(event.clone());
        }
        if let Some(sink) = self.sink.lock().ok().and_then(|guard| guard.clone()) {
            sink(&event);
        }
    }

    #[allow(dead_code)]
    pub fn since(&self, seq: u64) -> Vec<WorkspaceEvent> {
        self.log.lock().map(|log| log.iter().filter(|event| event.seq() > seq).cloned().collect()).unwrap_or_default()
    }
}
