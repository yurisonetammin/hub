//! Non-Windows fallback stub for Antigravity process and port discovery.
use std::process::Command;

#[derive(Debug, Clone)]
pub(crate) struct ProcessInfo {
    pub pid: u32,
    pub executable: String,
    pub command: String,
}

pub(crate) fn configure_hidden_command(_cmd: &mut Command) {}

pub(crate) fn discover_processes() -> Vec<ProcessInfo> {
    Vec::new()
}

pub(crate) fn listening_ports(_pid: u32) -> Vec<u16> {
    Vec::new()
}
