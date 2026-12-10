//! What a paired browser may ask for, and how a request is refused when the
//! grant is missing, unknown, revoked, expired, or short of the scope.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Sessions,
    Timeline,
    Files,
    Media,
    Send,
    Start,
    Stop,
    Answer,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Sessions => "sessions",
            Scope::Timeline => "timeline",
            Scope::Files => "files",
            Scope::Media => "media",
            Scope::Send => "send",
            Scope::Start => "start",
            Scope::Stop => "stop",
            Scope::Answer => "answer",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// No bearer token on the request at all.
    Missing,
    /// A token that pairs with nothing on this host.
    Unknown,
    /// The grant was taken away; pairing again is the only way back.
    Revoked,
    /// The grant ran out.
    Expired,
    /// The grant is good, but it does not cover what was asked for.
    ScopeDenied(Scope),
}

impl AuthError {
    pub fn status(&self) -> u16 {
        match self {
            AuthError::Missing | AuthError::Unknown | AuthError::Revoked | AuthError::Expired => 401,
            AuthError::ScopeDenied(_) => 403,
        }
    }

    /// The stable string the page switches on. It never contains the token,
    /// the device list, or any path.
    pub fn code(&self) -> &'static str {
        match self {
            AuthError::Missing => "auth_missing",
            AuthError::Unknown => "auth_unknown",
            AuthError::Revoked => "auth_revoked",
            AuthError::Expired => "auth_expired",
            AuthError::ScopeDenied(_) => "auth_scope_denied",
        }
    }

    /// Whether the page should ask the host for a fresh invitation.
    pub fn needs_pairing(&self) -> bool {
        matches!(self, AuthError::Missing | AuthError::Unknown | AuthError::Revoked | AuthError::Expired)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthContext {
    pub client_id: String,
    pub fingerprint: String,
    pub scopes: BTreeSet<Scope>,
}

impl AuthContext {
    pub fn allows(&self, scope: Scope) -> Result<(), AuthError> {
        if self.scopes.contains(&scope) {
            Ok(())
        } else {
            Err(AuthError::ScopeDenied(scope))
        }
    }
}

/// Reads the token out of an `Authorization: Bearer …` header. The scheme is
/// matched without regard to case, as HTTP requires.
pub fn bearer_token(header: Option<&str>) -> Option<&str> {
    let header = header?;
    let (scheme, token) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    (!token.is_empty()).then_some(token)
}

/// Compares two hex digests without an early exit, so a wrong token cannot be
/// narrowed down by timing the answer.
pub fn ct_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}
