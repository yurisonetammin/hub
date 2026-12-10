//! The entry reads and repairs against temporary configuration files only.
use super::state;
use super::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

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

fn config(places: &Places, id: &str) -> PathBuf {
    config_file(&client(id), places)
}

fn tools_of(places: &Places, id: &str) -> Value {
    state::tools(&client(id), places, &state::CodexEvidence::default(), &state::added_clients(places))
}

fn state_of(places: &Places, id: &str) -> String {
    tools_of(places, id)["state"].as_str().unwrap().to_owned()
}

#[test]
fn trae_quotes_the_command_and_a_moved_exe_is_repaired() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    fs::create_dir_all(places.home.join(".cursor")).unwrap();
    fs::create_dir_all(places.app_data.join("Trae").join("User")).unwrap();
    apply(&places, "cursor", true).unwrap();
    apply(&places, "trae", true).unwrap();
    let trae: Value = serde_json::from_str(&fs::read_to_string(config(&places, "trae")).unwrap()).unwrap();
    assert!(trae["mcpServers"]["agent-hud"]["command"].as_str().unwrap().starts_with('"'));
    let moved = Places { exe: root.path().join("next").join("next.exe"), ..places };
    fs::create_dir_all(moved.exe.parent().unwrap()).unwrap();
    fs::write(&moved.exe, b"mz").unwrap();
    let moved_exe = moved.exe.clone();
    repair(&moved);
    let cursor: Value = serde_json::from_str(&fs::read_to_string(config(&moved, "cursor")).unwrap()).unwrap();
    assert_eq!(cursor["mcpServers"]["agent-hud"]["command"], json!(moved_exe));
    apply(&moved, "cursor", false).unwrap();
    let cursor: Value = serde_json::from_str(&fs::read_to_string(config(&moved, "cursor")).unwrap()).unwrap();
    assert!(cursor["mcpServers"].get("agent-hud").is_none());
}

#[test]
fn repair_twice_writes_identical_bytes() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let ids = [
        "cursor", "codex", "grok-cli", "step-code", "opencode", "kilo",
        "zcode", "openclaw", "muse-code", "qoder", "hermes", "goose",
    ];
    for id in ids {
        apply(&places, id, true).unwrap();
    }
    repair(&places);
    let before: Vec<_> = ids
        .iter().map(|id| fs::read_to_string(config(&places, id)).unwrap()).collect();
    repair(&places);
    for (id, before) in ids.iter().zip(before) {
        assert_eq!(&fs::read_to_string(config(&places, id)).unwrap(), &before, "{id}");
    }
}

