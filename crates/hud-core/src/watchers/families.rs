//! Scanner-family root discovery used to gate scan passes on pending change
//! paths (split from `watchers.rs` for file-size limits).
use super::fs_watch;
use crate::agents;
use crate::agents::types::ScanContext;
use std::collections::HashSet;
use std::path::PathBuf;

/// Scanner families with the top-level dirs they read. `eco` is intentionally
/// absent (always scanned).
pub(super) fn scanner_families(ctx: &ScanContext) -> Vec<(&'static str, Vec<PathBuf>)> {
    vec![
        (
            "claude",
            agents::claude::discover_config_dirs(ctx)
                .into_iter()
                .map(|(dir, _)| dir)
                .collect(),
        ),
        ("codex", agents::codex::providers::discover_codex_homes(ctx)),
        // Antigravity and Gemini CLI share the ~/.gemini* surfaces.
        ("gemini", agents::antigravity::gemini_roots(ctx)),
        ("cursor", cursor_family_roots(ctx)),
        ("workbuddy", workbuddy_family_roots(ctx)),
        ("opencode", fs_watch::opencode_data_roots(ctx)),
    ]
}

pub(super) fn family_affected(
    family: &str,
    changed: &HashSet<PathBuf>,
    families: &[(&'static str, Vec<PathBuf>)],
) -> bool {
    let Some((_, roots)) = families.iter().find(|(name, _)| *name == family) else {
        return true;
    };
    roots.iter().any(|root| {
        changed
            .iter()
            .any(|path| path.starts_with(root) || root.starts_with(path))
    })
}

fn cursor_family_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for home in &ctx.homes {
        roots.push(home.join(".cursor"));
        roots.push(home.join(".config").join("Cursor"));
        roots.push(home.join("Library").join("Application Support").join("Cursor"));
    }
    if let Some(ref appdata) = ctx.appdata {
        roots.push(appdata.join("Cursor"));
    }
    roots
}

fn workbuddy_family_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    ctx.homes
        .iter()
        .flat_map(|home| {
            [".workbuddy", ".workbuddy-ai", ".codebuddy", ".codebuddy-cn"]
                .iter()
                .map(|rel| home.join(rel))
                .collect::<Vec<_>>()
        })
        .collect()
}
