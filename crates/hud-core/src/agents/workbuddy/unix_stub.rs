//! Non-Windows platform fallback for WorkBuddy / CodeBuddy local credential paths.
use crate::agents::types::ScanContext;
use std::path::{Path, PathBuf};

const AUTH_TAIL: &str = "CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info";

pub fn workbuddy_auth_candidates(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(AUTH_TAIL));
    }
    if let Some(ref home) = ctx.primary_home {
        out.push(home.join(".local/share").join(AUTH_TAIL));
        out.push(home.join(".config").join(AUTH_TAIL));
        out.push(home.join("Library/Application Support").join(AUTH_TAIL));
    }
    out
}

pub fn codebuddy_vscdb_candidates(ctx: &ScanContext, china: bool) -> Vec<PathBuf> {
    let app_dir = if china { "CodeBuddy CN" } else { "CodeBuddy" };
    let mut out = Vec::new();
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(app_dir).join("User/globalStorage/state.vscdb"));
    }
    if let Some(ref home) = ctx.primary_home {
        out.push(
            home.join(".config")
                .join(app_dir)
                .join("User/globalStorage/state.vscdb"),
        );
        out.push(
            home.join("Library/Application Support")
                .join(app_dir)
                .join("User/globalStorage/state.vscdb"),
        );
    }
    out
}

pub fn fetch_workbuddy_at_rest_secret(_ctx: &ScanContext) -> Result<String, String> {
    Err("WorkBuddy at-rest key extraction is not supported on this platform.".into())
}

pub fn unseal_safe_storage(_app_data: &Path, app: &str, _encrypted: &[u8]) -> Result<String, String> {
    Err(format!(
        "{app} encrypted sign-in cannot be unlocked on this platform yet."
    ))
}
