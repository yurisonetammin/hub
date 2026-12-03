//! Startup `TrackerState.session_meta` sync and non-blocking on-disk conversation
//! title/cwd backfill for historical sessions in `usage_bucket`.
use super::title_backfill_eco as eco;
use super::title_backfill_extractors as ext;
use super::{build_scan_context, WslHomesProbeFn};
use crate::agents::title_clean::sanitize_title;
use crate::agents::types::{ScanContext, SessionMeta, TrackerState};
use crate::ledger::store::session_meta::SessionMetaWrite;
use crate::protocol::AgentKind;
use crate::state::HudStateManager;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const BACKFILL_DAYS: i64 = 90;
const BACKFILL_LIMIT: usize = 500;

/// Syncs cached `TrackerState.session_meta` (`title`, `cwd`, `client_surface`)
/// restored from checkpoint blob into SQLite `session_mapping` on startup.
pub(super) fn sync_tracker_meta_to_ledger(state: &HudStateManager, tracker: &TrackerState) -> usize {
    if tracker.session_meta.is_empty() {
        return 0;
    }
    let known = state.ledger_known_session_agents(BACKFILL_DAYS);
    let rows = build_tracker_meta_writes(&tracker.session_meta, &known);
    state.apply_session_meta_batch(&rows)
}

pub(crate) fn build_tracker_meta_writes(
    session_meta: &HashMap<String, SessionMeta>,
    known: &HashMap<String, Vec<AgentKind>>,
) -> Vec<SessionMetaWrite> {
    let mut writes = Vec::new();
    for (raw_key, meta) in session_meta {
        let title = meta.title.as_deref().and_then(|t| sanitize_title(t, 80));
        let cwd = meta
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let surface = meta
            .client_surface
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if title.is_none() && cwd.is_none() && surface.is_none() {
            continue;
        }
        let project = cwd.as_deref().and_then(project_basename);
        let targets = resolve_meta_targets(raw_key, known);
        for (agent, session_id) in targets {
            writes.push(SessionMetaWrite {
                agent,
                session_id,
                project: project.clone(),
                cwd: cwd.clone(),
                title: title.clone(),
                client_surface: surface.clone(),
            });
        }
    }
    writes
}

/// Resolves a `TrackerState.session_meta` key into `(AgentKind, usage_bucket_session_id)` pairs.
fn resolve_meta_targets(
    key: &str,
    known: &HashMap<String, Vec<AgentKind>>,
) -> Vec<(AgentKind, String)> {
    // Keys whose scanner prefixes `session_meta` differently from `usage_bucket.session_id`.
    if let Some(sid) = key.strip_prefix("antigravity:") {
        return vec![(AgentKind::Antigravity, sid.to_owned())];
    }
    if let Some(sid) = key.strip_prefix("deepseek:") {
        return vec![(AgentKind::DeepSeek, sid.to_owned())];
    }
    if let Some(sid) = key.strip_prefix("qwen:") {
        let mut out = vec![(AgentKind::Qwen, sid.to_owned())];
        if known.contains_key(key) {
            out.push((AgentKind::Qwen, key.to_owned()));
        }
        return out;
    }
    // Keys whose prefix IS part of `usage_bucket.session_id`.
    for (prefix, kind) in [
        ("workbuddy:", AgentKind::WorkBuddy),
        ("codebuddy:", AgentKind::CodeBuddy),
        ("codebuddy_cn:", AgentKind::CodeBuddyCn),
        ("cursor:", AgentKind::Cursor),
        ("opencode:", AgentKind::OpenCode),
        ("kilo:", AgentKind::Kilo),
        ("mimocode:", AgentKind::MimoCode),
        ("teleagent:", AgentKind::TeleAgent),
        ("gemini:", AgentKind::GeminiCli),
        ("pi:", AgentKind::Pi),
        ("oh_my_pi:", AgentKind::OhMyPi),
        ("openclaw:", AgentKind::OpenClaw),
        ("copilot:", AgentKind::Copilot),
        ("grok:", AgentKind::GrokCli),
        ("kimi:", AgentKind::Kimi),
        ("qoder:", AgentKind::Qoder),
        ("qoder_cn:", AgentKind::QoderCn),
        ("qoder_work:", AgentKind::QoderWork),
    ] {
        if key.starts_with(prefix) {
            return vec![(kind, key.to_owned())];
        }
    }
    // Bare session IDs (Codex, ClaudeCode, ZCode, etc.): attribute using known ledger agents.
    if let Some(agents) = known.get(key) {
        return agents.iter().map(|&a| (a, key.to_owned())).collect();
    }
    Vec::new()
}

