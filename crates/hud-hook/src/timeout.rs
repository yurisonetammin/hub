use hud_core::clients::{configured_timeout_secs, effective_timeout};
use hud_platform_win::ipc::default_data_dir;

pub fn resolve(explicit: bool, cli_value: u64) -> u64 {
    let chosen = if explicit { cli_value } else { saved().unwrap_or(cli_value) };
    effective_timeout(chosen)
}

fn saved() -> Option<u64> {
    let raw = std::fs::read_to_string(default_data_dir().join("config.json")).ok()?;
    configured_timeout_secs(&raw)
}