#[test]
fn codex_keeps_the_persons_fields_and_other_servers() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    fs::create_dir_all(places.home.join(".codex")).unwrap();
    fs::write(config(&places, "codex"), concat!(
        "# mine\nmodel = \"x\"\n\n[mcp_servers.agent-hud]\n",
        "command = \"C:\\\\old\\\\agent.exe\"\nargs = [\"--mcp\", \"--client\", \"codex\"]\nstartup_timeout_sec = 30\n",
        "\n[mcp_servers.agent-hud.env]\nFOO = \"bar\"\n\n[mcp_servers.other]\ncommand = \"npx\"\n",
    )).unwrap();
    apply(&places, "codex", true).unwrap();
    let text = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(text.contains("startup_timeout_sec = 30"), "{text}");
    assert!(text.contains("FOO = \"bar\""), "{text}");
    assert!(text.contains("[mcp_servers.other]"), "{text}");
    assert!(text.contains("model = \"x\""), "{text}");
    assert!(text.contains(&format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\"))), "{text}");
    // A second install changes nothing.
    let before = fs::read_to_string(config(&places, "codex")).unwrap();
    apply(&places, "codex", true).unwrap();
    assert_eq!(fs::read_to_string(config(&places, "codex")).unwrap(), before);
    apply(&places, "codex", false).unwrap();
    let text = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(!text.contains("agent-hud"), "{text}");
    assert!(text.contains("[mcp_servers.other]"), "{text}");
    assert!(text.contains("model = \"x\""), "{text}");
}

#[test]
fn a_quoted_or_commented_codex_table_goes_with_its_subtables_alone() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    fs::create_dir_all(places.home.join(".codex")).unwrap();
    fs::write(config(&places, "codex"), concat!(
        "# mine\nmodel = \"x\"\n\n[mcp_servers.\"agent-hud\"] # mine\n",
        "command = \"C:\\\\old\\\\agent.exe\"\nargs = [\"--mcp\", \"--client\", \"codex\"]\n",
        "\n[mcp_servers.\"agent-hud\".env] # theirs\nFOO = \"bar\"\n",
        "\n[mcp_servers.agent-hud.headers]\nX = \"y\"\n",
        "\n[mcp_servers.other]\ncommand = \"npx\"\n",
        "\n[mcp_servers.agent-hud-extra]\ncommand = \"keep\"\n",
    )).unwrap();
    // The quoted table is Agent HUD's entry: installing repoints it in place
    // instead of adding a second table, and keeps the person's subtables.
    apply(&places, "codex", true).unwrap();
    let text = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(!text.contains("[mcp_servers.agent-hud]"), "{text}");
    assert!(text.contains("[mcp_servers.\"agent-hud\"] # mine"), "{text}");
    assert!(text.contains("FOO = \"bar\""), "{text}");
    assert!(text.contains("X = \"y\""), "{text}");
    assert_eq!(text.matches(&format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\"))).count(), 1, "{text}");
    // Removing takes Agent HUD's own tables, quoted or not, and leaves every
    // other server and the global settings.
    apply(&places, "codex", false).unwrap();
    let text = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(!text.contains("mcp_servers.\"agent-hud\""), "{text}");
    assert!(!text.contains("[mcp_servers.agent-hud]"), "{text}");
    assert!(!text.contains("FOO = \"bar\""), "{text}");
    assert!(!text.contains("X = \"y\""), "{text}");
    assert!(text.contains("[mcp_servers.other]"), "{text}");
    assert!(text.contains("[mcp_servers.agent-hud-extra]"), "{text}");
    assert!(text.contains("model = \"x\""), "{text}");
    // Nothing of Agent HUD's is left, so removing again changes nothing.
    let kept = fs::read_to_string(config(&places, "codex")).unwrap();
    apply(&places, "codex", false).unwrap();
    assert_eq!(fs::read_to_string(config(&places, "codex")).unwrap(), kept);
}

#[test]
fn an_off_with_a_trailing_note_is_read_and_kept_until_turn_on() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    fs::create_dir_all(places.home.join(".codex")).unwrap();
    fs::write(config(&places, "codex"), concat!(
        "[mcp_servers.agent-hud] # mine\ncommand = \"C:\\\\old\\\\agent.exe\" # old\n",
        "args = [\"--mcp\"] # old\nenabled = false # 备注\n",
    )).unwrap();
    // The note after `false` does not hide the off.
    assert_eq!(state_of(&places, "codex"), "turned_off");
    apply(&places, "codex", true).unwrap();
    let text = fs::read_to_string(config(&places, "codex")).unwrap();
    // Agent HUD's own two keys are rewritten; the off and its note stay.
    assert!(text.contains("enabled = false # 备注"), "{text}");
    assert!(text.contains("[mcp_servers.agent-hud] # mine"), "{text}");
    assert!(text.contains(&format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\"))), "{text}");
    assert!(text.contains("args = [\"--mcp\", \"--client\", \"codex\"]"), "{text}");
    assert_eq!(state_of(&places, "codex"), "turned_off");
    // Turning it on takes the whole `enabled` line, note and all.
    turn_on(&places, "codex").unwrap();
    let after = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(!after.contains("enabled"), "{after}");
    assert!(!after.contains("备注"), "{after}");
    assert_eq!(state_of(&places, "codex"), "configured");
}

#[test]
fn a_manual_off_survives_install_repair_and_a_simulated_restart() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    fs::create_dir_all(places.home.join(".codex")).unwrap();
    fs::write(config(&places, "codex"), "[mcp_servers.agent-hud]\ncommand = \"C:\\\\old\\\\agent.exe\"\nargs = [\"--mcp\"]\nenabled = false\n").unwrap();
    assert_eq!(state_of(&places, "codex"), "turned_off");
    // Install keeps the off, and updates only what Agent HUD owns: the
    // command and the args now point at this Agent HUD.
    apply(&places, "codex", true).unwrap();
    let installed = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(installed.contains("enabled = false"), "{installed}");
    assert!(installed.contains(&format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\"))), "{installed}");
    assert!(installed.contains("args = [\"--mcp\", \"--client\", \"codex\"]"), "{installed}");
    assert_eq!(state_of(&places, "codex"), "turned_off");
    // Repair (an app start) leaves the file exactly as the install left it.
    repair(&places);
    assert_eq!(fs::read_to_string(config(&places, "codex")).unwrap(), installed);
    assert_eq!(state_of(&places, "codex"), "turned_off");
    // Only the explicit action turns it on, and twice is the same bytes.
    turn_on(&places, "codex").unwrap();
    let after = fs::read_to_string(config(&places, "codex")).unwrap();
    assert!(!after.contains("enabled"), "{after}");
    assert!(after.contains(&format!("command = \"{}\"", places.exe.display().to_string().replace('\\', "\\\\"))), "{after}");
    assert_eq!(state_of(&places, "codex"), "configured");
    turn_on(&places, "codex").unwrap();
    assert_eq!(fs::read_to_string(config(&places, "codex")).unwrap(), after);
}

#[test]
fn an_opencode_off_with_env_and_other_servers_stays_off_until_turn_on() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let path = config(&places, "opencode");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, json!({
        "theme": "dark",
        "mcp": {
            "agent-hud": {"type": "local", "command": ["C:/old/agent.exe", "--mcp", "--client", "opencode"], "enabled": false, "env": {"FOO": "bar"}},
            "other": {"type": "local", "command": ["npx", "-y", "x"]},
        },
    }).to_string()).unwrap();
    assert_eq!(state_of(&places, "opencode"), "turned_off");
    apply(&places, "opencode", true).unwrap();
    let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(file["mcp"]["agent-hud"]["enabled"], json!(false));
    assert_eq!(file["mcp"]["agent-hud"]["env"], json!({"FOO": "bar"}));
    assert_eq!(file["mcp"]["agent-hud"]["command"][0], json!(places.exe));
    assert_eq!(file["mcp"]["other"]["command"], json!(["npx", "-y", "x"]));
    assert_eq!(file["theme"], json!("dark"));
    // A restart does not touch an off entry.
    let before = fs::read_to_string(&path).unwrap();
    repair(&places);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert_eq!(state_of(&places, "opencode"), "turned_off");
    turn_on(&places, "opencode").unwrap();
    let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(file["mcp"]["agent-hud"].get("enabled").is_none());
    assert_eq!(file["mcp"]["agent-hud"]["env"], json!({"FOO": "bar"}));
    assert_eq!(state_of(&places, "opencode"), "configured");
}

#[test]
fn a_json_client_keeps_custom_fields_and_a_disabled_flag() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let path = config(&places, "cursor");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, json!({
        "mcpServers": {
            "agent-hud": {"command": "C:/old/agent.exe", "args": ["--mcp"], "env": {"KEY": "value"}, "disabled": true},
            "playwright": {"command": "npx"},
        },
    }).to_string()).unwrap();
    assert_eq!(state_of(&places, "cursor"), "turned_off");
    apply(&places, "cursor", true).unwrap();
    let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(file["mcpServers"]["agent-hud"]["disabled"], json!(true));
    assert_eq!(file["mcpServers"]["agent-hud"]["env"], json!({"KEY": "value"}));
    assert_eq!(file["mcpServers"]["agent-hud"]["command"], json!(places.exe));
    assert_eq!(file["mcpServers"]["playwright"]["command"], json!("npx"));
    let before = fs::read_to_string(&path).unwrap();
    repair(&places);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    turn_on(&places, "cursor").unwrap();
    let file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(file["mcpServers"]["agent-hud"].get("disabled").is_none());
    assert_eq!(file["mcpServers"]["agent-hud"]["env"], json!({"KEY": "value"}));
    assert_eq!(state_of(&places, "cursor"), "configured");
}

