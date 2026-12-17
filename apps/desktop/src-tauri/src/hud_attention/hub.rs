//! One record per waiting request. A decision is claimed once, then written once.
//! "Resumed" requires a later event from the same turn, not the click itself.

use hud_core::{ApprovalDecision, ApprovalInteraction, ApprovalRequest, HudSnapshot, RiskLevel};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Open, Sending, Sent, Resumed, #[allow(dead_code)] Denied, External, Unknown, Expired, Finished,
}

#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub id: String,
    pub rev: u64,
    pub source: String,
    pub kind: String,
    pub phase: Phase,
    pub title: String,
    pub summary: String,
    pub agent: String,
    pub actions: Vec<String>,
    pub risk: Option<String>,
    pub created_at: i64,
    pub expires_at: Option<i64>,
    pub seen: bool,
    pub target: Value,
    pub writes: u32,
}

#[derive(Clone)]
pub(crate) struct Row {
    pub card: Card,
    pub token: String,
    #[allow(dead_code)]
    pub turn: String,
    pub chat: String,
    writable: bool,
    claimed: bool,
    nonces: HashMap<String, Value>,
    last: Option<Value>,
}

impl Row {
    fn close(&mut self) {
        self.card.phase = Phase::Finished;
        self.card.actions.clear();
        self.card.rev += 1;
        self.writable = false;
        self.claimed = true;
    }
}

#[derive(Default)]
pub struct TurnInfo {
    pub agent: String,
    pub project: String,
    pub cwd: String,
    pub title: String,
    pub summary: String,
}

pub enum WriteFate {
    Written,
    Rejected,
    Unknown,
}

#[derive(Default)]
pub struct Hub {
    rows: Vec<Row>,
    epoch: u64,
}

impl Hub {
    pub fn ingest_snapshot(&mut self, snapshot: &HudSnapshot) {
        let live: Vec<_> = snapshot.approvals.iter().map(|request| request.id.clone()).collect();
        self.rows.retain(|row| row.card.source != "hook" || live.contains(&row.token) || row.card.phase != Phase::Open);
        for request in &snapshot.approvals {
            self.upsert_hook(request);
        }
    }

    #[allow(dead_code)]
    pub fn note_request(&mut self, request: &ApprovalRequest) {
        self.upsert_hook(request);
    }

    pub fn note_managed(&mut self, chat: &str, token: &str, turn: &str, summary: &str, allow: bool, high_risk: bool) {
        let actions = if allow { vec!["deny".into(), "allow_once".into()] } else { vec!["open_client".into()] };
        let phase = if allow { Phase::Open } else { Phase::External };
        let risk = high_risk.then(|| "high".into());
        if self.rows.iter().any(|row| row.chat == chat && row.turn == turn &&
            (row.card.source == "task" || row.token == token)) { return; }
        for row in &mut self.rows {
            if row.chat == chat && row.card.source == "managed" && matches!(row.card.phase, Phase::Open | Phase::External) {
                row.close();
            }
        }
        let summary = summary.to_owned();
        self.epoch += 1;
        let id = format!("managed:{chat}:{}", self.epoch);
        self.rows.push(Row {
            token: token.into(), turn: turn.into(), chat: chat.into(), writable: allow,
            claimed: false, nonces: HashMap::new(), last: None,
            card: Card {
                id, rev: 1, source: "managed".into(), kind: "tool".into(), phase,
                title: String::new(), summary, agent: String::new(), actions, risk,
                created_at: chrono::Utc::now().timestamp_millis(), expires_at: None, seen: false,
                target: json!({ "chat": chat }), writes: 0,
            },
        });
        self.epoch += 1;
    }

    pub fn withdraw(&mut self, chat: &str, turn: &str) {
        for row in &mut self.rows {
            if row.chat == chat && row.turn == turn && row.card.source == "managed"
                && matches!(row.card.phase, Phase::Open | Phase::External) {
                row.close();
            }
        }
    }

