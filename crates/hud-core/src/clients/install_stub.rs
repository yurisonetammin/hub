//! Non-Windows stand-in: no install folders, no Store, no extensions; the
//! `PATH` lookup and `--version` run the same way without console flags.
use super::catalog::ClientDef;
use super::installation::{version_in, Scan};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const VERSION_WAIT: Duration = Duration::from_secs(4);

pub fn scan_client(_client: &ClientDef) -> Scan {
    Scan::default()
}

/// Nothing to wait for off Windows: the same answer, at once.
pub fn scan_client_cached(client: &ClientDef) -> Scan {
    scan_client(client)
}

pub fn scan_client_sync(_client: &ClientDef) -> Scan {
    Scan::default()
}

pub fn forget_client(_id: &str) {}

pub fn probe_version(path: &Path) -> Option<String> {
    let mut child = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut printed = Vec::new();
    child.stdout.take()?.take(4096).read_to_end(&mut printed).ok()?;
    version_in(&String::from_utf8_lossy(&printed))
}
