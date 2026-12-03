//! Read-only reader for CodeBuddy and CodeBuddy CN `state.vscdb` credentials,
//! plus shared Tencent Copilot session normalization (`uid+jwt` parsing).
use super::platform;
use crate::agents::common::with_readonly_sqlite;
use crate::agents::types::ScanContext;
use rusqlite::types::ValueRef;
use serde_json::Value;
use std::path::Path;

pub const KEY_GLOBAL: &str = r#"secret://{"extensionId":"tencent-cloud.coding-copilot","key":"planning-genie.new.accessToken"}"#;
pub const KEY_CN: &str = r#"secret://{"extensionId":"tencent-cloud.coding-copilot","key":"planning-genie.new.accessTokencn"}"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuddyAuth {
    pub access_token: String,
    pub uid: Option<String>,
    pub email: Option<String>,
    pub nickname: Option<String>,
    pub enterprise_id: Option<String>,
    pub domain: Option<String>,
}

/// Reads CodeBuddy (`china == false`) or CodeBuddy CN (`china == true`) local credentials
/// from `User/globalStorage/state.vscdb` without modifying the database.
pub fn read_codebuddy_local(
    ctx: &ScanContext,
    china: bool,
) -> Result<Option<BuddyAuth>, String> {
    let app_name = if china { "CodeBuddy CN" } else { "CodeBuddy" };
    let db_path = match platform::codebuddy_vscdb_candidates(ctx, china)
        .into_iter()
        .find(|p| p.is_file())
    {
        Some(p) => p,
        None => return Ok(None),
    };
    let has_cn_db = !china
        && platform::codebuddy_vscdb_candidates(ctx, true)
            .into_iter()
            .any(|p| p.is_file());
    let app_data = ctx.appdata.as_deref();
    read_codebuddy_vscdb(&db_path, china, has_cn_db, |encrypted| {
        let Some(base) = app_data else {
            return Err(format!("{app_name} AppData path unavailable for safeStorage decryption."));
        };
        platform::unseal_safe_storage(base, app_name, encrypted)
    })
}

/// Core read-only SQLite + secret unsealing helper, testable with custom unsealer.
pub fn read_codebuddy_vscdb<F>(
    db_path: &Path,
    china: bool,
    has_cn_db: bool,
    unsealer: F,
) -> Result<Option<BuddyAuth>, String>
where
    F: FnOnce(&[u8]) -> Result<String, String>,
{
    let rows = with_readonly_sqlite(db_path, |conn| {
        let mut stmt = conn
            .prepare("SELECT key, value FROM ItemTable WHERE key IN (?1, ?2)")
            .map_err(|e| format!("prepare ItemTable query: {e}"))?;
        let mut rows = stmt
            .query([KEY_GLOBAL, KEY_CN])
            .map_err(|e| format!("query ItemTable: {e}"))?;
        let mut out = Vec::new();
        while let Ok(Some(row)) = rows.next() {
            let k = match row.get_ref(0).ok() {
                Some(ValueRef::Text(b)) => std::str::from_utf8(b).ok().map(str::to_owned),
                _ => None,
            };
            let v = match row.get_ref(1).ok() {
                Some(ValueRef::Text(b)) | Some(ValueRef::Blob(b)) => {
                    std::str::from_utf8(b).ok().map(str::to_owned)
                }
                _ => None,
            };
            if let (Some(key), Some(val)) = (k, v) {
                out.push((key, val));
            }
        }
        Ok(out)
    })?;

    let lookup = |target: &str| {
        rows.iter()
            .find(|(k, _)| k == target)
            .map(|(_, v)| v.as_str())
            .filter(|s| !s.trim().is_empty())
    };
    let raw = if china {
        lookup(KEY_CN)
    } else {
        lookup(KEY_GLOBAL).or_else(|| (!has_cn_db).then(|| lookup(KEY_CN)).flatten())
    };
    let Some(stored) = raw else {
        return Ok(None);
    };
    let plain = unseal_vscode_secret(stored, unsealer)?;
    let parsed = match serde_json::from_str::<Value>(&plain) {
        Ok(val) => val,
        Err(_) => Value::String(plain),
    };
    Ok(parse_buddy_session(&parsed))
}

/// Unseals a VS Code `ItemTable` `secret://...` value (`{"type":"Buffer","data":[...]}` or plain).
pub fn unseal_vscode_secret<F>(stored: &str, unsealer: F) -> Result<String, String>
where
    F: FnOnce(&[u8]) -> Result<String, String>,
{
    if let Ok(parsed) = serde_json::from_str::<Value>(stored) {
        if parsed["type"] == "Buffer" {
            let data = parsed["data"]
                .as_array()
                .ok_or_else(|| "Unsupported VS Code Buffer secret format.".to_string())?;
            let mut bytes = Vec::with_capacity(data.len());
            for item in data {
                let b = item
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| "Unsupported byte in VS Code Buffer secret.".to_string())?;
                bytes.push(b);
            }
            return match unsealer(&bytes) {
                Ok(plain) => Ok(plain),
                Err(why) => {
                    if bytes.starts_with(b"{") {
                        std::str::from_utf8(&bytes)
                            .map(str::to_owned)
                            .map_err(|_| why)
                    } else {
                        Err(why)
                    }
                }
            };
        }
    }
    Ok(stored.to_owned())
}

/// Normalizes a WorkBuddy / CodeBuddy / CodeBuddy CN auth payload into `BuddyAuth`.
pub fn parse_buddy_session(session: &Value) -> Option<BuddyAuth> {
    if let Some(raw) = session.as_str() {
        let (prefix_uid, token) = split_uid_token(raw)?;
        return Some(BuddyAuth {
            access_token: token,
            uid: prefix_uid,
            email: None,
            nickname: None,
            enterprise_id: None,
            domain: None,
        });
    }
    let raw_token = json_text(&session["auth"]["accessToken"])
        .or_else(|| json_text(&session["accessToken"]))
        .or_else(|| json_text(&session["token"]))?;
    let (prefix_uid, access_token) = split_uid_token(&raw_token)?;
    let uid = json_text(&session["account"]["uid"])
        .or_else(|| json_text(&session["uid"]))
        .or_else(|| json_text(&session["userId"]))
        .or(prefix_uid);
    let email = json_text(&session["account"]["email"]).or_else(|| json_text(&session["email"]));
    let nickname = json_text(&session["account"]["nickname"])
        .or_else(|| json_text(&session["nickname"]))
        .or_else(|| json_text(&session["account"]["username"]));
    let enterprise_id = json_text(&session["account"]["enterpriseId"])
        .or_else(|| json_text(&session["enterpriseId"]));
    let domain = json_text(&session["auth"]["domain"]).or_else(|| json_text(&session["domain"]));
    Some(BuddyAuth {
        access_token,
        uid,
        email,
        nickname,
        enterprise_id,
        domain,
    })
}

fn split_uid_token(raw: &str) -> Option<(Option<String>, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((uid, jwt)) = trimmed.split_once('+') {
        let jwt = jwt.trim();
        if jwt.is_empty() {
            return None;
        }
        let uid = (!uid.trim().is_empty()).then(|| uid.trim().to_owned());
        Some((uid, jwt.to_owned()))
    } else {
        Some((None, trimmed.to_owned()))
    }
}

fn json_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