#[test]
fn a_manual_removal_is_reported_and_survives_a_restart() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "cursor", true).unwrap();
    let path = config(&places, "cursor");
    let mut kept: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    kept["mcpServers"].as_object_mut().unwrap().remove("agent-hud");
    fs::write(&path, kept.to_string()).unwrap();
    // The person took it out; Agent HUD says so and leaves it out on restart.
    assert_eq!(state_of(&places, "cursor"), "removed");
    let before = fs::read_to_string(&path).unwrap();
    repair(&places);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert_eq!(state_of(&places, "cursor"), "removed");
    // Removing it again through Agent HUD clears the record.
    apply(&places, "cursor", false).unwrap();
    assert_eq!(state_of(&places, "cursor"), "not_installed");
    repair(&places);
    assert_eq!(state_of(&places, "cursor"), "not_installed");
}

#[test]
fn a_moved_exe_reads_as_update_pending_and_update_repoints() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "cursor", true).unwrap();
    let other = root.path().join("hud").join("other copy.exe");
    fs::write(&other, b"mz").unwrap();
    // The entry points at an existing program that is not this Agent HUD.
    let path = config(&places, "cursor");
    let mut file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    file["mcpServers"]["agent-hud"]["command"] = json!(other);
    fs::write(&path, file.to_string()).unwrap();
    assert_eq!(state_of(&places, "cursor"), "update_pending");
    let tools = tools_of(&places, "cursor");
    assert_eq!(tools["actions"], json!(["update"]));
    update(&places, "cursor").unwrap();
    assert_eq!(state_of(&places, "cursor"), "configured");
    // A program that is gone reads as invalid, and update repairs it.
    file["mcpServers"]["agent-hud"]["command"] = json!(root.path().join("hud").join("gone.exe"));
    fs::write(&path, file.to_string()).unwrap();
    assert_eq!(state_of(&places, "cursor"), "path_invalid");
    update(&places, "cursor").unwrap();
    assert_eq!(state_of(&places, "cursor"), "configured");
    // Updating a client without an entry is refused, not installed.
    apply(&places, "cursor", false).unwrap();
    assert!(update(&places, "cursor").is_err());
}

