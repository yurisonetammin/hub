//! Selection over injected scan results: nothing here depends on what this
//! machine happens to have installed. A custom path is validated against the
//! real file system, so those tests create their own temp files.
use super::{
    capabilities, custom_path_problem, find, forget_saved_paths, installation, open_program, publish_program_paths,
    resolve, run_program, selected_program, start_program, version_in, with_session_findings, Candidate, Finding,
    Installation, Scan, ITEM_INSTALLED, ITEM_OPEN, ITEM_REACHABLE, ITEM_SEND, ITEM_START, ITEM_STOP, SRC_APP,
    SRC_CUSTOM, SRC_EXTENSION, SRC_FOLDER, SRC_PATH, SRC_STORE,
};
use super::{by_id, HostFacts};

/// Injected probe results: `usable` says the file is there, `missing` marks
/// an entry the scan saw but could not resolve (a stale `PATH` folder).
fn scan(paths: &[(&str, &'static str, bool)]) -> Scan {
    let mut out = Scan::default();
    for (path, source, usable) in paths {
        out.probed.push((*path).to_string());
        out.candidates.push(Candidate {
            path: (*path).to_string(),
            source,
            usable: *usable,
            reason: if *usable { None } else { Some("missing") },
        });
    }
    out
}

fn resolve_codex(custom: Option<&str>, scan: &Scan) -> Installation {
    resolve(&by_id("codex").unwrap(), custom, scan, &HostFacts { probed: true, ..HostFacts::default() })
}

/// A real program-shaped file with spaces and Chinese in its folder name.
fn temp_program(name: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join(name).join("codex.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"not a program, only a probe file").unwrap();
    (dir, exe.to_string_lossy().into_owned())
}

#[test]
fn the_persons_own_path_wins_and_the_automatic_copies_stay_listed() {
    let (_dir, mine) = temp_program("我的 工具");
    let found = resolve_codex(
        Some(&mine),
        &scan(&[("C:\\PATH\\codex.exe", SRC_PATH, true), ("C:\\Store\\codex.exe", SRC_STORE, true)]),
    );
    assert_eq!(found.selected.as_deref(), Some(mine.as_str()));
    assert_eq!(found.selected_source, Some(SRC_CUSTOM));
    assert_eq!(found.selected_reason, Some("custom_path"));
    assert_eq!(found.custom_problem, None);
    assert_eq!(found.version, None, "an unprobed version stays unknown");
    assert!(found.candidates.iter().any(|candidate| candidate.source == SRC_PATH && candidate.usable));
    assert!(found.installed);
}

#[test]
fn a_custom_path_that_disappeared_is_reported_and_the_scan_decides_again() {
    let found = resolve_codex(
        Some("C:\\gone\\codex.exe"),
        &scan(&[("C:\\PATH\\codex.exe", SRC_PATH, true)]),
    );
    assert_eq!(found.custom_problem, Some("missing"));
    assert_eq!(found.selected.as_deref(), Some("C:\\PATH\\codex.exe"));
    assert_eq!(found.selected_reason, Some("auto_priority"));
    assert!(found.candidates.first().is_some_and(|candidate| candidate.source == SRC_CUSTOM && !candidate.usable));
}

#[test]
fn a_custom_path_must_be_absolute_and_a_file() {
    assert_eq!(custom_path_problem(std::path::Path::new("codex.exe")), Some("not_absolute"));
    assert_eq!(custom_path_problem(std::path::Path::new("C:\\nowhere\\codex.exe")), Some("missing"));
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(custom_path_problem(dir.path()), Some("folder"));
    let (_keep, mine) = temp_program("ok");
    assert_eq!(custom_path_problem(std::path::Path::new(&mine)), None);
}

#[test]
fn a_stale_path_entry_is_listed_with_its_reason_and_never_selected() {
    let found = resolve_codex(None, &scan(&[("C:\\uninstalled\\codex.exe", SRC_PATH, false), ("C:\\Store\\codex.exe", SRC_STORE, true)]));
    let stale = found.candidates.iter().find(|candidate| candidate.path == "C:\\uninstalled\\codex.exe").unwrap();
    assert!(!stale.usable && stale.reason == Some("missing"));
    assert_eq!(found.selected.as_deref(), Some("C:\\Store\\codex.exe"));
    assert!(found.probed.iter().any(|place| place == "C:\\uninstalled\\codex.exe"), "the probed location stands behind not-found");
}

#[test]
fn a_store_only_install_is_found_and_says_where_it_came_from() {
    let found = resolve_codex(None, &scan(&[("C:\\WindowsApps\\OpenAI.Codex\\codex.exe", SRC_STORE, true)]));
    assert!(found.installed);
    assert_eq!(found.selected_source, Some(SRC_STORE));
    assert_eq!(found.unusable_reason, None);
}

#[test]
fn a_desktop_app_without_a_program_path_is_installed_with_unknown_version() {
    let client = by_id("kimi-desktop").unwrap();
    let facts = HostFacts { probed: true, apps: vec!["kimi code".into()], ..HostFacts::default() };
    let found = resolve(&client, None, &Scan::default(), &facts);
    assert_eq!(found.presence, "installed");
    assert!(found.installed);
    assert_eq!(found.selected, None);
    assert_eq!(found.version, None, "no program means no version to ask");
    assert_eq!(found.unusable_reason, None);
}

#[test]
fn the_self_installed_codex_cli_beats_the_bundled_copies() {
    let found = resolve_codex(
        None,
        &scan(&[
            ("C:\\npm\\node_modules\\@openai\\codex\\vendor\\x86_64-pc-windows-msvc\\codex\\codex.exe", SRC_FOLDER, true),
            ("C:\\WindowsApps\\OpenAI.Codex\\resources\\codex.exe", SRC_STORE, true),
            ("C:\\Extensions\\openai.chatgpt-1.0\\bin\\codex.exe", SRC_EXTENSION, true),
        ]),
    );
    assert_eq!(found.selected_source, Some(SRC_FOLDER));
    assert!(found.candidates.iter().filter(|candidate| candidate.usable).count() >= 3, "all copies stay listed");
}

#[test]
fn an_install_after_the_last_scan_changes_the_next_result() {
    let before = resolve_codex(None, &Scan::default());
    assert!(!before.installed);
    assert_eq!(before.unusable_reason, Some("not_installed"));
    let after = resolve_codex(None, &scan(&[("C:\\PATH\\codex.exe", SRC_PATH, true)]));
    assert!(after.installed);
    assert_eq!(after.selected.as_deref(), Some("C:\\PATH\\codex.exe"));
}

#[test]
fn paths_with_spaces_chinese_and_mixed_slashes_stay_whole() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("工具链 my tools").join("codex.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"probe").unwrap();
    let mixed = format!("{}/工具链 my tools/codex.exe", dir.path().display());
    let found = resolve_codex(Some(&mixed), &Scan::default());
    assert_eq!(found.selected.as_deref(), Some(mixed.as_str()));
    assert!(found.installed);
    let quoted = resolve_codex(Some(&format!("\"{mixed}\"")), &Scan::default());
    assert_eq!(quoted.selected.as_deref(), Some(mixed.as_str()), "quotes the UI adds are dropped");
    assert_eq!(quoted.custom_problem, None);
}

#[test]
fn codex_cli_and_codex_desktop_resolve_apart() {
    let cli = resolve_codex(None, &scan(&[("C:\\PATH\\codex.exe", SRC_PATH, true)]));
    assert_eq!(cli.kind, "cli");
    let desktop_client = by_id("codex-desktop").unwrap();
    let facts = HostFacts { probed: true, apps: vec!["codex desktop".into()], ..HostFacts::default() };
    let desktop = resolve(&desktop_client, None, &scan(&[("C:\\Programs\\Codex\\Codex.exe", SRC_APP, true)]), &facts);
    assert_eq!(desktop.kind, "desktop");
    assert_eq!(desktop.selected.as_deref(), Some("C:\\Programs\\Codex\\Codex.exe"));
    assert_ne!(cli.selected, desktop.selected);
}

#[test]
fn kimi_code_cli_desktop_and_the_consumer_app_stay_apart() {
    let cli = resolve(&by_id("kimi").unwrap(), None, &scan(&[("C:\\PATH\\kimi.exe", SRC_PATH, true)]), &HostFacts { probed: true, ..HostFacts::default() });
    let desktop = resolve(&by_id("kimi-desktop").unwrap(), None, &scan(&[("C:\\Programs\\Kimi Code\\Kimi Code.exe", SRC_APP, true)]), &HostFacts { probed: true, apps: vec!["kimi code".into()], ..HostFacts::default() });
    let consumer = resolve(&by_id("kimi_work").unwrap(), None, &Scan::default(), &HostFacts { probed: true, apps: vec!["kimi".into()], ..HostFacts::default() });
    assert_eq!(cli.kind, "cli");
    assert_eq!(desktop.kind, "desktop");
    assert_eq!(cli.selected.as_deref(), Some("C:\\PATH\\kimi.exe"));
    assert_eq!(desktop.selected.as_deref(), Some("C:\\Programs\\Kimi Code\\Kimi Code.exe"));
    assert!(consumer.installed && consumer.selected.is_none());
    assert_ne!(cli.client_id, desktop.client_id);
    assert_ne!(consumer.client_id, desktop.client_id);
}

#[test]
fn capabilities_keep_install_reach_and_operations_apart() {
    let client = by_id("codex").unwrap();
    let absent = resolve_codex(None, &Scan::default());
    let start = capabilities(&client, &absent).into_iter().find(|row| row.op == "start").unwrap();
    assert!(!start.supported && start.reason == Some("not_installed"));
    let found = capabilities(&client, &resolve_codex(None, &scan(&[("C:\\PATH\\codex.exe", SRC_PATH, true)])));
    let start = found.iter().find(|row| row.op == "start").unwrap();
    assert!(start.supported && start.reason.is_none());
    // A vendor build that keeps its ways off stays off even while installed.
    let vendor = by_id("antigravity").unwrap();
    let install = resolve(&vendor, None, &Scan::default(), &HostFacts { probed: true, apps: vec!["antigravity".into()], ..HostFacts::default() });
    let live = capabilities(&vendor, &install).into_iter().find(|row| row.op == "live").unwrap();
    assert!(!live.supported && live.reason == Some("vendor_disabled"));
    // A declared but unverified client keeps its operation, with the note.
    let kimi_desktop = by_id("kimi-desktop").unwrap();
    let kimi_install = resolve(&kimi_desktop, None, &Scan::default(), &HostFacts { probed: true, apps: vec!["kimi code".into()], ..HostFacts::default() });
    let quota = capabilities(&kimi_desktop, &kimi_install).into_iter().find(|row| row.op == "quota").unwrap();
    assert!(quota.supported && quota.reason == Some("unverified"));
}

#[test]
fn the_version_word_is_the_first_one_that_reads_as_one() {
    assert_eq!(version_in("codex-cli 0.173.0\n").as_deref(), Some("0.173.0"));
    assert_eq!(version_in("2.1.335 (Claude Code)\n").as_deref(), Some("2.1.335"));
    assert_eq!(version_in("v1.2.3, build 4\n").as_deref(), Some("1.2.3"));
    assert_eq!(version_in("no version here\n"), None);
    assert_eq!(version_in(""), None);
}

/// Opening a client and starting a session in it are two answers. A desktop
/// application that is installed and openable still has no session Agent HUD
/// can start by itself.
#[test]
fn opening_a_client_and_starting_a_session_in_it_are_answered_apart() {
    let cli = resolve_codex(None, &scan(&[("C://PATH//codex.exe", SRC_PATH, true)]));
    assert_eq!(cli.open_program.as_deref(), Some("C://PATH//codex.exe"));
    assert_eq!(cli.start_program.as_deref(), Some("C://PATH//codex.exe"));
    assert!(find(&cli.findings, ITEM_OPEN).unwrap().is_yes());
    assert!(find(&cli.findings, ITEM_START).unwrap().is_yes());

    let desktop_client = by_id("codex-desktop").unwrap();
    let facts = HostFacts { probed: true, apps: vec!["codex desktop".into()], ..HostFacts::default() };
    let desktop = resolve(&desktop_client, None, &scan(&[("C://Programs//Codex//Codex.exe", SRC_APP, true)]), &facts);
    assert_eq!(desktop.open_program.as_deref(), Some("C://Programs//Codex//Codex.exe"), "the app can be opened");
    assert_eq!(desktop.start_program, None, "Agent HUD cannot start a session inside it");
    assert_eq!(desktop.start_reason, Some("desktop_app"));
    let start = find(&desktop.findings, ITEM_START).unwrap();
    assert!(!start.is_yes() && start.reason == Some("desktop_app"));

    // An installed client with no program path at all can be opened by
    // nothing, and says so apart from being installed.
    let no_program = resolve(&by_id("kimi-desktop").unwrap(), None, &Scan::default(), &HostFacts { probed: true, apps: vec!["kimi code".into()], ..HostFacts::default() });
    assert!(no_program.installed);
    assert_eq!(no_program.open_program, None);
    assert_eq!(no_program.open_reason, Some("no_program_path"));
}

/// Every question carries its own state, reason and evidence; an unanswered
/// one stays unknown instead of collapsing into "no".
#[test]
fn each_question_carries_its_own_evidence() {
    let found = resolve_codex(None, &scan(&[("C://PATH//codex.exe", SRC_PATH, true)]));
    let installed = find(&found.findings, ITEM_INSTALLED).unwrap();
    assert!(installed.is_yes());
    assert!(installed.evidence.iter().any(|row| row.contains("C://PATH//codex.exe")), "{:?}", installed.evidence);
    assert!(installed.evidence.iter().any(|row| row.contains("presence")), "{:?}", installed.evidence);

    let absent = resolve_codex(None, &Scan::default());
    let installed = find(&absent.findings, ITEM_INSTALLED).unwrap();
    assert!(!installed.is_yes() && installed.reason == Some("not_installed"));
    assert!(installed.evidence.iter().any(|row| row.contains("probed")), "{:?}", installed.evidence);

    let unknown = Finding::from_answer(ITEM_REACHABLE, None, None, vec!["no session".into()]);
    assert_eq!(unknown.state, "unknown", "a question that was not asked is not a refusal");
    let all = with_session_findings(&found, vec![unknown, Finding::yes(ITEM_SEND, vec!["route: codex-rpc".into()]), Finding::no(ITEM_STOP, "unsupported", vec![])]);
    assert_eq!(all.iter().filter(|row| row.item == ITEM_REACHABLE).count(), 1);
    assert!(all.iter().any(|row| row.item == ITEM_SEND && row.is_yes()));
    assert!(all.iter().any(|row| row.item == ITEM_STOP && !row.is_yes()));
    assert_eq!(all.len(), found.findings.len() + 3, "the program-side answers stay in front");
}

/// A saved path published the way the settings page publishes it is what
/// every entry without a configuration of its own reads.
#[test]
fn a_published_saved_path_reaches_every_entry() {
    let (_dir, mine) = temp_program("我的 工具");
    publish_program_paths([("codex", mine.as_str())]);
    let answer = installation("codex", None);
    assert_eq!(answer.selected.as_deref(), Some(mine.as_str()), "the settings page shows the person's path");
    assert_eq!(answer.selected_reason, Some("custom_path"));
    assert_eq!(answer.open_program.as_deref(), Some(mine.as_str()));
    assert_eq!(answer.start_program.as_deref(), Some(mine.as_str()));
    assert_eq!(selected_program("codex", None).unwrap().to_string_lossy(), mine);
    assert_eq!(open_program("codex", None).unwrap().to_string_lossy(), mine);
    assert_eq!(start_program("codex", None).unwrap().to_string_lossy(), mine);
    assert_eq!(run_program("codex", None).unwrap().to_string_lossy(), mine);
    // An explicit argument still wins over whatever was published.
    let (_other, theirs) = temp_program("theirs");
    assert_eq!(installation("codex", Some(&theirs)).selected.as_deref(), Some(theirs.as_str()));
    forget_saved_paths();
    assert_eq!(super::saved_program_path("codex"), None);
}

/// Three different test programs — a self-installed copy, a Store bundle and
/// the person's own path — and every entry selects the same one of them.
#[test]
fn three_kinds_of_install_select_one_program_everywhere() {
    let (_a, own) = temp_program("自定义");
    let self_installed = "C://npm//node_modules//@openai//codex//vendor//x86_64-pc-windows-msvc//codex//codex.exe";
    let store = "C://WindowsApps//OpenAI.Codex//app//resources//codex.exe";
    let both = scan(&[(self_installed, SRC_FOLDER, true), (store, SRC_STORE, true)]);
    let found = resolve_codex(None, &both);
    assert_eq!(found.selected.as_deref(), Some(self_installed), "the self-installed CLI beats the Store bundle");
    assert_eq!(found.open_program, found.selected);
    assert_eq!(found.start_program, found.selected);
    assert!(found.candidates.iter().any(|candidate| candidate.source == SRC_STORE && candidate.usable), "the Store copy stays listed");

    let store_only = resolve_codex(None, &scan(&[(store, SRC_STORE, true)]));
    assert_eq!(store_only.selected.as_deref(), Some(store));
    assert_eq!(store_only.open_program, store_only.selected);
    assert_eq!(store_only.start_program, store_only.selected);

    let custom = resolve_codex(Some(&own), &both);
    assert_eq!(custom.selected.as_deref(), Some(own.as_str()));
    assert_eq!(custom.open_program, custom.selected);
    assert_eq!(custom.start_program, custom.selected);
    assert!(custom.candidates.iter().any(|candidate| candidate.source == SRC_FOLDER && candidate.usable));
}
