//! Account, relay and service-incident state helpers. Split from
//! `state.rs` for size.
use crate::agents::crypto::WebSession;
use crate::agents::eco::plans_relays::ManualRelay;
use crate::account_monitor::status::ServiceIncident;
use crate::protocol::AgentKind;
use crate::state::HudStateManager;
use std::collections::BTreeMap;

impl HudStateManager {
    pub fn replace_manual_relays(&self, entries: BTreeMap<String, ManualRelay>) {
        let mut inner = self.inner.lock().expect("HudStateInner mutex poisoned");
        inner.manual_relays = entries;
        self.broadcast_locked(&mut inner);
    }

    pub(crate) fn manual_relays(&self) -> BTreeMap<String, ManualRelay> {
        self.inner.lock().expect("HudStateInner mutex poisoned").manual_relays.clone()
    }

    pub fn replace_web_sessions(&self, sessions: BTreeMap<String, WebSession>) {
        let mut inner = self.inner.lock().expect("HudStateInner mutex poisoned");
        inner.web_sessions = sessions;
    }

    pub fn set_web_session(&self, key: String, session: Option<WebSession>) -> bool {
        let mut inner = self.inner.lock().expect("HudStateInner mutex poisoned");
        let changed = match session {
            Some(s) => {
                let diff = inner.web_sessions.get(&key) != Some(&s);
                if diff {
                    inner.web_sessions.insert(key, s);
                }
                diff
            }
            None => inner.web_sessions.remove(&key).is_some(),
        };
        changed
    }

    pub(crate) fn web_sessions(&self) -> BTreeMap<String, WebSession> {
        self.inner.lock().expect("HudStateInner mutex poisoned").web_sessions.clone()
    }

    pub(crate) fn set_service_incident(&self, agent: AgentKind, incident: Option<ServiceIncident>) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        guard.account_monitor.set_incident(agent, incident);
        self.broadcast_locked(&mut guard);
    }

    pub(crate) fn expire_service_incident(&self, agent: AgentKind) {
        let mut guard = self.inner.lock().expect("HudStateInner mutex poisoned");
        if guard.account_monitor.expire_incident(agent) {
            self.broadcast_locked(&mut guard);
        }
    }
}