#[test]
fn an_unreadable_config_is_left_alone_with_a_reason() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    let path = config(&places, "cursor");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ not json at all").unwrap();
    let tools = tools_of(&places, "cursor");
    assert_eq!(tools["state"], json!("unreadable"));
    assert!(tools["reason"].as_str().unwrap().contains("left them alone"), "{tools}");
    let before = fs::read_to_string(&path).unwrap();
    repair(&places);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    apply(&places, "cursor", true).unwrap_err();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn zcode_and_qoder_get_their_own_entries() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    apply(&places, "zcode", true).unwrap();
    let zcode: Value = serde_json::from_str(&fs::read_to_string(config(&places, "zcode")).unwrap()).unwrap();
    assert_eq!(zcode["mcp"]["servers"]["agent-hud"]["type"], json!("stdio"));
    assert_eq!(zcode["mcp"]["servers"]["agent-hud"]["command"], json!(places.exe));
    assert_eq!(zcode["mcp"]["servers"]["agent-hud"]["args"], json!(["--mcp", "--client", "zcode"]));
    assert_eq!(state_of(&places, "zcode"), "configured");
    apply(&places, "zcode", false).unwrap();
    let zcode: Value = serde_json::from_str(&fs::read_to_string(config(&places, "zcode")).unwrap()).unwrap();
    assert!(zcode["mcp"]["servers"].get("agent-hud").is_none());
    apply(&places, "qoder", true).unwrap();
    let qoder: Value = serde_json::from_str(&fs::read_to_string(config(&places, "qoder")).unwrap()).unwrap();
    assert_eq!(qoder["mcpServers"]["agent-hud"]["command"], json!(places.exe));
    assert_eq!(state_of(&places, "qoder"), "configured");
}

#[test]
fn all_38_clients_parse_and_all_42_cards_resolve() {
    assert_eq!(CLIENTS.len(), 38);
    for entry in CLIENTS {
        assert!(
            super::super::sender::parse_client(entry.id).is_some(),
            "parse_client failed for {}", entry.id
        );
    }
    let cards = [
        "claude_code", "claude-desktop", "codex", "codex-desktop",
        "antigravity", "antigravity-ide", "antigravity-cli",
        "cursor", "trae", "trae_cn", "workbuddy", "codebuddy", "codebuddy_cn",
        "opencode", "kilo", "mimo_code", "teleagent", "pi", "oh_my_pi",
        "kimi", "kimi-desktop", "zcode", "openclaw", "qoder", "qoder_cn", "qoder_work",
        "deepseek", "gemini_cli", "qwen", "copilot", "droid",
        "command_code", "prime_agent", "muse_code", "step_code",
        "hermes", "goose", "cline", "roo_code", "devin", "grok_cli", "minimax_code",
    ];
    assert_eq!(cards.len(), 42);
    for card in cards {
        let id = mcp_id_for_card(card).unwrap_or_else(|| panic!("missing mcp_id for {card}"));
        assert!(CLIENTS.iter().any(|c| c.id == id), "unknown mcp_id {id} for {card}");
    }
}

