//! What `agy --version` says, read with a hidden console and a bounded wait.
use super::super::super::os_probe;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `agy --version` has to answer.
const VERSION_BUDGET: Duration = Duration::from_secs(5);

/// None where it cannot be started, answers nothing, or names no version.
pub fn read_version(path: &Path) -> Option<String> {
    let mut process = Command::new(path);
    process
        .arg("--version")
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    os_probe::configure_hidden_command(&mut process);
    let mut child = process.spawn().ok()?;
    let deadline = Instant::now() + VERSION_BUDGET;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    version_in(&String::from_utf8_lossy(&output.stdout))
}

/// The first dotted number in `text`, as a version.
pub fn version_in(text: &str) -> Option<String> {
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < bytes.len() {
        if bytes[at].is_ascii_digit() {
            let mut end = at;
            let mut dots = 0;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                dots += usize::from(bytes[end] == b'.');
                end += 1;
            }
            if dots >= 2 {
                return Some(text[at..end].trim_end_matches('.').to_owned());
            }
            at = end;
        } else {
            at += 1;
        }
    }
    None
}
