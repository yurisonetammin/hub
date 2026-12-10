use super::hook_path::{first_existing, preferred_install_path};
use super::*;
use crate::protocol::{
    AccountQuotaView, AgentKind, ApprovalDecision, HudConfig, QuotaStatus, SessionSource,
    SessionStatus, DEFAULT_PIPE_NAME,
};
use crate::HudStateManager;
use std::collections::HashMap;

fn account(agent: AgentKind, id: &str, label: &str) -> AccountQuotaView {
    AccountQuotaView {
        id: id.into(),
        agent,
        provider: "test".into(),
        account_label: Some(label.into()),
        plan: None,
        status: QuotaStatus::Ok,
        windows: Vec::new(),
        balance: None,
        balance_currency: None,
        note: None,
        updated_at_ms: 1,
        reset_credits: None,
    }
}

#[test]
fn old_config_keeps_defaults_and_client_prefs() {
    let config: HudConfig = serde_json::from_str("{}").expect("defaults");
    assert!(config.client_prefs.is_empty());
    assert_eq!(config.approval_timeout_secs, crate::protocol::DEFAULT_APPROVAL_TIMEOUT_SECS);
}

#[test]
fn codex_surfaces_do_not_share_a_switch() {
    let mut config = HudConfig::default();
    apply_pref(
        &mut config.client_prefs,
        "codex-desktop",
        &PrefPatch { enabled: Some(false), ..PrefPatch::default() },
    )
    .unwrap();
    assert!(!client_enabled(&config, "codex-desktop"));
    assert!(client_enabled(&config, "codex"));
    assert!(apply_pref(&mut config.client_prefs, "nope", &PrefPatch::default()).is_err());
}

#[test]
fn surface_identity_and_unknown_source_stay_on_the_primary_client() {
    assert_eq!(client_id(AgentKind::Codex, Some("Desktop")), "codex-desktop");
    assert_eq!(client_id(AgentKind::Codex, Some("IDE")), "codex");
    assert!(by_id("codex-ide").is_none());
    assert_eq!(client_id(AgentKind::Codex, None), "codex");
    assert_eq!(client_id(AgentKind::ClaudeCode, Some("cowork")), "claude-desktop");
    assert_eq!(client_id(AgentKind::Antigravity, Some("CLI · exec")), "antigravity-cli");
    assert_eq!(client_id(AgentKind::Kimi, Some("Desktop")), "kimi-desktop");
    assert_eq!(client_id(AgentKind::QoderWork, None), "qoder_work");
    assert!(by_id("qoder_work").is_some_and(|client| {
        client.flags & super::catalog::F_LEGACY != 0
            && client.label == by_id("qwen_work").unwrap().label
    }));
}

#[test]
fn empty_config_dir_counts_as_installed_without_sessions() {
    let facts = HostFacts {
        probed: true,
        config_dirs: vec!["codex".into()],
        ..HostFacts::default()
    };
    let client = by_id("codex").unwrap();
    let presence = presence_for(&client, &facts, &[]);
    assert_eq!(presence.state, "installed");
    assert!(presence.evidence.contains(&"config"));
    assert!(!presence.evidence.contains(&"sessions"));
}

#[test]
fn qwen_work_does_not_claim_the_consumer_desktop() {
    let facts = HostFacts {
        probed: true,
        apps: vec!["千问".into()],
        ..HostFacts::default()
    };
    let work = presence_for(&by_id("qwen_work").unwrap(), &facts, &[]);
    let desktop = presence_for(&by_id("qwen_desktop").unwrap(), &facts, &[]);
    assert_eq!(work.state, "not_installed");
    assert_eq!(desktop.state, "installed");
}

#[test]
fn account_label_does_not_prove_shared_entitlement() {
    let plan = account(AgentKind::Glm, "glm:1", "Pro");
    let second_plan = account(AgentKind::Glm, "glm:2", "Pro");
    let desktop = account(AgentKind::ZCode, "zcode:1", "Pro");
    assert!(!super::merge::same_entitlement(&plan, &second_plan));
    assert!(!super::merge::same_entitlement(&plan, &desktop));
    assert!(super::merge::same_entitlement(&plan, &plan));
}

