//! The component states, against temporary folders and injected evidence.
use super::state;
use super::*;
use serde_json::{json, Value};
use std::fs;

fn places(root: &crate::test_support::TempDir) -> Places {
    let places = Places {
        home: root.path().join("home"),
        app_data: root.path().join("app"),
        local_app_data: root.path().join("local"),
        exe: root.path().join("hud").join("agent.exe"),
        data: root.path().join("data").join("mcp"),
        use_env: false,
    };
    fs::create_dir_all(places.exe.parent().unwrap()).unwrap();
    fs::write(&places.exe, b"mz fake exe").unwrap();
    places
}

fn client(id: &str) -> Client {
    *CLIENTS.iter().find(|client| client.id == id).unwrap()
}

fn tools_of(places: &Places, id: &str, codex: &state::CodexEvidence) -> Value {
    state::tools(&client(id), places, codex, &state::added_clients(places))
}

#[test]
fn a_fresh_install_reads_as_configured_until_a_session_connects() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "cursor", true).unwrap();
    apply(&places, "codex", true).unwrap();
    let tools = tools_of(&places, "cursor", &state::CodexEvidence::default());
    assert_eq!(tools["state"], json!("configured"));
    assert!(tools["reason"].as_str().unwrap().contains("Waiting for a Cursor session"), "{tools}");
    assert_eq!(tools["actions"], json!([]));
    assert_eq!(tools["evidence"]["commandCurrent"], json!(true));
    assert_eq!(tools_of(&places, "codex", &state::CodexEvidence::default())["state"], json!("configured"));
}

#[test]
fn codex_cut_is_diagnosed_and_clears_when_a_session_reconnects() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "codex", true).unwrap();
    let cut = state::CodexEvidence { codex_running: true, hud_tools_running: false };
    let tools = tools_of(&places, "codex", &cut);
    assert_eq!(tools["state"], json!("cut"));
    let note = tools["reason"].as_str().unwrap();
    assert!(note.contains("start a new Codex session") || note.contains("restart Codex"), "{note}");
    assert_eq!(state::messages(&client("codex"), &places, &cut, None, "configured")["state"], json!("cut"));
    // A new session connected: the relay is seen again.
    let live = state::CodexEvidence { codex_running: true, hud_tools_running: true };
    assert_eq!(tools_of(&places, "codex", &live)["state"], json!("connected"));
    assert_eq!(state::messages(&client("codex"), &places, &live, None, "configured")["state"], json!("connected"));
    // Without Codex running there is no cut, only waiting.
    assert_eq!(tools_of(&places, "codex", &state::CodexEvidence::default())["state"], json!("configured"));
    // Codex runs but its tools were never configured: nothing to reconnect.
    apply(&places, "codex", false).unwrap();
    assert_eq!(tools_of(&places, "codex", &cut)["state"], json!("not_installed"));
    assert_eq!(state::messages(&client("codex"), &places, &cut, None, "not_installed")["state"], json!("not_installed"));
}

#[test]
fn tools_and_messaging_are_two_separate_capabilities() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "cursor", true).unwrap();
    let evidence = state::CodexEvidence::default();
    assert_eq!(tools_of(&places, "cursor", &evidence)["state"], json!("configured"));
    // The completion hook is separate evidence: unknown, absent, present.
    assert_eq!(state::messages(&client("cursor"), &places, &evidence, None, "configured")["state"], json!("unknown"));
    assert_eq!(state::messages(&client("cursor"), &places, &evidence, Some(false), "configured")["state"], json!("not_installed"));
    assert_eq!(state::messages(&client("cursor"), &places, &evidence, Some(true), "configured")["state"], json!("configured"));
    // Claude's tools entry and its plugin check in separately.
    apply(&places, "claude", true).unwrap();
    crate::mcp::clients::claude::prepare_plugin(&places.data).unwrap();
    assert_eq!(tools_of(&places, "claude", &evidence)["state"], json!("configured"));
    assert_eq!(state::claude_messages(&places)["state"], json!("configured"));
    let now = chrono::Utc::now().timestamp_millis();
    let sessions = places.data.join("claude-channel").join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    fs::write(sessions.join("session-1.json"), json!({"channelVersion": 1, "at": now}).to_string()).unwrap();
    assert_eq!(state::claude_messages(&places)["state"], json!("connected"));
    assert_eq!(state::claude_messages(&places)["evidence"]["sessions"], json!(["session-1"]));
    // The tools capability did not move with the plugin's check-in.
    assert_eq!(tools_of(&places, "claude", &evidence)["state"], json!("configured"));
}

