//! Account, relay and service-incident state helpers. Split from
//! `state.rs` for size.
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

    pub fn set_cursor_web_cookie(&self, cookie: Option<String>) -> bool {
        let mut inner = self.inner.lock().expect("HudStateInner mutex poisoned");
        if inner.cursor_web_cookie == cookie { return false; }
        inner.cursor_web_cookie = cookie;
        true
    }

    pub(crate) fn cursor_web_cookie(&self) -> Option<String> {
        self.inner.lock().expect("HudStateInner mutex poisoned").cursor_web_cookie.clone()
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
