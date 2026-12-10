use hud_platform_win::acl::{private_directory, private_file};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

const MAX_ROWS: usize = 1000;
const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const PULL_REPLY_MS: i64 = 60 * 60 * 1000;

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
    pub depth: u32,
    pub operation: String,
    /// Set on a follow-up: the message it is chasing.
    #[serde(default)]
    pub follows: Option<String>,
}

impl MessageReceipt {
    pub(super) fn result(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["delivered"] = match self.state.as_str() {
            "failed" | "cancelled" | "expired" => false.into(),
            "uncertain" | "awaiting_pickup" | "launched" | "awaiting_trust" => serde_json::Value::Null,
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
    /// The first message of this handoff. Empty on rows written before chains were stored.
    #[serde(default)]
    pub chain: String,
    #[serde(default)]
    pub asked: bool,
    #[serde(default)]
    pub replied_by: Option<String>,
    #[serde(default)]
    pub steered_into: Option<String>,
    #[serde(default)]
    pub ended_at_ms: Option<i64>,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub followed: bool,
    #[serde(default)]
    pub follows: Option<String>,
    #[serde(default)]
    pub call_id: Option<String>,
    /// SHA-256 of the delivered text, so a later prompt can be recognised.
    #[serde(default)]
    pub text_hash: String,
    #[serde(default)]
    pub answered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_reply: Option<String>,
}

impl Record {
    pub(super) fn open(receipt: MessageReceipt, attempt: impl Into<String>, fingerprint: impl Into<String>, sender_turn: Option<String>) -> Self {
        Self {
            receipt, attempt: attempt.into(), fingerprint: fingerprint.into(), sender_turn, destination_turn: None,
            chain: String::new(), asked: false, replied_by: None, steered_into: None, ended_at_ms: None,
            checked: false, followed: false, follows: None, call_id: None, text_hash: String::new(), answered: false,
            pull_reply: None,
        }
    }
}

pub(super) struct Journal {
    directory: PathBuf,
    pub records: Vec<Record>,
    /// The receipt files read so far, keyed by path: each is read again only
    /// once its modified time or its length moved, and entries for files that
    /// vanished are dropped (agenthub 16e52532: the hand-off follow-up opened
    /// every queued receipt every round otherwise, and most rounds nothing
    /// had changed).
    known: HashMap<PathBuf, ((Option<SystemTime>, u64), Value)>,
    /// How many receipt files were actually opened, for the tests.
    reads: u64,
}

/// Shortest client re-check window for a taken-but-unconfirmed receipt: the
/// Windows completion hook's 8 s (the Claude channel and the add-ons re-check
/// at 60 s and 90 s). It must stay at or below all of them — an early ask only
/// repeats a read, a late one would delay the outcome.
const RECEIPT_TAKEN_RECHECK_MS: i64 = 8_000;
/// Keys a queued receipt may hold while it is still only waiting; anything
/// else is treated as a client decision and the client is asked again.
const WAITING_KEYS: [&str; 10] = [
    "id", "text", "at", "expiresAt", "mode", "model", "asUser", "cwd", "reasoningEffort", "takenAt",
];

impl Journal {
    pub fn load(directory: PathBuf) -> Self {
        let records = private_file(&directory.join("message-journal.json"), false).ok()
            .and_then(|file| {
                let mut bytes = Vec::new();
                file.take(4 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
                serde_json::from_slice(&bytes).ok()
            }).unwrap_or_default();
        Self { directory, records, known: HashMap::new(), reads: 0 }
    }

    /// The earliest moment this receipt's outcome could move without the file
    /// changing: its expiry, or a taken stamp plus the shortest client re-check
    /// window. `None` — the file is gone or unreadable, so the caller must ask
    /// the client as before. A file is opened again only once its modified
    /// time or its length moved; a failed read is not cached.
    pub(super) fn receipt_due_at(&mut self, path: &Path, now: i64) -> Option<i64> {
        let Some(stamp) = receipt_stamp(path) else {
            self.known.remove(path);
            return None;
        };
        let body = match self.known.get(path) {
            Some((kept, body)) if *kept == stamp => body.clone(),
            _ => {
                let body = read_receipt_file(path)?;
                self.reads += 1;
                self.known.insert(path.to_path_buf(), (stamp, body.clone()));
                body
            }
        };
        Some(receipt_due_at_body(&body, now))
    }

    /// Forgets entries for receipts no longer polled, so a finished row's file
    /// is dropped and a recreated one under it is read fresh.
    pub(super) fn retain_receipts(&mut self, keep: &HashSet<PathBuf>) {
        self.known.retain(|path, _| keep.contains(path));
    }

    pub(super) fn receipt_reads(&self) -> u64 {
        self.reads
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
        for old in &mut records {
            if old.pull_reply.is_some() && old.receipt.at_ms < record.receipt.at_ms - PULL_REPLY_MS {
                old.pull_reply = None;
                if old.receipt.state == "awaiting_pickup" {
                    old.receipt.state = "expired".into();
                    old.receipt.reason = Some("The reply was not retrieved before it expired.".into());
                }
            }
        }
        if record.pull_reply.is_some() && records.iter().filter(|row| row.pull_reply.is_some()).count() >= 8 {
            return Err("The Agent HUD reply inbox is full. Retrieve pending replies or try again after they expire.".into());
        }
        if records.len() >= MAX_ROWS { records.drain(..records.len() - MAX_ROWS + 1); }
        records.push(record);
        write_private_json(&self.directory, "message-journal.json", &records)?;
        self.records = records;
        Ok(())
    }

    pub fn by_call(&self, call: &str) -> Option<&Record> {
        self.records.iter().rev().find(|row| row.call_id.as_deref() == Some(call))
    }

    pub fn patch(&mut self, id: &str, edit: impl FnOnce(&mut Record)) -> bool {
        let Some(index) = self.records.iter().position(|row| row.receipt.id == id) else { return false };
        let mut records = self.records.clone();
        edit(&mut records[index]);
        match write_private_json(&self.directory, "message-journal.json", &records) {
            Ok(()) => { self.records = records; true }
            Err(_) => false,
        }
    }

    pub fn note_reply(&mut self, parent: &str, reply_id: &str) {
        let origin = self.records.iter().find(|row| row.receipt.id == parent)
            .and_then(|row| row.follows.clone().or(row.receipt.follows.clone()));
        self.patch(parent, |record| record.replied_by = Some(reply_id.to_owned()));
        if let Some(origin) = origin {
            self.patch(&origin, |record| {
                if record.replied_by.is_none() { record.replied_by = Some(reply_id.to_owned()); }
            });
        }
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

    pub fn replies(&mut self, recipient: &str, since: i64) -> Result<Vec<serde_json::Value>, String> {
        let cutoff = chrono::Utc::now().timestamp_millis() - PULL_REPLY_MS;
        let mut records = self.records.clone();
        let mut changed = false;
        let mut replies = Vec::new();
        for row in &mut records {
            let Some(text) = row.pull_reply.as_ref() else { continue; };
            if row.receipt.at_ms < cutoff {
                row.pull_reply = None;
                if row.receipt.state == "awaiting_pickup" {
                    row.receipt.state = "expired".into();
                    row.receipt.reason = Some("The reply was not retrieved before it expired.".into());
                }
                changed = true;
                continue;
            }
            if row.receipt.to.as_deref() != Some(recipient) || row.receipt.at_ms < since { continue; }
            if row.receipt.state == "awaiting_pickup" {
                row.receipt.state = "picked_up".into();
                row.receipt.reason = None;
                changed = true;
            }
            replies.push(serde_json::json!({"receipt": row.receipt, "text": text}));
        }
        if changed {
            write_private_json(&self.directory, "message-journal.json", &records)?;
            self.records = records;
        }
        Ok(replies)
    }
}

pub(super) fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A receipt file's identity: its modified time and length.
fn receipt_stamp(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

fn read_receipt_file(path: &Path) -> Option<Value> {
    let mut bytes = Vec::new();
    private_file(path, false).ok()?.take(256 * 1024).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// When this receipt's outcome could next move without the file changing: its
/// expiry, or a taken stamp plus the shortest client re-check window. A body
/// with any unknown key already holds a client decision, so the client is
/// asked again right away.
fn receipt_due_at_body(body: &Value, now: i64) -> i64 {
    let Some(map) = body.as_object() else { return now };
    if map.keys().any(|key| !WAITING_KEYS.contains(&key.as_str())) {
        return now;
    }
    let mut due = i64::MAX;
    if let Some(at) = body["expiresAt"].as_i64() {
        due = due.min(at);
    }
    if let Some(at) = body["takenAt"].as_i64() {
        due = due.min(at.saturating_add(RECEIPT_TAKEN_RECHECK_MS));
    }
    due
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
            depth: 1, reason: None, reply_to: None, operation: "queue".into(), follows: None,
        };
        let payload = fingerprint(b"sample");
        assert!(journal.find_attempt(Some("sender"), "request", &payload).unwrap().is_none());
        journal.reserve(Record::open(receipt.clone(), "request", payload.clone(), None)).unwrap();
        let journal = Journal::load(path);
        let duplicate = journal.find_attempt(Some("sender"), "request", &payload).unwrap().unwrap();
        assert_eq!(duplicate.id, receipt.id);
        assert_eq!(duplicate.state, "uncertain");
        assert!(journal.find_attempt(Some("sender"), "request", "changed").is_err());
        assert!(journal.find_attempt(Some("another"), "request", &payload).unwrap().is_none());
    }

    #[test]
    fn by_call_tracks_auto_steer_success_and_fallback_queued_record() {
        let directory = crate::test_support::TempDir::new().unwrap();
        let path = directory.path().join("mcp");
        let mut journal = Journal::load(path);
        let now = chrono::Utc::now().timestamp_millis();
        let steer_receipt = MessageReceipt {
            id: "m-steer".into(), from: Some("sender".into()), to: Some("target".into()),
            client: "codex".into(), state: "uncertain".into(), at_ms: now,
            depth: 1, reason: None, reply_to: None, operation: "steer".into(), follows: None,
        };
        let mut steer_record = Record::open(steer_receipt.clone(), "attempt-1", fingerprint(b"hello"), None);
        steer_record.call_id = Some("call-1".into());
        journal.reserve(steer_record).unwrap();

        // When auto_steer succeeds, by_call returns the steer record.
        let mut succeeded = steer_receipt.clone();
        succeeded.state = "steered".into();
        journal.finish(succeeded, Some("turn-1".into()));
        let found = journal.by_call("call-1").unwrap();
        assert_eq!(found.receipt.id, "m-steer");
        assert_eq!(found.receipt.state, "steered");

        // When auto_steer fails and falls back, clearing failed steer's call_id
        // and reserving the queued fallback record makes by_call return the queued record.
        let mut failed = steer_receipt;
        failed.state = "failed".into();
        failed.reason = Some("steer rejected".into());
        journal.finish(failed, None);
        assert!(journal.patch("m-steer", |r| r.call_id = None));

        let queued_receipt = MessageReceipt {
            id: "m-steer-queued".into(), from: Some("sender".into()), to: Some("target".into()),
            client: "codex".into(), state: "queued".into(), at_ms: now + 1,
            depth: 1, reason: None, reply_to: None, operation: "queue".into(), follows: None,
        };
        let mut queued_record = Record::open(queued_receipt, "attempt-1-queued", fingerprint(b"hello"), None);
        queued_record.call_id = Some("call-1".into());
        journal.reserve(queued_record).unwrap();

        let found = journal.by_call("call-1").unwrap();
        assert_eq!(found.receipt.id, "m-steer-queued");
        assert_eq!(found.receipt.state, "queued");
    }
}