    pub fn describe(&mut self, chat: &str, turn: &str, info: TurnInfo) {
        for row in &mut self.rows {
            if row.chat != chat || row.turn != turn || row.card.source == "hook" { continue; }
            row.card.agent.clone_from(&info.agent);
            row.card.title.clone_from(&info.title);
            row.card.target = json!({"chat":chat, "project":info.project, "cwd":info.cwd});
            if row.card.source == "task" { row.card.summary.clone_from(&info.summary); }
        }
    }

    pub fn note_progress(&mut self, chat: &str, key: &str) {
        for row in &mut self.rows {
            let same = row.turn == key || (!row.turn.is_empty() && key.starts_with(&format!("{}:", row.turn)));
            if row.chat == chat && same && row.card.phase == Phase::Sent {
                row.card.phase = Phase::Resumed;
                row.card.rev += 1;
            }
        }
    }

    pub fn note_turn_end(&mut self, chat: &str, turn: &str, status: &str) {
        let kind = match status {
            "completed" | "done" => "completed",
            "failed" | "error" => "error",
            "cancelled" | "interrupted" | "stopped" => "stopped",
            _ => return,
        };
        if self.rows.iter().any(|r| r.card.source == "task" && r.chat == chat && r.turn == turn) { return; }
        for row in &mut self.rows {
            if row.chat == chat && row.turn == turn && row.card.source != "task" { row.close(); }
        }
        let id = format!("result:{chat}:{turn}:{kind}");
        self.rows.push(Row {
            token: String::new(), turn: turn.into(), chat: chat.into(), writable: false,
            claimed: true, nonces: HashMap::new(), last: None,
            card: Card {
                id, rev: 1, source: "task".into(), kind: kind.into(), phase: Phase::Finished,
                title: String::new(), summary: String::new(), agent: String::new(),
                actions: Vec::new(), risk: None, created_at: chrono::Utc::now().timestamp_millis(), expires_at: None, seen: false,
                target: json!({ "chat": chat }), writes: 0,
            },
        });
    }

    pub fn prepare(&mut self, id: &str, rev: u64, nonce: &str, action: &str, via_hotkey: bool, now: i64) -> Result<String, String> {
        let row = self.rows.iter_mut().find(|row| row.card.id == id).ok_or_else(|| "That request is no longer waiting.".to_owned())?;
        let replay = row.nonces.get(nonce).cloned().or_else(|| {
            if matches!(row.card.phase, Phase::Unknown | Phase::Denied) { row.last.clone() } else { None }
        });
        if let Some(previous) = replay {
            return Err(format!("replay:{previous}"));
        }
        if !matches!(row.card.phase, Phase::Open) {
            return Err("That request is no longer waiting.".into());
        }
        if row.card.rev != rev { return Err("That card changed. Refresh it before deciding.".into()); }
        if row.card.expires_at.is_some_and(|at| at > 0 && now > at) {
            row.card.phase = Phase::Expired;
            return Err("That request expired before it was sent.".into());
        }
        if !row.card.actions.iter().any(|item| item == action) { return Err("That action is not offered for this request.".into()); }
        if via_hotkey && row.card.risk.as_deref() == Some("high") && action == "allow_once" {
            return Err("高危操作禁止快捷键直接放行，请在面板人工确认".into());
        }
        if !row.writable || action == "open_client" {
            row.card.phase = Phase::External;
            return Err("Open the original client to handle this request.".into());
        }
        if row.claimed { return Err("Another window already handled this request.".into()); }
        row.claimed = true;
        row.card.phase = Phase::Sending;
        row.card.rev += 1;
        Ok(row.token.clone())
    }

