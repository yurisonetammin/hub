use super::cards::{extract_cards, NativeReply};
use hud_core::{AgentKind, HudStateManager, IpcRequest, NativeReceiptState, SessionSource};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Identity {
    thread: String,
    owner: String,
    key: String,
}

pub(super) struct Decision {
    identity: Identity,
    id: String,
    reply: Option<NativeReply>,
}

struct Awaiting {
    id: String,
    thread: String,
    reply: NativeReply,
    expires_at: Instant,
    late_until: Instant,
    marked_uncertain: bool,
}

#[derive(Default)]
pub(super) struct Dismissed(HashSet<Identity>);

pub(super) struct Requests<'a> {
    manager: &'a HudStateManager,
    dismissed: &'a mut Dismissed,
    active: HashMap<Identity, String>,
    awaiting: HashMap<String, Awaiting>,
    sender: mpsc::Sender<Decision>,
}

impl<'a> Requests<'a> {
    pub fn new(
        manager: &'a HudStateManager,
        dismissed: &'a mut Dismissed,
        sender: mpsc::Sender<Decision>,
    ) -> Self {
        Self {
            manager,
            dismissed,
            active: HashMap::new(),
            awaiting: HashMap::new(),
            sender,
        }
    }

    pub fn reconcile(&mut self, thread: &str, owner: &str, state: &Value, client: &str, pid: u32) {
        let Some(cards) = extract_cards(state, thread) else {
            self.withdraw_thread(thread);
            return;
        };
        let identities = cards
            .iter()
            .map(|card| card.key.as_str())
            .collect::<HashSet<_>>();
        self.dismissed.0.retain(|id| {
            id.thread != thread || id.owner == owner && identities.contains(id.key.as_str())
        });
        self.active.retain(|id, request_id| {
            let current =
                id.thread != thread || id.owner == owner && identities.contains(id.key.as_str());
            if !current {
                let _ = discard(self.manager, id, request_id);
            }
            current
        });
        let cwd = state["cwd"].as_str();
        for card in cards {
            let identity = Identity {
                thread: thread.into(),
                owner: owner.into(),
                key: card.key.clone(),
            };
            if self.active.contains_key(&identity)
                || self.dismissed.0.contains(&identity)
                || self.active.len() + self.dismissed.0.len() >= 2_048
            {
                continue;
            }
            let id = Uuid::new_v4().to_string();
            let rx = self.manager.submit_native_approval(
                id.clone(),
                thread.to_owned(),
                cwd.map(str::to_owned),
                Some(pid),
                card.tool_name.clone(),
                card.summary.clone(),
                card.input.clone(),
                card.interaction.clone(),
                card.allows_session_rule(),
            );
            self.active.insert(identity.clone(), id.clone());
            let (sender, client, cwd) = (
                self.sender.clone(),
                client.to_owned(),
                cwd.map(str::to_owned),
            );
            tokio::spawn(async move {
                if let Ok(decision) = rx.await {
                    let reply = card.reply(
                        &client,
                        &identity.thread,
                        &identity.owner,
                        cwd.as_deref(),
                        decision,
                    );
                    let _ = sender
                        .send(Decision {
                            identity,
                            id,
                            reply,
                        })
                        .await;
                }
            });
        }
    }

    pub fn withdraw_thread(&mut self, thread: &str) {
        self.active.retain(|identity, id| {
            if identity.thread != thread {
                return true;
            }
            if discard(self.manager, identity, id) {
                self.dismissed.0.insert(identity.clone());
            }
            false
        });
    }

    pub fn publish_completion(&self, thread: &str, cwd: Option<&str>, pid: u32, preview: String) {
        self.manager.handle_ipc_request(IpcRequest::LifecycleEvent {
            agent: AgentKind::Codex,
            session_id: thread.to_owned(),
            event_name: "Stop".into(),
            cwd: cwd.map(str::to_owned),
            pid: Some(pid),
            title_hint: Some("Codex Desktop".into()),
            tool_name: None,
            summary: None,
            reply_preview: Some(preview),
            status_hint: None,
            source: Some(SessionSource::Hook),
        });
    }

    pub fn prepare_reply(&mut self, decision: Decision) -> Option<String> {
        let Decision {
            identity,
            id,
            reply,
        } = decision;
        if self.active.get(&identity) != Some(&id) {
            return None;
        }
        self.active.remove(&identity);
        self.dismissed.0.insert(identity.clone());
        let requires_reply = self.manager.take_native_choice(&id)?;
        if requires_reply && reply.is_none() {
            self.manager
                .record_native_receipt(id, identity.thread, NativeReceiptState::Failed);
            return None;
        }
        let reply = reply?;
        let request_id = reply.frame["requestId"].as_str()?.to_owned();
        let sent_at = Instant::now();
        self.awaiting.insert(
            request_id.clone(),
            Awaiting {
                id,
                thread: identity.thread,
                reply,
                expires_at: sent_at + Duration::from_secs(6),
                late_until: sent_at + Duration::from_secs(30),
                marked_uncertain: false,
            },
        );
        Some(request_id)
    }

    pub fn frame(&self, request_id: &str) -> &Value {
        &self.awaiting[request_id].reply.frame
    }

    pub fn receive(&mut self, request_id: &str, message: &Value) -> bool {
        let Some(entry) = self.awaiting.remove(request_id) else {
            return false;
        };
        self.manager
            .record_native_receipt(entry.id, entry.thread, entry.reply.classify(message));
        true
    }

    pub fn expire(&mut self) {
        let now = Instant::now();
        self.awaiting.retain(|_, entry| {
            if now < entry.expires_at {
                return true;
            }
            if !entry.marked_uncertain {
                self.manager.record_native_receipt(
                    entry.id.clone(),
                    entry.thread.clone(),
                    NativeReceiptState::Uncertain,
                );
                entry.marked_uncertain = true;
            }
            now < entry.late_until
        });
    }
}

impl Drop for Requests<'_> {
    fn drop(&mut self) {
        for (identity, id) in self.active.drain() {
            if discard(self.manager, &identity, &id) {
                self.dismissed.0.insert(identity);
            }
        }
        for (_, entry) in self.awaiting.drain() {
            if entry.marked_uncertain { continue; }
            self.manager.record_native_receipt(
                entry.id,
                entry.thread,
                NativeReceiptState::Uncertain,
            );
        }
    }
}

fn discard(manager: &HudStateManager, identity: &Identity, id: &str) -> bool {
    manager.withdraw_native_approval(id);
    let Some(requires_reply) = manager.take_native_choice(id) else {
        return false;
    };
    if requires_reply {
        manager.record_native_receipt(
            id.to_owned(),
            identity.thread.clone(),
            NativeReceiptState::Failed,
        );
    }
    true
}
