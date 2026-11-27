#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Tauri embeds the Windows Common Controls v6 manifest in the executable.
// Use that target for host unit tests so Win32 imports resolve during startup.
#[cfg(test)]
include!("lib.rs");

#[cfg(not(test))]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        agent_hud_lib::mcp::run_relay();
        return;
    }
    agent_hud_lib::run();
}
