use hud_platform_win::acl::{private_directory, private_file};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::{Read, Write}, path::{Path, PathBuf}};
use uuid::Uuid;

const MAX_ROWS: usize = 1000;
const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageReceipt {
    pub id: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub client: String,
    pub state: String,
    pub at_ms: i64,
    pub reason: Option<String>,
    pub reply_to: Option<String>,
    pub depth: u8,
    pub operation: String,
}

impl MessageReceipt {
    pub(super) fn result(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["delivered"] = match self.state.as_str() {
            "failed" => false.into(),
            "uncertain" => serde_json::Value::Null,
            _ => true.into(),
        };
        value
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Record {
    pub receipt: MessageReceipt,
    pub attempt: String,
    pub fingerprint: String,
    pub sender_turn: Option<String>,
    pub destination_turn: Option<String>,
}

pub(super) struct Journal {
    directory: PathBuf,
    pub records: Vec<Record>,
}

impl Journal {
    pub fn load(directory: PathBuf) -> Self {
        let records = private_file(&directory.join("message-journal.json"), false).ok()
            .and_then(|file| {
                let mut bytes = Vec::new();
                file.take(4 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
                serde_json::from_slice(&bytes).ok()
            }).unwrap_or_default();
        Self { directory, records }
    }

    pub fn find_attempt(&self, from: Option<&str>, attempt: &str, fingerprint: &str) -> Result<Option<MessageReceipt>, String> {
        self.records.iter().rev().find(|row| row.attempt == attempt && row.receipt.from.as_deref() == from)
            .map(|row| {
                if row.fingerprint != fingerprint {
                    return Err("The request id was already used for a different action.".into());
                }
                Ok(row.receipt.clone())
            }).transpose()
    }

    pub fn reserve(&mut self, record: Record) -> Result<(), String> {
        let mut records = self.records.clone();
        let cutoff = record.receipt.at_ms - WEEK_MS;
        records.retain(|row| row.receipt.at_ms >= cutoff);
        if records.len() >= MAX_ROWS { records.drain(..records.len() - MAX_ROWS + 1); }
        records.push(record);
        write_private_json(&self.directory, "message-journal.json", &records)?;
        self.records = records;
        Ok(())
    }

    pub fn finish(&mut self, receipt: MessageReceipt, destination_turn: Option<String>) -> MessageReceipt {
        let Some(index) = self.records.iter().position(|row| row.receipt.id == receipt.id) else {
            return receipt;
        };
        let mut records = self.records.clone();
        records[index].receipt = receipt.clone();
        records[index].destination_turn = destination_turn;
        match write_private_json(&self.directory, "message-journal.json", &records) {
            Ok(()) => { self.records = records; receipt }
            Err(_) => self.records[index].receipt.clone(),
        }
    }

    pub fn recent(&self, sender: Option<&str>, since: Option<i64>, limit: usize) -> Vec<MessageReceipt> {
        let cutoff = since.unwrap_or(i64::MIN).max(chrono::Utc::now().timestamp_millis() - WEEK_MS);
        self.records.iter().rev().filter(|row| row.receipt.at_ms >= cutoff &&
            sender.is_none_or(|from| row.receipt.from.as_deref() == Some(from)))
            .take(limit).map(|row| row.receipt.clone()).collect()
    }
}

pub(super) fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn write_private_json(directory: &Path, name: &str, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    write_private_bytes(directory, name, &bytes)
}

pub(super) fn write_private_bytes(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    private_directory(directory.parent().ok_or("Agent HUD data directory is unavailable")?)?;
    private_directory(directory)?;
    let temp = directory.join(format!(".write-{}", Uuid::new_v4()));
    let result = (|| {
        let mut file = private_file(&temp, true)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, directory.join(name))?;
        Ok::<_, std::io::Error>(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temp); }
    result.map_err(|error| format!("Agent HUD could not write its local state: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_ids_survive_restart_and_reject_changed_payloads() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let path = directory.path().join("mcp");
        let mut journal = Journal::load(path.clone());
        let receipt = MessageReceipt {
            id: "message".into(), from: Some("sender".into()), to: Some("target".into()),
            client: "codex".into(), state: "uncertain".into(), at_ms: chrono::Utc::now().timestamp_millis(),
            depth: 1, reason: None, reply_to: None, operation: "queue".into(),
        };
        let payload = fingerprint(b"sample");
        assert!(journal.find_attempt(Some("sender"), "request", &payload).unwrap().is_none());
        journal.reserve(Record {
            receipt: receipt.clone(), attempt: "request".into(), fingerprint: payload.clone(),
            sender_turn: None, destination_turn: None,
        }).unwrap();
        let journal = Journal::load(path);
        let duplicate = journal.find_attempt(Some("sender"), "request", &payload).unwrap().unwrap();
        assert_eq!(duplicate.id, receipt.id);
        assert_eq!(duplicate.state, "uncertain");
        assert!(journal.find_attempt(Some("sender"), "request", "changed").is_err());
        assert!(journal.find_attempt(Some("another"), "request", &payload).unwrap().is_none());
    }
}
