//! The Windows `agy` entry probe: what is found, where it was looked for,
//! and the reason given for each state.
//!
//! Every program here is a file made by the test. No real Antigravity
//! install is used, and none is claimed.
use super::*;
use std::fs;

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// Writes a program of `name` whose first bytes are `head`.
fn program(folder: &Path, name: &str, head: &[u8]) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, head).unwrap();
    path
}

fn env_with(folders: &[&Path]) -> Env {
    Env {
        path_dirs: folders.iter().map(|f| (*f).to_owned()).collect(),
        ..Env::default()
    }
}

fn versions(version: &'static str) -> impl Fn(&Path) -> Option<String> {
    move |_| Some(version.to_owned())
}

#[test]
fn nothing_installed_says_where_it_looked() {
    let root = dir();
    let empty = root.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let report = probe(&env_with(&[&empty]), &versions("1.5.24"));
    assert!(report.entries.is_empty());
    assert_eq!(report.command_line, None);
    assert_eq!(report.ide_launcher, None);
    // Every name in the folder was looked at, found or not.
    for name in NAMES {
        assert!(report.checked.contains(&empty.join(name)), "{name}");
    }
    let state = state(&report, &Facts::default());
    assert_eq!(state, State::NotInstalled);
    assert!(!state.ready());
    let words = reason(&state, &report);
    assert!(words.contains("No Antigravity command line"), "{words}");
    // The folder and each of the four names in it were looked at.
    assert!(words.contains("5 places checked"), "{words}");
}

#[test]
fn the_ides_launcher_is_never_the_command_line() {
    let root = dir();
    let bin = root.path().join("ide/bin");
    let launcher = program(&bin, "agy.cmd", b"@echo off\r\n");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    assert_eq!(report.command_line, None);
    assert_eq!(report.ide_launcher.as_ref().map(|e| e.path.clone()), Some(launcher.clone()));
    assert_eq!(report.ide_launcher.as_ref().unwrap().kind, EntryKind::IdeLauncher);
    // The launcher is reported, and it is still no command line.
    let state = state(&report, &Facts::default());
    assert_eq!(state, State::NotInstalled);
    let words = reason(&state, &report);
    assert!(words.contains("IDE launcher"), "{words}");
    assert!(words.contains(&launcher.display().to_string()), "{words}");
}

#[test]
fn a_launcher_found_first_does_not_hide_the_command_line() {
    let root = dir();
    let ide = root.path().join("ide/bin");
    let cli = root.path().join("cli/bin");
    program(&ide, "agy.cmd", b"@echo off\r\n");
    let command = program(&cli, "agy.exe", b"MZ\x90\x00");
    let mut env = env_with(&[&ide, &cli]);
    env.homes = vec![root.path().join("home")];
    let report = probe(&env, &versions("1.5.24"));
    assert_eq!(report.command_line.as_ref().map(|e| e.path.clone()), Some(command.clone()));
    assert_eq!(report.command_line.as_ref().unwrap().source, Source::Path);
    assert_eq!(report.command_line.as_ref().unwrap().version.as_deref(), Some("1.5.24"));
    assert!(report.ide_launcher.is_some());
    assert_eq!(report.entries.len(), 2);
}

#[test]
fn a_program_named_agy_that_is_no_executable_is_not_the_command_line() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"#!/usr/bin/env node\n");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    assert_eq!(report.command_line, None);
    assert_eq!(report.entries[0].kind, EntryKind::Unknown);
    assert_eq!(state(&report, &Facts::default()), State::NotInstalled);
}

#[test]
fn each_source_is_recorded_and_the_person_named_path_comes_first() {
    let root = dir();
    let home = root.path().join("home");
    let local = root.path().join("local");
    let files = root.path().join("files");
    let named = program(&root.path().join("mine"), "agy.exe", b"MZ");
    program(&home.join(".local/bin"), "agy.exe", b"MZ");
    program(&local.join("Programs/Antigravity/bin"), "agy.exe", b"MZ");
    program(&files.join("Antigravity/bin"), "agy.exe", b"MZ");
    program(&root.path().join("onpath"), "agy.exe", b"MZ");
    let env = Env {
        manual: Some(named.clone()),
        homes: vec![home],
        local_appdata: Some(local),
        program_files: Some(files),
        path_dirs: vec![root.path().join("onpath")],
        running: Vec::new(),
    };
    let report = probe(&env, &versions("1.5.24"));
    assert_eq!(report.command_line.as_ref().map(|e| e.path.clone()), Some(named));
    assert_eq!(report.command_line.as_ref().unwrap().source, Source::Manual);
    let sources: Vec<Source> = report.entries.iter().map(|e| e.source).collect();
    for source in [
        Source::Manual,
        Source::UserBin,
        Source::LocalPrograms,
        Source::ProgramFiles,
        Source::Path,
    ] {
        assert!(sources.contains(&source), "{source:?} in {sources:?}");
    }
    assert_eq!(report.entries.len(), 5, "{:?}", report.entries);
}

#[test]
fn a_running_process_is_where_it_was_found() {
    let root = dir();
    let running = program(&root.path().join("anywhere"), "agy.exe", b"MZ");
    let env = Env { running: vec![running.clone()], ..Env::default() };
    let report = probe(&env, &versions("1.5.24"));
    assert_eq!(report.command_line.as_ref().unwrap().source, Source::RunningProcess);
    assert_eq!(report.command_line.as_ref().unwrap().path, running);
}

