//! Merges open/close, heartbeat, and poll evidence into product icons.
//! The UI receives product counts only — never a PID.

use crate::clients::client_enabled;
use crate::protocol::{ActiveAgentView, AgentKind, HudConfig};
use crate::HudStateManager;

const POLL_MISS_LIMIT: u8 = 2;
const FAIL_DROP_MS: i64 = 8_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Lifecycle,
    Poll,
}

#[derive(Clone)]
struct Slot {
    agent: AgentKind,
    client_id: String,
    instance_id: String,
    generation: u64,
    origin: Origin,
    misses: u8,
    confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollSight {
    pub agent: AgentKind,
    pub client_id: String,
    pub instance_id: String,
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub enum PresenceEvent {
    Open {
        agent: AgentKind,
        client_id: String,
        instance_id: String,
        generation: u64,
    },
    Close {
        agent: AgentKind,
        instance_id: String,
        generation: u64,
    },
    Heartbeat {
        agent: AgentKind,
        instance_id: String,
        generation: u64,
    },
    Poll { seen: Vec<PollSight> },
    /// The observer could not sample. Existing icons stay briefly, then drop.
    ObserverFailed { at_ms: i64 },
    Tick { at_ms: i64 },
}

#[derive(Default)]
pub(super) struct PresenceTable {
    slots: Vec<Slot>,
    epoch: u64,
    failed_at: Option<i64>,
}

impl PresenceTable {
    pub(super) fn apply(&mut self, event: PresenceEvent) -> bool {
        let before = self.signature();
        match event {
            PresenceEvent::Open { agent, client_id, instance_id, generation } => {
                self.failed_at = None;
                self.slots.retain(|slot| {
                    !(slot.agent == agent && slot.instance_id == instance_id && slot.generation != generation)
                });
                self.upsert(agent, client_id, instance_id, generation, Origin::Lifecycle);
            }
            PresenceEvent::Close { agent, instance_id, generation } => {
                self.slots.retain(|slot| {
                    !(slot.agent == agent && slot.instance_id == instance_id && slot.generation == generation)
                });
            }
            PresenceEvent::Heartbeat { agent, instance_id, generation } => {
                if let Some(slot) = self.slots.iter_mut().find(|slot| {
                    slot.agent == agent && slot.instance_id == instance_id && slot.generation == generation
                }) {
                    slot.misses = 0;
                    slot.confirmed = true;
                }
            }
            PresenceEvent::Poll { seen } => {
                self.failed_at = None;
                for slot in self.slots.iter_mut().filter(|slot| slot.origin == Origin::Poll) {
                    slot.misses = slot.misses.saturating_add(1);
                }
                for sight in seen {
                    if let Some(slot) = self.slots.iter_mut().find(|slot| {
                        slot.agent == sight.agent
                            && slot.instance_id == sight.instance_id
                            && slot.generation == sight.generation
                    }) {
                        slot.misses = 0;
                        slot.confirmed = true;
                        if slot.origin == Origin::Poll {
                            slot.client_id = sight.client_id;
                        }
                    } else {
                        self.upsert(sight.agent, sight.client_id, sight.instance_id, sight.generation, Origin::Poll);
                    }
                }
                self.slots.retain(|slot| slot.origin != Origin::Poll || slot.misses < POLL_MISS_LIMIT);
            }
            PresenceEvent::ObserverFailed { at_ms } => {
                if self.failed_at.is_none() {
                    self.failed_at = Some(at_ms);
                }
                for slot in &mut self.slots {
                    slot.confirmed = false;
                }
                self.drop_if_expired(at_ms);
            }
            PresenceEvent::Tick { at_ms } => self.drop_if_expired(at_ms),
        }
        if self.signature() != before {
            self.epoch = self.epoch.saturating_add(1);
            true
        } else {
            false
        }
    }

    fn drop_if_expired(&mut self, at_ms: i64) {
        if self.failed_at.is_some_and(|start| at_ms.saturating_sub(start) >= FAIL_DROP_MS) {
            self.slots.clear();
            self.failed_at = None;
        }
    }

    fn upsert(&mut self, agent: AgentKind, client_id: String, instance_id: String, generation: u64, origin: Origin) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| {
            slot.agent == agent && slot.instance_id == instance_id && slot.generation == generation
        }) {
            slot.misses = 0;
            slot.confirmed = true;
            slot.client_id = client_id;
            if origin == Origin::Lifecycle {
                slot.origin = Origin::Lifecycle;
            }
            return;
        }
        self.slots.push(Slot {
            agent, client_id, instance_id, generation, origin, misses: 0, confirmed: true,
        });
    }

    fn signature(&self) -> String {
        let mut parts: Vec<_> = self.slots.iter().map(|slot| {
            format!("{:?}|{}|{}|{}|{}", slot.agent, slot.instance_id, slot.generation, slot.confirmed, slot.client_id)
        }).collect();
        parts.sort();
        parts.join("\n")
    }
}

pub(super) fn publish(table: &PresenceTable, config: &HudConfig) -> Vec<ActiveAgentView> {
    let mut views = Vec::new();
    for slot in &table.slots {
        if !client_enabled(config, &slot.client_id) {
            continue;
        }
        if let Some(view) = views.iter_mut().find(|view: &&mut ActiveAgentView| view.agent == slot.agent) {
            view.instance_count += 1;
            view.confirmed &= slot.confirmed;
        } else {
            views.push(ActiveAgentView {
                agent: slot.agent,
                instance_count: 1,
                epoch: table.epoch,
                confirmed: slot.confirmed,
            });
        }
    }
    views
}

impl HudStateManager {
    pub fn apply_presence(&self, event: PresenceEvent) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.presence.apply(event) {
            self.broadcast_locked(&mut guard);
        }
    }
}