#[test]
fn new_json_variants_write_discover_and_remove_cleanly() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);

    // Claude Desktop MSIX fallback when standard config does not exist
    let msix_dir = places.local_app_data.join("Packages").join("Claude_pzs8sxrjxfjjc").join("LocalCache").join("Roaming").join("Claude");
    fs::create_dir_all(&msix_dir).unwrap();
    apply(&places, "claude-desktop", true).unwrap();
    let cd: Value = serde_json::from_str(&fs::read_to_string(msix_dir.join("claude_desktop_config.json")).unwrap()).unwrap();
    assert_eq!(cd["mcpServers"]["agent-hud"]["args"], json!(["--mcp", "--client", "claude-desktop"]));

    // CodeBuddy prefers existing mcp.json, otherwise .mcp.json
    let cb_dir = places.home.join(".codebuddy");
    fs::create_dir_all(&cb_dir).unwrap();
    fs::write(cb_dir.join("mcp.json"), "{}").unwrap();
    apply(&places, "codebuddy", true).unwrap();
    let cb: Value = serde_json::from_str(&fs::read_to_string(cb_dir.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(cb["mcpServers"]["agent-hud"]["type"], json!("stdio"));
    apply(&places, "codebuddy-cn", true).unwrap();
    assert!(places.home.join(".codebuddy-cn").join(".mcp.json").is_file());

    // TRAE CN quotes command; Copilot uses type local; Droid uses type stdio
    for (id, key, expected_type) in [
        ("copilot", "mcpServers", Some("local")),
        ("droid", "mcpServers", Some("stdio")),
        ("openclaw", "mcp", None),
    ] {
        apply(&places, id, true).unwrap();
        let val: Value = serde_json::from_str(&fs::read_to_string(config(&places, id)).unwrap()).unwrap();
        if key == "mcp" {
            assert_eq!(val["mcp"]["servers"]["agent-hud"]["command"], json!(places.exe));
        } else {
            assert_eq!(val[key]["agent-hud"]["type"], json!(expected_type.unwrap()));
        }
    }
    apply(&places, "trae-cn", true).unwrap();
    let tcn: Value = serde_json::from_str(&fs::read_to_string(config(&places, "trae-cn")).unwrap()).unwrap();
    assert!(tcn["mcpServers"]["agent-hud"]["command"].as_str().unwrap().starts_with('"'));

    // Muse Code ensures schema_version: 1 and mcp_servers
    apply(&places, "muse-code", true).unwrap();
    let muse: Value = serde_json::from_str(&fs::read_to_string(config(&places, "muse-code")).unwrap()).unwrap();
    assert_eq!(muse["schema_version"], json!(1));
    assert_eq!(muse["mcp_servers"]["agent-hud"]["command"], json!(places.exe));
    apply(&places, "muse-code", false).unwrap();
    let muse: Value = serde_json::from_str(&fs::read_to_string(config(&places, "muse-code")).unwrap()).unwrap();
    assert!(muse["mcp_servers"].get("agent-hud").is_none());

    // OpenCode family (kilo, mimo-code, teleagent)
    for id in ["kilo", "mimo-code", "teleagent"] {
        apply(&places, id, true).unwrap();
        let val: Value = serde_json::from_str(&fs::read_to_string(config(&places, id)).unwrap()).unwrap();
        assert_eq!(val["mcp"]["agent-hud"]["type"], json!("local"));
        assert_eq!(val["mcp"]["agent-hud"]["command"][0], json!(places.exe));
        assert_eq!(val["mcp"]["agent-hud"]["command"][3], json!(id));
    }

    // Cline & Roo Code discover Cursor globalStorage when VS Code is absent
    let cline_dir = places.app_data.join("Cursor").join("User").join("globalStorage").join("saoudrizwan.claude-dev").join("settings");
    let roo_dir = places.app_data.join("Cursor").join("User").join("globalStorage").join("rooveterinaryinc.roo-cline").join("settings");
    fs::create_dir_all(&cline_dir).unwrap();
    fs::create_dir_all(&roo_dir).unwrap();
    apply(&places, "cline", true).unwrap();
    apply(&places, "roo-code", true).unwrap();
    assert!(cline_dir.join("cline_mcp_settings.json").is_file());
    assert!(roo_dir.join("mcp_settings.json").is_file());

    // Remaining JSON clients install & remove cleanly
    for id in ["antigravity", "qoder-cn", "qoder-work", "deepseek", "gemini-cli", "qwen", "command-code", "prime-agent", "oh-my-pi", "devin", "minimax-code"] {
        apply(&places, id, true).unwrap();
        assert_eq!(state_of(&places, id), "configured", "{id}");
        apply(&places, id, false).unwrap();
        assert_eq!(state_of(&places, id), "not_installed", "{id}");
    }
}

#[test]
fn new_toml_clients_install_preserve_off_and_remove() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);
    for id in ["grok-cli", "step-code"] {
        let path = config(&places, id);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "# keep\n[mcp_servers.agent-hud]\ncommand = \"C:\\\\old.exe\"\nargs = [\"--mcp\"]\nenabled = false # off\n").unwrap();
        assert_eq!(state_of(&places, id), "turned_off");
        apply(&places, id, true).unwrap();
        assert_eq!(state_of(&places, id), "turned_off");
        turn_on(&places, id).unwrap();
        assert_eq!(state_of(&places, id), "configured");
        apply(&places, id, false).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("agent-hud"), "{text}");
        assert!(text.contains("# keep"), "{text}");
    }
}

