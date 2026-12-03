//! Windows-specific helpers for WorkBuddy / CodeBuddy credential decryption:
//! - Locates WorkBuddy's installed Electron binary and queries its in-memory
//!   storage key via `ELECTRON_RUN_AS_NODE=1` (read-only, no window, 5s timeout).
//! - Delegates Electron `safeStorage` DPAPI unsealing to `agents::crypto`.
use super::crypto::NODE_KEY_SCRIPT;
use crate::agents::crypto::{
    find_installed_exe, find_running_exe, find_shortcut_exe,
    unseal_safe_storage as shared_unseal_safe_storage,
};
use crate::agents::types::ScanContext;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AUTH_TAIL: &str = "CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info";

pub fn workbuddy_auth_candidates(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(ref local) = ctx.local_appdata {
        out.push(local.join(AUTH_TAIL));
    } else if let Some(ref home) = ctx.primary_home {
        out.push(home.join("AppData/Local").join(AUTH_TAIL));
    }
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(AUTH_TAIL));
    }
    out
}

pub fn codebuddy_vscdb_candidates(ctx: &ScanContext, china: bool) -> Vec<PathBuf> {
    let app_dir = if china { "CodeBuddy CN" } else { "CodeBuddy" };
    let mut out = Vec::new();
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(app_dir).join("User/globalStorage/state.vscdb"));
    } else if let Some(ref home) = ctx.primary_home {
        out.push(
            home.join("AppData/Roaming")
                .join(app_dir)
                .join("User/globalStorage/state.vscdb"),
        );
    }
    out
}

pub fn find_workbuddy_exe(ctx: &ScanContext) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(explicit) = std::env::var_os("WORKBUDDY_EXE") {
        candidates.push(PathBuf::from(explicit));
    }
    if let Some(ref local) = ctx.local_appdata {
        candidates.push(local.join("Programs/WorkBuddy/WorkBuddy.exe"));
    } else if let Some(ref home) = ctx.primary_home {
        candidates.push(home.join("AppData/Local/Programs/WorkBuddy/WorkBuddy.exe"));
    }
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let pf86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    candidates.push(pf.join("WorkBuddy/WorkBuddy.exe"));
    candidates.push(pf86.join("WorkBuddy/WorkBuddy.exe"));
    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Some(found);
    }
    find_running_exe("WorkBuddy.exe")
        .or_else(|| find_installed_exe("WorkBuddy", "WorkBuddy.exe"))
        .or_else(|| find_shortcut_exe("WorkBuddy.exe"))
}

pub fn fetch_workbuddy_at_rest_secret(ctx: &ScanContext) -> Result<String, String> {
    let exe = find_workbuddy_exe(ctx).ok_or_else(|| {
        "WorkBuddy encrypted its local sign-in, and WorkBuddy.exe could not be found to unlock it."
            .to_string()
    })?;
    let mut child = Command::new(&exe)
        .args(["-e", NODE_KEY_SCRIPT])
        .env("ELECTRON_RUN_AS_NODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not launch WorkBuddy in Node mode: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("WorkBuddy did not return its local storage key in time.".into());
            }
        }
    }

    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let Some(secret) = val["atRestSecretKey"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(secret.to_owned());
            }
        }
    }
    Err("WorkBuddy did not return a valid storage key payload.".into())
}

pub fn unseal_safe_storage(app_data: &Path, app: &str, encrypted: &[u8]) -> Result<String, String> {
    shared_unseal_safe_storage(app_data, app, encrypted)
}
