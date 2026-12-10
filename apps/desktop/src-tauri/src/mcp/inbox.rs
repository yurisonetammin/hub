use super::{sender::parse_client, McpHost, MessageReceipt};
use serde_json::{json, Value};

impl McpHost {
    pub fn user_messages(&self) -> Vec<Value> {
        let rows = self.0.journal.lock().unwrap().recent(None, None, 50);
        rows.into_iter()
            .map(|row| {
                let mut value = row.result();
                value["canWithdraw"] = json!(
                    row.state == "queued"
                        && row
                            .to
                            .as_deref()
                            .zip(parse_client(&row.client))
                            .is_some_and(|(target, client)| super::stop_mailbox::can_withdraw(
                                &self.0.directory,
                                client,
                                target,
                                &row.id
                            ))
                );
                value
            })
            .collect()
    }

    pub fn user_withdraw(&self, id: &str) -> Result<MessageReceipt, String> {
        let mut receipt = self
            .0
            .journal
            .lock()
            .unwrap()
            .records
            .iter()
            .find(|row| row.receipt.id == id)
            .filter(|row| row.receipt.state == "queued")
            .map(|row| row.receipt.clone())
            .ok_or("This message is no longer queued.")?;
        let (target, client) = receipt
            .to
            .as_deref()
            .zip(parse_client(&receipt.client))
            .ok_or("No completion hook can withdraw this message.")?;
        let gate = self.gate(target);
        let _held = gate.lock().unwrap();
        super::stop_mailbox::withdraw(&self.0.directory, client, target, id)?;
        receipt.state = "cancelled".into();
        receipt.reason = None;
        Ok(self.0.journal.lock().unwrap().finish(receipt, None))
    }
}

#[cfg(test)]
mod tests {
    use crate::mcp::{
        chain,
        journal::{Journal, Record},
    };
    use hud_core::AgentKind;

    #[test]
    fn pending_reply_is_visible_only_to_its_recipient_and_repeatable_after_restart() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let directory = temp.path().join("mcp");
        let mut journal = Journal::load(directory.clone());
        let mut receipt = chain::receipt(
            Some("sender".into()),
            Some("recipient".into()),
            AgentKind::Cursor,
            Some("parent".into()),
            2,
            "queue",
        );
        receipt.state = "awaiting_pickup".into();
        let mut record = Record::open(receipt, "reply-attempt", "fixture", None);
        record.pull_reply = Some("private fixture".into());
        journal.reserve(record).unwrap();
        assert!(journal.replies("another", i64::MIN).unwrap().is_empty());
        let first = journal.replies("recipient", i64::MIN).unwrap();
        assert_eq!(first[0]["text"], "private fixture");
        assert_eq!(first[0]["receipt"]["state"], "picked_up");
        let mut restarted = Journal::load(directory);
        assert_eq!(restarted.replies("recipient", i64::MIN).unwrap(), first);
        assert!(restarted.replies("recipient", i64::MAX).unwrap().is_empty());
    }
}
