use super::{nonempty, PendingCard, ReplyKind};
use hud_core::{ApprovalInteraction, ApprovalQuestion, ApprovalQuestionOption};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub(super) fn question_cards(turn: &Value) -> Vec<PendingCard> {
    let Some(turn_id) = nonempty(&turn["turnId"]) else {
        return vec![];
    };
    let Some(items) = turn["items"].as_array() else {
        return vec![];
    };
    let answered = items.iter().flat_map(answered_keys).collect::<HashSet<_>>();
    items.iter().filter(|item| item["type"] == "agentMessage").flat_map(|item| {
        let source = nonempty(&item["id"]);
        item["questions"].as_array().into_iter().flatten().enumerate().filter_map({
            let answered = &answered;
            move |(index, question)| {
                let source = source?;
                let title = nonempty(&question["title"])?;
                let key = json!(["request_user_input_async",source,index]).to_string();
                if answered.contains(&key) { return None; }
                let options = match &question["options"] {
                    Value::Null => vec![],
                    Value::Array(options) if options.len() <= 24 => options.iter().map(|opt| {
                        Some(ApprovalQuestionOption { label: nonempty(opt)?.to_owned(), description: None })
                    }).collect::<Option<Vec<_>>>()?,
                    _ => return None,
                };
                let input = json!({"turnId":turn_id,"sourceItemId":source,"questionIndex":index,"question":question});
                Some(PendingCard {
                    key: format!("question:{turn_id}:{key}:{:x}", Sha256::digest(input.to_string())),
                    tool_name: "request_user_input_async".into(),
                    summary: title.to_owned(),
                    input,
                    interaction: ApprovalInteraction::Question { questions: vec![ApprovalQuestion {
                        key: key.clone(), question: title.to_owned(), header: None, options, multi_select: false,
                    }] },
                    reply: ReplyKind::Question { key, title: title.to_owned(), turn_id: turn_id.to_owned() },
                })
            }
        })
    }).collect()
}

fn answered_keys(item: &Value) -> Vec<String> {
    let content = match item["type"].as_str() {
        Some("userMessage") => &item["content"],
        Some("steeringUserMessage") if item["status"] == "accepted" => &item["input"],
        _ => return vec![],
    };
    let Some(part) = content
        .as_array()
        .filter(|parts| parts.len() == 1)
        .and_then(|parts| parts.first())
        .filter(|part| part["type"] == "text")
    else {
        return vec![];
    };
    let Some(text) = part["text"]
        .as_str()
        .and_then(|text| {
            text.trim()
                .strip_prefix("<send_user_message_question_reply>")
        })
        .and_then(|text| text.strip_suffix("</send_user_message_question_reply>"))
    else {
        return vec![];
    };
    let Ok(payload) = serde_json::from_str::<Value>(text) else {
        return vec![];
    };
    let entries = match &payload {
        Value::Array(entries) => entries.as_slice(),
        Value::Object(_) => std::slice::from_ref(&payload),
        _ => return vec![],
    };
    entries
        .iter()
        .filter_map(|entry| {
            let key = nonempty(&entry["questionItemId"])?;
            nonempty(&entry["question"])?;
            nonempty(&entry["answer"])?;
            Some(key.to_owned())
        })
        .collect()
}