/// Spawns a single lightweight background task to backfill missing titles/cwds from
/// on-disk transcripts and databases for sessions present in `usage_bucket` (last 90d).
pub(super) fn spawn_title_backfill(state: HudStateManager, wsl_homes_probe: WslHomesProbeFn) {
    tokio::spawn(async move {
        let missing = state.ledger_sessions_missing_meta(BACKFILL_DAYS, BACKFILL_LIMIT);
        if missing.is_empty() {
            return;
        }
        let extra_homes = if state.config().wsl_scan_enabled {
            wsl_homes_probe()
        } else {
            Vec::new()
        };
        let ctx = build_scan_context(extra_homes);
        let recovered = tokio::task::spawn_blocking(move || collect_backfill_writes(&ctx, &missing))
            .await
            .unwrap_or_default();
        if !recovered.is_empty() {
            let written = state.apply_session_meta_batch(&recovered);
            tracing::info!(
                recovered = recovered.len(),
                written,
                "backfilled missing conversation titles from on-disk transcripts"
            );
        }
    });
}

/// Runs targeted on-disk title/cwd extractors only for `(agent, session_id)` pairs
/// that currently lack metadata in SQLite.
pub(crate) fn collect_backfill_writes(
    ctx: &ScanContext,
    missing: &[(AgentKind, String)],
) -> Vec<SessionMetaWrite> {
    let mut by_agent: HashMap<AgentKind, HashSet<String>> = HashMap::new();
    for (agent, sid) in missing {
        by_agent.entry(*agent).or_default().insert(sid.clone());
    }
    let mut out = Vec::new();
    for (agent, wanted) in &by_agent {
        match agent {
            AgentKind::Antigravity => ext::backfill_antigravity(ctx, wanted, &mut out),
            AgentKind::Codex => ext::backfill_codex(ctx, wanted, &mut out),
            AgentKind::ClaudeCode => ext::backfill_claude(ctx, wanted, &mut out),
            AgentKind::Cursor => ext::backfill_cursor(ctx, wanted, &mut out),
            AgentKind::WorkBuddy | AgentKind::CodeBuddy | AgentKind::CodeBuddyCn => {
                ext::backfill_workbuddy(ctx, *agent, wanted, &mut out);
            }
            AgentKind::OpenCode | AgentKind::Kilo | AgentKind::MimoCode | AgentKind::TeleAgent => {
                eco::backfill_opencode(ctx, *agent, wanted, &mut out);
            }
            AgentKind::GeminiCli => eco::backfill_gemini_cli(ctx, wanted, &mut out),
            AgentKind::DeepSeek => eco::backfill_deepseek(ctx, wanted, &mut out),
            AgentKind::Pi | AgentKind::OhMyPi => eco::backfill_pi(ctx, *agent, wanted, &mut out),
            AgentKind::ZCode => eco::backfill_zcode(ctx, wanted, &mut out),
            AgentKind::GrokCli => eco::backfill_grok_cli(ctx, wanted, &mut out),
            AgentKind::Copilot => eco::backfill_copilot(ctx, wanted, &mut out),
            _ => {}
        }
    }
    out
}