#[tokio::test]
async fn antigravity_approval_returns_to_client_even_with_global_allow() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    manager.add_global_allow_tool("read_file");
    let reply = manager.submit_approval(
        AgentKind::Antigravity,
        "agy".into(),
        None,
        None,
        None,
        "read_file".into(),
        "Read fixture".into(),
        serde_json::json!({}),
        None,
        SessionSource::Hook,
    );
    assert_eq!(reply.await.unwrap(), crate::protocol::ApprovalDecision::Fallback);
    assert!(manager.snapshot().approvals.is_empty());
}

#[tokio::test]
async fn disabling_cli_keeps_desktop_approval_visible() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    manager.update_config(|config| {
        config.client_prefs.entry("codex".into()).or_default().enabled = false;
    });
    let _reply = manager.submit_native_approval(
        "desktop-approval".into(),
        "desktop-session".into(),
        None,
        None,
        "Read".into(),
        "Read fixture".into(),
        serde_json::json!({}),
        crate::protocol::ApprovalInteraction::Tool,
        false,
    );
    assert!(manager.snapshot().approvals.iter().any(|request| request.id == "desktop-approval"));
}

#[test]
fn codex_pages_reference_the_same_account() {
    let accounts = vec![account(AgentKind::Codex, "codex:acct", "ada@example.com")];
    let input = CardInput {
        config: &HudConfig::default(),
        accounts: &accounts,
        sessions: &[],
        facts: &HostFacts { probed: true, ..HostFacts::default() },
        logs: &HashMap::new(),
        now_ms: 10,
        manus_ready: false,
        cached: false,
    };
    let built = build_cards(&input);
    let cli = built.iter().find(|card| card.id == "codex").unwrap();
    let desktop = built.iter().find(|card| card.id == "codex-desktop").unwrap();
    assert_eq!(cli.account_ids, desktop.account_ids);
    assert!(cli.merged && desktop.merge_peers.iter().any(|id| id == "codex"));
}

#[test]
fn disabling_codex_cli_hides_only_that_client() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    manager.handle_lifecycle_event(
        AgentKind::Codex,
        "s1".into(),
        "session",
        None,
        None,
        None,
        None,
        None,
        Some(SessionStatus::Running),
        SessionSource::LogWatcher,
    );
    manager.update_config(|config| {
        apply_pref(
            &mut config.client_prefs,
            "codex-desktop",
            &PrefPatch { enabled: Some(false), ..PrefPatch::default() },
        )
        .unwrap();
    });
    assert!(manager.snapshot().sessions.iter().any(|session| session.id == "s1"));
    manager.update_config(|config| {
        apply_pref(
            &mut config.client_prefs,
            "codex",
            &PrefPatch { enabled: Some(false), ..PrefPatch::default() },
        )
        .unwrap();
    });
    assert!(manager.snapshot().sessions.iter().all(|session| session.id != "s1"));
}

#[test]
fn command_code_dedupes_and_keeps_missing_tokens() {
    let text = "{\"id\":\"a\",\"status\":\"done\",\"usage\":{\"input\":3,\"output\":1}}\n{\"id\":\"a\",\"status\":\"done\"}\n{\"id\":\"b\",\"status\":\"done\",\"parent_id\":\"a\"}\n";
    let rollup = parse_command_code(text);
    assert!(rollup.verified);
    assert_eq!(rollup.sessions, 1);
    assert_eq!(rollup.missing_tokens, 0);
}

#[test]
fn prime_a2a_sessions_are_separate() {
    let text = "{\"id\":\"cli\",\"state\":\"running\"}\n{\"id\":\"remote\",\"state\":\"running\",\"manager\":\"a2a\"}\n";
    let rollup = parse_prime_transcripts(text);
    assert_eq!(rollup.sessions, 1);
    assert_eq!(rollup.a2a, 1);
    assert_eq!(rollup.missing_tokens, 1);
}