    pub fn finish(&mut self, id: &str, nonce: &str, fate: WriteFate) -> Value {
        let Some(row) = self.rows.iter_mut().find(|row| row.card.id == id) else {
            return json!({ "phase": "unknown", "writes": 0 });
        };
        let ended = row.card.phase == Phase::Finished;
        let (phase, writes) = match fate {
            WriteFate::Written => {
                row.card.writes += 1;
                row.card.phase = if row.card.phase == Phase::Finished { Phase::Finished } else { Phase::Sent };
                ("sent", row.card.writes)
            }
            WriteFate::Rejected => {
                row.claimed = true;
                row.card.phase = Phase::Denied;
                ("rejected", row.card.writes)
            }
            WriteFate::Unknown => {
                row.claimed = true;
                row.card.phase = Phase::Unknown;
                ("unknown", row.card.writes)
            }
        };
        if ended { row.card.phase = Phase::Finished; }
        let body = json!({ "phase": phase, "writes": writes, "id": id });
        row.last = Some(body.clone());
        row.nonces.insert(nonce.into(), body.clone());
        row.card.rev += 1;
        body
    }

    pub fn pending_count(&self) -> usize {
        self.rows.iter().filter(|r| r.card.source == "managed"
            && matches!(r.card.phase, Phase::Open | Phase::External)).count()
    }

    pub fn cards(&self) -> Vec<Card> {
        self.rows.iter().map(|row| row.card.clone()).collect()
    }

    pub fn token(&self, id: &str) -> Option<String> {
        self.rows.iter().find(|row| row.card.id == id).map(|row| row.token.clone())
    }

    pub fn mark_seen(&mut self, id: &str) -> bool {
        let Some(row) = self.rows.iter_mut().find(|row| row.card.id == id) else { return false };
        row.card.seen = true;
        row.card.rev += 1;
        true
    }

    pub fn chat_of(&self, id: &str) -> Option<String> {
        self.rows.iter().find(|row| row.card.id == id).map(|row| row.chat.clone())
    }

    fn upsert_hook(&mut self, request: &ApprovalRequest) {
        let id = format!("hook:{}", request.id);
        if self.rows.iter().any(|row| row.card.id == id) { return; }
        let high = request.risk_level == RiskLevel::High;
        let (kind, actions, writable) = match &request.interaction {
            ApprovalInteraction::Question { .. } => ("question", vec!["answer".into()], true),
            ApprovalInteraction::Plan { .. } => ("plan", vec!["approve_plan".into(), "keep_planning".into()], true),
            ApprovalInteraction::Tool => ("tool", vec!["deny".into(), "allow_once".into()], true),
        };
        self.insert(Row {
            token: request.id.clone(),
            turn: request.session_id.clone(),
            chat: request.session_id.clone(),
            writable, claimed: false, nonces: HashMap::new(), last: None,
            card: Card {
                id, rev: 1, source: "hook".into(), kind: kind.into(), phase: Phase::Open,
                title: request.tool_name.clone(), summary: request.summary.clone(),
                agent: format!("{:?}", request.agent).to_ascii_lowercase(),
                actions, risk: high.then(|| "high".into()),
                created_at: request.created_at_ms,
                expires_at: (request.expires_at_ms > 0).then_some(request.expires_at_ms),
                seen: false, target: json!({ "session": request.session_id, "cwd": request.cwd }),
                writes: 0,
            },
        });
    }

    fn insert(&mut self, row: Row) {
        if let Some(existing) = self.rows.iter_mut().find(|item| item.card.id == row.card.id) {
            if existing.card.phase == Phase::Open && existing.token != row.token {
                existing.token = row.token;
                existing.card.rev += 1;
                existing.card.summary = row.card.summary;
            }
            return;
        }
        self.rows.push(row);
        self.epoch += 1;
    }
}

pub fn decision_for(action: &str, fields: &Value) -> Option<ApprovalDecision> {
    match action {
        "allow_once" => Some(ApprovalDecision::AllowOnce),
        "deny" => Some(ApprovalDecision::Deny { reason: fields.get("reason").and_then(Value::as_str).map(str::to_owned) }),
        "approve_plan" => Some(ApprovalDecision::ApprovePlan {
            accept_edits: fields.get("accept_edits").and_then(Value::as_bool).unwrap_or(false),
        }),
        "keep_planning" => Some(ApprovalDecision::KeepPlanning {
            message: fields.get("message").and_then(Value::as_str).unwrap_or("").to_owned(),
        }),
        _ => None,
    }
}