pub(super) fn project_basename(cwd: &str) -> Option<String> {
    let clean = cwd.trim().trim_end_matches(['\\', '/']);
    Path::new(clean)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::DEFAULT_PIPE_NAME;
    use chrono::Utc;
    use serde_json::json;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn startup_tracker_meta_sync_writes_prefixed_and_bare_sessions() {
        let mgr = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
        let now = Utc::now().timestamp_millis();
        mgr.record_usage(
            "k-codex".into(), now, AgentKind::Codex, "cx-1".into(), "demo".into(),
            "gpt-5.4".into(), 1_000, 100, 0, 0,
        );
        mgr.record_usage(
            "k-agy".into(), now, AgentKind::Antigravity, "ag-1".into(), "demo".into(),
            "gemini-2.5-pro".into(), 1_000, 100, 0, 0,
        );

        let mut tracker = TrackerState::default();
        tracker.session_meta.insert(
            "cx-1".into(),
            SessionMeta {
                title: Some("Refactor quota window metrics".into()),
                cwd: Some(r"E:\work\agent-hud".into()),
                client_surface: Some("CLI".into()),
                ..Default::default()
            },
        );
        tracker.session_meta.insert(
            "antigravity:ag-1".into(),
            SessionMeta {
                title: Some("<USER_REQUEST>Build reset credits row</USER_REQUEST>".into()),
                cwd: Some(r"E:\work\agent-hud".into()),
                client_surface: Some("Desktop".into()),
                ..Default::default()
            },
        );

        let synced = sync_tracker_meta_to_ledger(&mgr, &tracker);
        assert_eq!(synced, 2);
        let refs = mgr.ledger_session_refs(20);
        let cx = refs.iter().find(|r| r.session_id == "cx-1").unwrap();
        assert_eq!(cx.title.as_deref(), Some("Refactor quota window metrics"));
        assert_eq!(cx.cwd.as_deref(), Some(r"E:\work\agent-hud"));
        let ag = refs.iter().find(|r| r.session_id == "ag-1").unwrap();
        assert_eq!(ag.title.as_deref(), Some("Build reset credits row"));
    }

    #[test]
    fn on_disk_backfill_recovers_antigravity_claude_and_codex_titles() {
        let dir = TempDir::new().unwrap();
        let home = dir.path().to_path_buf();

        // 1. Antigravity transcript
        let ag_log = home
            .join(".gemini/antigravity/brain/conv-ag-1/.system_generated/logs/transcript.jsonl");
        fs::create_dir_all(ag_log.parent().unwrap()).unwrap();
        fs::write(
            &ag_log,
            format!(
                "{}\n",
                json!({
                    "type": "USER_INPUT",
                    "source": "USER",
                    "cwd": "E:/repo/hud",
                    "content": "<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA><USER_REQUEST>Audit session titles across all agents</USER_REQUEST>"
                })
            ),
        )
        .unwrap();

        // 2. Claude Code transcript with custom-title + noisy prompt
        let claude_log = home.join(".claude/projects/demo/cl-sess-1.jsonl");
        fs::create_dir_all(claude_log.parent().unwrap()).unwrap();
        fs::write(
            &claude_log,
            format!(
                "{}\n{}\n",
                json!({"type": "user", "cwd": "E:/repo/hud", "entrypoint": "claude-vscode", "message": {"role": "user", "content": "<ide_opened_file>foo</ide_opened_file>\nFallback prompt"}}),
                json!({"type": "custom-title", "customTitle": "Custom Claude Conversation"})
            ),
        )
        .unwrap();

        // 3. Codex rollout
        let codex_log = home.join(".codex/sessions/2026/12/01/rollout-2026-12-01-cx-sess-1.jsonl");
        fs::create_dir_all(codex_log.parent().unwrap()).unwrap();
        fs::write(
            &codex_log,
            format!(
                "{}\n{}\n",
                json!({"type": "session_meta", "payload": {"id": "cx-sess-1", "cwd": "E:/repo/hud", "source": "cli"}}),
                json!({"type": "event_msg", "payload": {"type": "user_message", "message": "Implement 5-button quota metrics"}})
            ),
        )
        .unwrap();

        let ctx = ScanContext {
            homes: vec![home.clone()],
            primary_home: Some(home),
            appdata: None,
            local_appdata: None,
            now_ms: Utc::now().timestamp_millis(),
            web_sessions: Default::default(),
        };
        let missing = vec![
            (AgentKind::Antigravity, "conv-ag-1".into()),
            (AgentKind::ClaudeCode, "cl-sess-1".into()),
            (AgentKind::Codex, "cx-sess-1".into()),
        ];
        let recovered = collect_backfill_writes(&ctx, &missing);
        assert_eq!(recovered.len(), 3);
        let by_id: HashMap<_, _> = recovered.into_iter().map(|w| (w.session_id.clone(), w)).collect();
        assert_eq!(
            by_id["conv-ag-1"].title.as_deref(),
            Some("Audit session titles across all agents")
        );
        assert_eq!(
            by_id["cl-sess-1"].title.as_deref(),
            Some("Custom Claude Conversation")
        );
        assert_eq!(by_id["cl-sess-1"].client_surface.as_deref(), Some("IDE"));
        assert_eq!(
            by_id["cx-sess-1"].title.as_deref(),
            Some("Implement 5-button quota metrics")
        );
    }
}
