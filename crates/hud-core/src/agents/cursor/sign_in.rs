use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use rusqlite::{types::ValueRef, Connection};
use serde_json::Value;

const SEALED_PREFIX: &str = "cursor-safe-storage:v1:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorSignIn {
    pub user: String,
    pub token: String,
    pub email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInError {
    Missing,
    SignedOut,
    EncryptedToken,
    Expired,
    InvalidFormat(String),
}

/// Decodes a JWT payload segment without verifying signature (for `sub` and `exp`).
pub fn decode_jwt_claims(token: &str) -> Option<Value> {
    let payload_b64 = token.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .or_else(|_| {
            let pad = (4 - payload_b64.len() % 4) % 4;
            STANDARD.decode(format!("{payload_b64}{}", "=".repeat(pad)))
        })
        .ok()?;
    serde_json::from_slice::<Value>(&decoded).ok()
}

/// Extracts Cursor auth token and cached email from `ItemTable` in `state.vscdb`,
/// without safe-storage decryption.
pub fn read_sign_in_from_conn(conn: &Connection, now_ms: i64) -> Result<CursorSignIn, SignInError> {
    read_sign_in_with_unsealer(conn, now_ms, |_| Err("encrypted".into()))
}

/// Extracts Cursor auth token and cached email from `ItemTable` in `state.vscdb`,
/// opening `cursor-safe-storage:v1:` tokens with `unsealer`.
pub fn read_sign_in_with_unsealer<F>(
    conn: &Connection,
    now_ms: i64,
    unsealer: F,
) -> Result<CursorSignIn, SignInError>
where
    F: FnOnce(&[u8]) -> Result<String, String>,
{
    let mut stmt = conn
        .prepare("SELECT key, value FROM ItemTable WHERE key IN ('cursorAuth/accessToken', 'cursorAuth/cachedEmail')")
        .map_err(|e| SignInError::InvalidFormat(e.to_string()))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| SignInError::InvalidFormat(e.to_string()))?;

    let mut stored_token: Option<String> = None;
    let mut email: Option<String> = None;
    while let Ok(Some(row)) = rows.next() {
        let key = match row.get_ref(0).ok() {
            Some(ValueRef::Text(b)) => std::str::from_utf8(b).ok().unwrap_or(""),
            _ => continue,
        };
        let val = match row.get_ref(1).ok() {
            Some(ValueRef::Text(b)) => std::str::from_utf8(b).ok().map(str::to_string),
            Some(ValueRef::Blob(b)) => std::str::from_utf8(b).ok().map(str::to_string),
            _ => None,
        };
        if key == "cursorAuth/accessToken" {
            stored_token = val.filter(|s| !s.is_empty());
        } else if key == "cursorAuth/cachedEmail" {
            email = val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        }
    }

    let Some(stored) = stored_token else {
        return Err(SignInError::SignedOut);
    };
    let token = if let Some(encoded) = stored.strip_prefix(SEALED_PREFIX) {
        let encrypted = STANDARD
            .decode(encoded.trim())
            .map_err(|_| SignInError::EncryptedToken)?;
        unsealer(&encrypted).map_err(|_| SignInError::EncryptedToken)?
    } else {
        stored
    };
    if token.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n')) {
        return Err(SignInError::InvalidFormat("control characters in token".into()));
    }
    let claims = decode_jwt_claims(&token)
        .ok_or_else(|| SignInError::InvalidFormat("token is not a valid JWT".into()))?;
    let now_secs = now_ms as f64 / 1000.0;
    if !claims["exp"].as_f64().is_some_and(|exp| exp > now_secs + 60.0) {
        return Err(SignInError::Expired);
    }
    let user = claims["sub"]
        .as_str()
        .and_then(|sub| sub.rsplit('|').next())
        .filter(|u| {
            !u.is_empty()
                && u.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
        .ok_or_else(|| SignInError::InvalidFormat("missing sub claim".into()))?;

    Ok(CursorSignIn {
        user: user.to_string(),
        token,
        email,
    })
}
