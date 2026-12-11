//! In-memory workspace event log. The desktop sink forwards each event to
//! the workbench window and an enabled gateway can subscribe independently.

use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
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
    next_sink: AtomicU64,
    log: Mutex<VecDeque<WorkspaceEvent>>,
    sinks: Mutex<BTreeMap<u64, Sink>>,
}

impl Bus {
    pub fn set_sink(&self, sink: Sink) {
        self.sinks.lock().expect("event sinks").insert(0, sink);
    }

    pub fn subscribe(self: &Arc<Self>, sink: Sink) -> Subscription {
        let id = self.next_sink.fetch_add(1, Ordering::Relaxed) + 1;
        self.sinks.lock().expect("event sinks").insert(id, sink);
        Subscription { bus: Arc::clone(self), id }
    }

    pub fn current(&self) -> u64 {
        self.log.lock().ok().and_then(|log| log.back().map(WorkspaceEvent::seq)).unwrap_or(0)
    }

    pub fn emit(&self, mut event: WorkspaceEvent) {
        if let Ok(mut log) = self.log.lock() {
            let seq = log.back().map(WorkspaceEvent::seq).unwrap_or(0) + 1;
            event.stamp(seq);
            if log.len() == CAPACITY { log.pop_front(); }
            log.push_back(event.clone());
        }
        let sinks: Vec<_> = self.sinks.lock().map(|sinks| sinks.values().cloned().collect()).unwrap_or_default();
        for sink in sinks { sink(&event); }
    }

    pub fn since(&self, seq: u64) -> Vec<WorkspaceEvent> {
        self.log.lock().map(|log| log.iter().filter(|event| event.seq() > seq).cloned().collect()).unwrap_or_default()
    }
}


pub struct Subscription {
    bus: Arc<Bus>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Ok(mut sinks) = self.bus.sinks.lock() { sinks.remove(&self.id); }
    }
}