#[test]
fn manus_tasks_need_ids() {
    assert_eq!(parse_manus_tasks(r#"{"tasks":[{"id":"t1","status":"running"}]}"#), vec!["t1".to_string()]);
}

#[test]
fn timeout_choice_is_capped_for_the_hook() {
    assert_eq!(snap_choice(600), 600);
    assert_eq!(snap_choice(90), 60);
    assert_eq!(effective_timeout(600), HOOK_CAP_SECS);
    assert_eq!(configured_timeout_secs(r#"{"approval_timeout_secs":180}"#), Some(180));
}

#[test]
fn hook_path_prefers_the_first_file_that_exists() {
    let dir = tempfile::tempdir().unwrap();
    let hook = dir.path().join("agent-hud-hook.exe");
    std::fs::write(&hook, b"hook").unwrap();
    let found = first_existing(&[dir.path().join("missing.exe"), hook.clone()]);
    assert_eq!(found.unwrap(), hook);
    assert_eq!(
        preferred_install_path(dir.path()),
        dir.path().join("agent-hud-hook.exe")
    );
}

#[test]
fn late_approval_is_ignored() {
    let manager = HudStateManager::new(None, None, DEFAULT_PIPE_NAME);
    let _rx = manager.submit_approval(
        AgentKind::Codex,
        "sess".into(),
        None,
        None,
        None,
        "Bash".into(),
        "echo hi".into(),
        serde_json::json!({}),
        Some(30),
        SessionSource::Hook,
    );
    let id = manager.snapshot().approvals[0].id.clone();
    assert!(manager.resolve_approval(&id, ApprovalDecision::Deny { reason: None }));
    assert!(!manager.resolve_approval(&id, ApprovalDecision::AllowOnce));
}

#[test]
fn refresh_gate_reuses_an_inflight_vendor() {
    assert!(refresh_begin("openai"));
    assert!(!refresh_begin("openai"));
    refresh_finish("openai");
    assert!(refresh_begin("openai"));
    refresh_finish("openai");
}

#[test]
fn lan_invite_is_single_use_and_revoke_blocks_snapshot_auth() {
    let mut hub = crate::lan::Hub::default();
    let invite = hub.invite(1_000, "once", "abc123");
    assert!(hub.pair("once", "", 1_100, "device").is_err());
    let paired = hub.pair(&invite.token, "phone", 1_100, "device-token").unwrap();
    assert!(hub.authorize(&paired.client_token));
    assert!(hub.pair(&invite.token, "phone-2", 1_200, "other").is_err());
    hub.publish("quota", "{}");
    hub.publish("session", "{}");
    assert_eq!(hub.changes_since(1).len(), 1);
    let restored = crate::lan::Hub::restore(hub.state().clone());
    assert!(restored.authorize(&paired.client_token));
    let mut revoked = restored;
    revoked.revoke_all();
    assert!(!revoked.authorize(&paired.client_token));
}

#[test]
fn new_products_and_qoder_history_id_still_parse() {
    assert_eq!(AgentKind::from_str_id("qoder_work"), Some(AgentKind::QoderWork));
    assert_eq!(AgentKind::from_str_id("kimi_work"), Some(AgentKind::KimiWork));
    assert_eq!(AgentKind::from_str_id("qwen_work"), Some(AgentKind::QwenWork));
    assert_eq!(AgentKind::from_str_id("doubao_desktop"), Some(AgentKind::DoubaoDesktop));
    assert!(by_id("qoder_work").is_some());
    assert!(by_id("command_code").is_some());
    assert!(by_id("gemini_desktop").is_some());
}

trait ParseKind {
    fn from_str_id(raw: &str) -> Option<AgentKind>;
}
impl ParseKind for AgentKind {
    fn from_str_id(raw: &str) -> Option<AgentKind> {
        crate::agents::registry::parse_kind(raw)
    }
}
