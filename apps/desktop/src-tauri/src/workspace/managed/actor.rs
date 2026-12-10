//! Replies from the workbench cards, and the managed-session actor lookup.

use super::{Control, Service};
use crate::mcp::CallContext;
use crate::workspace::store::Store;
use serde_json::Value;

impl Service {
    pub fn reply(&self, store: &Store, chat: String, token: String, accept: bool, body: Value) -> Result<Value, String> {
        self.control(&chat, Control::Decide { token, accept, body: Some(body) })?;
        store.chat_snapshot(&chat)
    }

    pub fn deliver(&self, store: &Store, chat: &str, text: &str) -> Result<(), String> {
        let request = uuid::Uuid::new_v4().to_string();
        if self.sender(chat)?.is_some() {
            store.enqueue(chat, &request, text, "review")?;
            if let Some(sender) = self.sender(chat)? {
                let _ = sender.send(Control::Wake);
            }
            return Ok(());
        }
        self.launch(store, chat, &request, text, None)
    }

    pub fn actor(&self, store: &Store, context: &CallContext) -> Option<String> {
        let token = context.managed_token.as_deref()?;
        let jobs = self.0.lock().ok()?;
        let (chat, _) = jobs.iter().find(|(_, job)| job.token.as_deref() == Some(token))?;
        let entry = store.chat(chat).ok()?;
        let native = entry.native?;
        let observed = if entry.engine == "claude-code" {
            context.claude_session.as_deref()
        } else {
            context.codex_thread.as_deref()
        };
        if observed.is_some_and(|observed| observed != native) {
            return None;
        }
        Some(format!("managed:{chat}"))
    }
}
