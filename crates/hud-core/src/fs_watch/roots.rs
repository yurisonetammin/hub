//! Discovery of filesystem roots to watch, derived from the same locations the
//! agent scanners read (split from `fs_watch.rs` for file-size limits).
use crate::agents::types::ScanContext;
use std::path::PathBuf;

use super::dedup_roots;

pub fn watch_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    };

    // Claude Code config dirs (CLAUDE_CONFIG_DIR, ~/.claude, ~/.config/claude).
    // GLM Ark / MiniMax settings are read from the same `.claude` dirs.
    for (dir, _) in crate::agents::claude::discover_config_dirs(ctx) {
        push(dir);
    }

    // Codex rollout homes (CODEX_HOME / CODEX_HOMES / ~/.codex / codex-* siblings).
    for home in crate::agents::codex::providers::discover_codex_homes(ctx) {
        push(home);
    }

    // Gemini CLI + Antigravity transcripts (both live under `~/.gemini`).
    for root in crate::agents::antigravity::gemini_roots(ctx) {
        push(root);
    }

    // Cursor IDE globalStorage (holds state.vscdb) — narrow dirs, not the app root.
    if let Some(ref appdata) = ctx.appdata {
        push(appdata.join("Cursor").join("User").join("globalStorage"));
    }
    for home in &ctx.homes {
        push(home.join(".config").join("Cursor").join("User").join("globalStorage"));
        push(
            home.join("Library")
                .join("Application Support")
                .join("Cursor")
                .join("User")
                .join("globalStorage"),
        );
    }

    // WorkBuddy / CodeBuddy / CodeBuddy CN project roots.
    if let Some(dir) = std::env::var_os("CODEBUDDY_CONFIG_DIR").filter(|v| !v.is_empty()) {
        push(PathBuf::from(dir));
    }
    for home in &ctx.homes {
        for rel in [".workbuddy", ".workbuddy-ai", ".codebuddy", ".codebuddy-cn"] {
            push(home.join(rel));
        }
    }
    for base in [ctx.appdata.as_ref(), ctx.local_appdata.as_ref()].into_iter().flatten() {
        for name in ["WorkBuddy", "CodeBuddy", "CodeBuddy CN"] {
            push(base.join(name));
        }
        // HUD turn-log dirs for the Cursor client.
        push(base.join("agent-hud"));
    }
    if let Some(ref appdata) = ctx.appdata {
        push(appdata.join("app.agenthud.win"));
        push(appdata.join("app.agenthud.mac"));
    }
    for home in &ctx.homes {
        push(home.join(".local").join("share").join("app.agenthud.linux"));
    }

    // OpenCode family store folders under every data root the scanner walks.
    for root in opencode_data_roots(ctx) {
        for folder in ["opencode", "kilo", "mimocode", "TeleAgent"] {
            push(root.join(folder));
        }
    }

    // Eco agents: per-home config/data dirs (mirrors agents/eco/*).
    for home in &ctx.homes {
        for rel in [
            ".dsh",                   // DeepSeek CLI
            ".copilot",               // GitHub Copilot CLI
            ".config/github-copilot", // Copilot apps/hosts config
            ".cache/devin",           // Devin cache
            ".pi",                    // Pi agent sessions
            ".omp",                   // OpenCode Mirror Pi sessions
            ".factory",               // Droid sessions
            ".zcode",                 // ZCode CLI db + credentials
            ".hermes",                // Hermes state db
            ".kimi",                  // Kimi sessions
            ".kimi-code",             // Kimi Code sessions + credentials
            ".qwen",                  // Qwen Code projects
            ".minimax",               // MiniMax auth
            ".grok",                  // Grok sessions
            ".cline",                 // Cline sessions/tasks
            ".qoder",                 // Qoder projects
            ".qoder-cn",              // Qoder CN projects
            ".qoderwork",             // QoderWork projects
            ".openclaw",              // OpenClaw agents
            ".clawdbot",              // Clawdbot agents
        ] {
            push(home.join(rel));
        }
        push(home.join(".local").join("share").join("devin"));
        push(home.join(".local").join("share").join("goose"));
    }

    // Eco agents: env-provided roots.
    for var in [
        "QODER_CONFIG_DIR",
        "QODERCN_CONFIG_DIR",
        "CLINE_SESSION_DATA_DIR",
        "CLINE_DATA_DIR",
        "OPENCLAW_STATE_DIR",
        "AGENTHUD_DATA_DIR",
    ] {
        if let Some(value) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            push(PathBuf::from(value));
        }
    }

    // Eco agents: AppData roots.
    if let Some(ref appdata) = ctx.appdata {
        // Cline / Roo classic tasks live inside the editors' globalStorage dirs.
        for editor in [
            "Code",
            "Code - Insiders",
            "VSCodium",
            "Cursor",
            "Windsurf",
            "Positron",
            "Antigravity",
        ] {
            push(appdata.join(editor).join("User").join("globalStorage"));
        }
        // Qoder shared-client projects + per-channel auth dirs.
        push(appdata.join("Qoder"));
        push(appdata.join("com.qoder.app.stable"));
        push(appdata.join("com.qoder.cn.stable"));
        push(appdata.join("com.qoder.work.stable"));
        // Trae / TRAE CN workspaces + auth (only the `User` subtree matters).
        for dir in ["Trae", "TRAE", "TRAE SOLO", "Trae CN", "TRAE CN", "TRAE SOLO CN"] {
            push(appdata.join(dir).join("User"));
        }
        // Goose Windows data dir.
        push(appdata.join("Block").join("goose"));
    }
    if let Some(ref local) = ctx.local_appdata {
        push(local.join("agent-hud"));
    }

    dedup_roots(roots)
}

/// Mirrors `agents::opencode::data_roots`: every base dir whose `<store>/` children
/// may hold an OpenCode-family SQLite store.
pub(crate) fn opencode_data_roots(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    };
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        push(PathBuf::from(xdg));
    }
    for home in &ctx.homes {
        push(home.join(".local").join("share"));
    }
    if let Some(ref local) = ctx.local_appdata {
        push(local.clone());
    }
    if let Some(ref appdata) = ctx.appdata {
        push(appdata.clone());
    }
    roots
}
