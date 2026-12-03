use serde::Deserialize;

pub const CHOICES_SECS: [u64; 6] = [60, 180, 300, 600, 1800, 3600];
pub const HOOK_CAP_SECS: u64 = 60;

pub fn snap_choice(secs: u64) -> u64 {
    CHOICES_SECS
        .into_iter()
        .min_by_key(|choice| choice.abs_diff(secs))
        .unwrap_or(CHOICES_SECS[0])
}

pub fn effective_timeout(secs: u64) -> u64 {
    secs.clamp(5, HOOK_CAP_SECS)
}

pub fn configured_timeout_secs(config_json: &str) -> Option<u64> {
    #[derive(Deserialize)]
    struct TimeoutOnly {
        #[serde(default)]
        approval_timeout_secs: Option<u64>,
    }
    serde_json::from_str::<TimeoutOnly>(config_json)
        .ok()
        .and_then(|parsed| parsed.approval_timeout_secs)
}