#[test]
fn an_old_command_line_is_told_so_and_never_driven() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.20"));
    let state = state(&report, &Facts::default());
    assert!(matches!(state, State::OldVersion(_)), "{state:?}");
    assert!(!state.ready());
    let words = reason(&state, &report);
    assert!(words.starts_with("Antigravity CLI 1.5.20 is older than 1.5.22"), "{words}");
}

#[test]
fn a_version_that_cannot_be_read_is_not_taken_as_new_enough() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &|_| None);
    assert_eq!(report.command_line.as_ref().unwrap().version, None);
    let state = state(&report, &Facts::default());
    assert_eq!(state, State::UnknownVersion);
    assert!(!state.ready());
    assert!(reason(&state, &report).contains("could not be read"));
}

#[test]
fn the_servers_own_version_is_what_counts_when_one_was_started() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts {
        server_version: Some("1.5.19".to_owned()),
        sign_in: SignIn::SignedIn,
        running: true,
        awaiting_approval: false,
    };
    assert!(matches!(state(&report, &facts), State::OldVersion(_)));
}

#[test]
fn not_signed_in_names_the_command_that_signs_in() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts { sign_in: SignIn::NotSignedIn, running: true, ..Facts::default() };
    let state = state(&report, &facts);
    assert_eq!(state, State::NotSignedIn);
    assert!(!state.ready());
    let words = reason(&state, &report);
    assert!(words.contains("`agy acp --app-data-dir antigravity-agent-hud --login`"), "{words}");
}

#[test]
fn an_unknown_sign_in_is_not_a_signed_in_one() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts { running: true, ..Facts::default() };
    assert_eq!(facts.sign_in, SignIn::Unknown);
    // Nothing was asked, so nothing is claimed: the state is not Ready.
    let state = state(&report, &facts);
    assert_eq!(state, State::SignInUnknown);
    assert!(!state.ready());
    assert!(reason(&state, &report).contains("Nobody has asked"));
}

#[test]
fn a_signed_in_command_line_that_runs_is_ready() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts { sign_in: SignIn::SignedIn, running: true, ..Facts::default() };
    let state = state(&report, &facts);
    assert_eq!(state, State::Ready);
    assert!(state.ready());
}

#[test]
fn not_started_blocks_nothing_and_says_so() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts { sign_in: SignIn::SignedIn, running: false, ..Facts::default() };
    let state = state(&report, &facts);
    assert_eq!(state, State::NotStarted);
    assert!(state.ready());
    let words = reason(&state, &report);
    assert!(words.contains("starts `agy acp --app-data-dir antigravity-agent-hud` itself"), "{words}");
}

#[test]
fn a_turn_that_waits_for_the_person_is_said_so() {
    let root = dir();
    let bin = root.path().join("bin");
    program(&bin, "agy.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    let facts = Facts {
        sign_in: SignIn::SignedIn,
        running: true,
        awaiting_approval: true,
        ..Facts::default()
    };
    let state = state(&report, &facts);
    assert_eq!(state, State::AwaitingApproval);
    assert!(state.ready());
    assert!(reason(&state, &report).contains("waiting for an answer"));
}

#[test]
fn a_version_is_read_out_of_what_a_program_prints() {
    assert_eq!(version_in("1.5.24\n").as_deref(), Some("1.5.24"));
    assert_eq!(version_in("agy version 1.5.22 (abc)").as_deref(), Some("1.5.22"));
    assert_eq!(version_in("v2.0.1").as_deref(), Some("2.0.1"));
    assert_eq!(version_in("1.5").as_deref(), None);
    assert_eq!(version_in("no version here"), None);
    assert_eq!(version_in(""), None);
}

#[test]
fn a_desktop_app_is_neither_the_command_line_nor_the_launcher() {
    let root = dir();
    let bin = root.path().join("bin");
    let desktop = program(&bin, "antigravity.exe", b"MZ");
    let report = probe(&env_with(&[&bin]), &versions("1.5.24"));
    assert_eq!(report.command_line, None);
    assert_eq!(report.ide_launcher, None);
    assert_eq!(report.entries[0].kind, EntryKind::Desktop);
    assert_eq!(report.entries[0].path, desktop);
}

/// What this computer really has. Ignored by default: it reads the disk and
/// starts `agy --version`, so it is evidence for a report, not a check that
/// a build must pass. Run it with
/// `cargo test -p hud-core --locked antigravity -- --ignored --nocapture`.
#[test]
#[ignore = "reads this computer's disk and runs agy --version"]
fn what_this_computer_really_has() {
    let ctx = crate::agents::types::ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis());
    let env = Env::from_scan(&ctx);
    let report = probe(&env, &read_version);
    println!("checked {} places", report.checked.len());
    for entry in &report.entries {
        println!(
            "  {:?} {:?} from {:?}, version {:?}",
            entry.kind, entry.path, entry.source, entry.version
        );
    }
    println!("command line: {:?}", report.command_line);
    println!("ide launcher: {:?}", report.ide_launcher);
    let facts = Facts::default();
    let state = state(&report, &facts);
    println!("state: {state:?}");
    println!("reason: {}", reason(&state, &report));
}
