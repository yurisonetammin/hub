use super::*;
use crate::protocol::ApprovalDecision;

impl HudStateManager {
    pub fn release_client(&self, client_id: &str) {
        let pending: Vec<String> = {
            let guard = self.inner.lock().expect("HudStateInner mutex poisoned");
            guard
                .approvals
                .iter()
                .filter(|(_, entry)| entry.owner == client_id)
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in pending {
            let _ = self.resolve_approval_internal(&id, ApprovalDecision::Fallback, false);
        }
    }
}
