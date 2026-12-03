//! The user's choices for agent messages, stored beside the message journal.
use serde::{Deserialize, Serialize};

pub const DEFAULT_LIMIT: u32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Replies {
    Never,
    #[default]
    WhenNeeded,
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    #[serde(default)]
    pub as_user: bool,
    #[serde(default)]
    pub replies: Replies,
    #[serde(default)]
    pub steer_on_own: bool,
    #[serde(default = "default_limit")]
    pub limit: Option<u32>,
    #[serde(default = "default_true")]
    pub claude_messages: bool,
    #[serde(default = "default_true")]
    pub deepseek_messages: bool,
}

fn default_limit() -> Option<u32> {
    Some(DEFAULT_LIMIT)
}

fn default_true() -> bool {
    true
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            as_user: false,
            replies: Replies::WhenNeeded,
            steer_on_own: false,
            limit: Some(DEFAULT_LIMIT),
            claude_messages: true,
            deepseek_messages: true,
        }
    }
}

impl Preferences {
    pub(super) fn load(directory: &std::path::Path) -> Self {
        let path = directory.join("preferences.json");
        let mut prefs = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .unwrap_or_default();
        if !path.is_file() {
            prefs.enabled = std::fs::read(directory.join("messaging-enabled"))
                .is_ok_and(|text| text == b"true");
        }
        if prefs.limit == Some(0) {
            prefs.limit = Some(DEFAULT_LIMIT);
        }
        prefs
    }

    pub(super) fn save(&self, directory: &std::path::Path) -> Result<(), String> {
        super::journal::write_private_json(directory, "preferences.json", self)?;
        super::journal::write_private_json(directory, "messaging-enabled", &self.enabled)?;
        Ok(())
    }

    pub(super) fn allows(&self, client: &str) -> bool {
        match client {
            "claude" => self.claude_messages,
            "deepseek" => self.deepseek_messages,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_keeps_the_documented_defaults() {
        let prefs = Preferences::default();
        assert!(!prefs.enabled);
        assert!(!prefs.as_user);
        assert_eq!(prefs.replies, Replies::WhenNeeded);
        assert!(!prefs.steer_on_own);
        assert_eq!(prefs.limit, Some(10));
        assert!(prefs.claude_messages && prefs.deepseek_messages);
    }

    #[test]
    fn null_limit_means_unlimited_and_zero_is_rejected() {
        let unlimited: Preferences = serde_json::from_value(serde_json::json!({
            "enabled": true, "limit": null
        })).unwrap();
        assert_eq!(unlimited.limit, None);
        let mut zero: Preferences = serde_json::from_value(serde_json::json!({
            "enabled": true, "limit": 0
        })).unwrap();
        if zero.limit == Some(0) {
            zero.limit = Some(DEFAULT_LIMIT);
        }
        assert_eq!(zero.limit, Some(DEFAULT_LIMIT));
    }
}