#[test]
fn yaml_clients_hermes_and_goose_round_trip_and_guard_invalid_yaml() {
    let root = crate::test_support::TempDir::new().unwrap();
    let places = places(&root);

    // Hermes: expands {}, replaces multiline args, preserves sibling & comments, respects enabled: false
    let hermes_path = config(&places, "hermes");
    fs::create_dir_all(hermes_path.parent().unwrap()).unwrap();
    fs::write(&hermes_path, "# hermes cfg\nmcp_servers: {}\n").unwrap();
    apply(&places, "hermes", true).unwrap();
    assert_eq!(state_of(&places, "hermes"), "configured");
    fs::write(&hermes_path, concat!(
        "# hermes cfg\nmodel: hermes-4\nmcp_servers:\n  other:\n    command: \"npx\"\n",
        "  agent-hud:\n    command: \"C:\\\\old.exe\"\n    args:\n      - \"--mcp\"\n",
        "    enabled: false # paused\n    env:\n      FOO: bar\n",
    )).unwrap();
    assert_eq!(state_of(&places, "hermes"), "turned_off");
    apply(&places, "hermes", true).unwrap();
    assert_eq!(state_of(&places, "hermes"), "turned_off");
    let text = fs::read_to_string(&hermes_path).unwrap();
    assert!(text.contains("FOO: bar"), "{text}");
    assert!(text.contains("other:"), "{text}");
    assert!(!text.contains("- \"--mcp\""), "{text}");
    turn_on(&places, "hermes").unwrap();
    assert_eq!(state_of(&places, "hermes"), "configured");
    apply(&places, "hermes", false).unwrap();
    let text = fs::read_to_string(&hermes_path).unwrap();
    assert!(!text.contains("agent-hud"), "{text}");
    assert!(text.contains("other:"), "{text}");

    // Goose: extensions, cmd/args/type/name, turn_on flips enabled: true, remove restores {}
    let goose_path = config(&places, "goose");
    fs::create_dir_all(goose_path.parent().unwrap()).unwrap();
    fs::write(&goose_path, "active_provider: anthropic\nextensions:\n  agent-hud:\n    enabled: false\n    cmd: \"C:\\\\old.exe\"\n    args: [\"--mcp\"]\n").unwrap();
    assert_eq!(state_of(&places, "goose"), "turned_off");
    turn_on(&places, "goose").unwrap();
    assert_eq!(state_of(&places, "goose"), "configured");
    let gtext = fs::read_to_string(&goose_path).unwrap();
    assert!(gtext.contains("enabled: true"), "{gtext}");
    assert!(gtext.contains("type: stdio"), "{gtext}");
    assert!(gtext.contains("name: agent-hud"), "{gtext}");
    apply(&places, "goose", false).unwrap();
    let gtext = fs::read_to_string(&goose_path).unwrap();
    assert!(gtext.contains("extensions: {}"), "{gtext}");

    // Unreadable YAML (tab-indented or list root) is left alone
    fs::write(&hermes_path, "- item\n").unwrap();
    assert_eq!(state_of(&places, "hermes"), "unreadable");
    apply(&places, "hermes", true).unwrap_err();
    assert_eq!(fs::read_to_string(&hermes_path).unwrap(), "- item\n");
}