#[test]
fn the_claude_plugin_version_is_reported_and_behind_is_seen() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let plugin = crate::mcp::clients::claude::prepare_plugin(&places.data).unwrap();
    let report = state::claude_messages(&places);
    assert_eq!(report["state"], json!("configured"));
    assert_eq!(report["evidence"]["version"], json!("1.0.0"));
    assert_eq!(report["evidence"]["shipped"], json!("1.0.0"));
    // An older plugin reads as an update pending, with the prepare action.
    let manifest = plugin["pluginDir"].as_str().unwrap();
    let manifest = std::path::Path::new(manifest).join(".claude-plugin").join("plugin.json");
    fs::write(&manifest, json!({"name": "agent-hud", "version": "0.9.0"}).to_string()).unwrap();
    let report = state::claude_messages(&places);
    assert_eq!(report["state"], json!("update_pending"));
    assert_eq!(report["actions"], json!(["prepare"]));
    assert_eq!(report["evidence"]["version"], json!("0.9.0"));
    // Without the plugin files at all, there is nothing to update.
    fs::remove_file(places.data.join("claude-plugin").join("hooks").join("register.ts")).unwrap();
    assert_eq!(state::claude_messages(&places)["state"], json!("not_installed"));
}

#[test]
fn addon_check_ins_are_messaging_evidence_for_pi_and_opencode() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "pi", true).unwrap();
    apply(&places, "opencode", true).unwrap();
    let evidence = state::CodexEvidence::default();
    let now = chrono::Utc::now().timestamp_millis();
    let sessions = places.data.join("addons").join("pi").join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    // A stale check-in does not count.
    fs::write(sessions.join("stale.json"), json!({"at": now - 60_000, "version": 1}).to_string()).unwrap();
    assert_eq!(state::messages(&client("pi"), &places, &evidence, None, "configured")["state"], json!("configured"));
    fs::write(sessions.join("fresh.json"), json!({"at": now, "version": 1}).to_string()).unwrap();
    let messages = state::messages(&client("pi"), &places, &evidence, None, "configured");
    assert_eq!(messages["state"], json!("connected"));
    assert_eq!(messages["evidence"]["sessions"], json!(["pi:fresh"]));
    // The tools capability is still only configured: no handshake of its own.
    assert_eq!(tools_of(&places, "pi", &evidence)["state"], json!("configured"));
    // Tools taken out of the client, add-on still checking in: the add-on
    // lives in the client's own folders and is what `send` asks for, so
    // messages still reach the session and the card says so.
    let gone = state::messages(&client("pi"), &places, &evidence, None, "not_installed");
    assert_eq!(gone["state"], json!("connected"));
    assert!(gone["reason"].as_str().unwrap().contains("still checking in"), "{gone}");
    assert_eq!(gone["actions"], json!([]));
    // Once the last check-in goes stale there is nothing to deliver through,
    // and with no tools entry to install from it reads as not installed.
    fs::remove_file(sessions.join("fresh.json")).unwrap();
    let stale = state::messages(&client("pi"), &places, &evidence, None, "not_installed");
    assert_eq!(stale["state"], json!("not_installed"));
    assert_eq!(stale["actions"], json!(["install"]));
    // OpenCode answers the same way, on its own check-ins.
    let opencode = places.data.join("addons").join("opencode").join("sessions");
    fs::create_dir_all(&opencode).unwrap();
    fs::write(opencode.join("fresh.json"), json!({"at": now, "version": 1}).to_string()).unwrap();
    let messages = state::messages(&client("opencode"), &places, &evidence, None, "configured");
    assert_eq!(messages["state"], json!("connected"));
    assert_eq!(messages["evidence"]["sessions"], json!(["opencode:fresh"]));
    assert_eq!(state::messages(&client("pi"), &places, &evidence, None, "configured")["state"], json!("configured"));
}

#[test]
fn deepseek_uses_addon_checkins_and_non_hook_clients_report_no_channel() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let evidence = state::CodexEvidence::default();
    let now = chrono::Utc::now().timestamp_millis();

    apply(&places, "deepseek", true).unwrap();
    let ds = places.data.join("addons").join("deepseek").join("sessions");
    fs::create_dir_all(&ds).unwrap();
    fs::write(ds.join("ds1.json"), json!({"at": now, "version": 1}).to_string()).unwrap();
    assert_eq!(state::messages(&client("deepseek"), &places, &evidence, None, "configured")["state"], json!("connected"));

    for id in ["teleagent", "claude-desktop"] {
        let msg = state::messages(&client(id), &places, &evidence, None, "configured");
        assert_eq!(msg["state"], json!("unknown"), "{id}");
        assert!(msg["reason"].as_str().unwrap().contains("get_replies"), "{msg}");
    }

    for id in ["antigravity", "hermes", "openclaw", "muse-code", "grok-cli"] {
        let msg = state::messages(&client(id), &places, &evidence, None, "configured");
        assert_eq!(msg["state"], json!("configured"), "{id}");
    }

    for id in ["codebuddy", "codebuddy-cn", "trae-cn", "qoder-cn", "gemini-cli", "qwen", "copilot", "droid", "devin", "goose"] {
        assert_eq!(state::messages(&client(id), &places, &evidence, Some(true), "configured")["state"], json!("configured"), "{id}");
        assert_eq!(state::messages(&client(id), &places, &evidence, Some(false), "configured")["state"], json!("not_installed"), "{id}");
    }
}
