//! Claude Code's project trust, read from its settings, and the one entry
//! Agent HUD writes there: its own folder for isolated task workspaces.
use super::user_home;
use serde_json::{json, Value};
use std::{fs, io::{ErrorKind, Write}, path::{Path, PathBuf}};
use uuid::Uuid;

mod json_edit;
use json_edit::{apply, plan};

/// How a start's folder stands with Claude Code's project trust.
pub(super) enum Step {
    /// The folder, or a folder above it, is already trusted in the settings.
    Trusted,
    /// Agent HUD just recorded trust for its own isolated workspace.
    Recorded,
    /// Agent HUD never writes trust for a normal project: Claude Code's own
    /// dialog decides, and the note tells the person what to expect.
    OwnConfirmation(&'static str),
    /// Trust for the isolated workspace could not be recorded because the
    /// settings could not be read; the start fails rather than opening an
    /// unexplained dialog.
    Blocked(String),
}

/// Reads the folders Claude Code trusts and records the one entry Agent HUD
/// may write before a start from `folder`.
pub(super) fn before_start(directory: &Path, folder: &Path) -> Step {
    match settings_file() {
        Some(file) => step(directory, folder, &file),
        None => Step::OwnConfirmation("Claude Code's settings were not found; its own trust dialog decides."),
    }
}

fn step(directory: &Path, folder: &Path, file: &Path) -> Step {
    if is_isolated_workspace(directory, folder) {
        // Trust passes down: one entry for the workspace root covers every
        // task folder Agent HUD makes under it.
        let root = workspace_root(directory);
        return match record_trust(file, &root) {
            Ok(Recorded::Wrote) => Step::Recorded,
            Ok(Recorded::AlreadyTrusted) => Step::Trusted,
            Ok(Recorded::MissingSettings) => Step::OwnConfirmation("Claude Code's settings were not found, so accept its trust dialog once for Agent HUD's isolated workspace."),
            Err(reason) => Step::Blocked(format!("Could not record trust for Agent HUD's isolated workspace: {reason}")),
        };
    }
    match is_trusted(file, folder) {
        Some(true) => Step::Trusted,
        Some(false) => Step::OwnConfirmation("Claude Code is waiting for this folder's trust confirmation; accept its dialog to start working in this project."),
        None => Step::OwnConfirmation("Claude Code's trust for this folder is unknown; accept its dialog if it asks."),
    }
}

/// Agent HUD's isolated workspaces: the one folder it may trust, holding the
/// fresh folder made for each start without a project.
fn workspace_root(directory: &Path) -> PathBuf { directory.join("session-workspaces") }

/// A start folder Agent HUD created itself: the child of the workspace root.
fn is_isolated_workspace(directory: &Path, folder: &Path) -> bool {
    folder.parent() == Some(workspace_root(directory).as_path())
}

/// Claude Code's settings file, which also records the folders it trusts:
/// `~/.claude.json`, or `.claude.json` inside `CLAUDE_CONFIG_DIR`.
pub(super) fn settings_path(home: &Path, config_dir: Option<&Path>) -> PathBuf {
    match config_dir { Some(dir) => dir.join(".claude.json"), None => home.join(".claude.json") }
}

pub(super) fn settings_file() -> Option<PathBuf> {
    Some(settings_path(&user_home()?, std::env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from).as_deref()))
}

pub(super) fn is_trusted(file: &Path, folder: &Path) -> Option<bool> {
    let settings: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    Some(trusted_in(&settings, folder))
}

/// Whether Claude Code's `settings` trust `folder` or a folder above it;
/// accepted trust passes down to subfolders.
pub(super) fn trusted_in(settings: &Value, folder: &Path) -> bool {
    let Some(projects) = settings["projects"].as_object() else { return false; };
    folder.ancestors().any(|path| {
        let wanted = trust_key(path);
        projects.iter().any(|(key, project)| normalize_key(key) == wanted && project["hasTrustDialogAccepted"] == true)
    })
}

/// A folder as Claude Code names it in its settings on Windows: the path with
/// forward slashes (`C:/Users/me`), which is how it looks its own entries up.
pub(super) fn trust_key(folder: &Path) -> String {
    normalize_key(&folder.to_string_lossy())
}

/// The `\\?\` prefix a canonicalized path carries is dropped and a lone drive
/// letter is upper-cased; everything after it stays byte for byte, redundant
/// separators included, because Claude Code compares keys verbatim.
fn normalize_key(key: &str) -> String {
    let text = if let Some(unc) = key.strip_prefix(r"\\?\UNC\") { format!(r"\\{unc}") }
        else if let Some(drive) = key.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1) == Some(&b':')) { drive.to_owned() }
        else { key.to_owned() };
    let written = text.replace('\\', "/");
    if written.as_bytes().first().is_some_and(|letter| letter.is_ascii_alphabetic()) && written.as_bytes().get(1) == Some(&b':') {
        format!("{}{}", (written.as_bytes()[0] as char).to_ascii_uppercase(), &written[1..])
    } else { written }
}

#[derive(Debug)]
enum Recorded { Wrote, AlreadyTrusted, MissingSettings }

/// How many times a start re-reads settings that changed under it before it
/// leaves them to whoever is writing them.
const RACE_ROUNDS: usize = 4;

/// Marks `folder` trusted in the settings at `file`, the way accepting
/// Claude Code's trust prompt there would. Never creates the file, changes no
/// other entry, and writes only when the entry is missing or still refusing.
fn record_trust(file: &Path, folder: &Path) -> Result<Recorded, String> {
    record_trust_while(file, folder, &mut || {})
}

/// The same, with a seam for what happens between reading the settings and
/// replacing them: `between` stands in for Claude Code, or another start,
/// writing the file in that moment. A start never replaces settings it did
/// not read: a file that moved on is re-read and patched again from the new
/// bytes, so the other writer's fields and entries survive.
fn record_trust_while(file: &Path, folder: &Path, between: &mut dyn FnMut()) -> Result<Recorded, String> {
    for _ in 0..RACE_ROUNDS {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Recorded::MissingSettings),
            Err(error) => return Err(format!("Claude Code's settings could not be read ({error}).")),
        };
        let Some(patched) = trust_bytes(&bytes, folder)? else { return Ok(Recorded::AlreadyTrusted) };
        between();
        match write_beside(file, &patched, &bytes)? {
            Written::Replaced => return Ok(Recorded::Wrote),
            Written::Changed => continue,
        }
    }
    Err("Claude Code's settings kept changing while Agent HUD was updating them.".into())
}

/// The settings bytes after `folder` is trusted, or `None` when they already
/// say so. Settings that do not read as JSON are left alone.
fn trust_bytes(original: &[u8], folder: &Path) -> Result<Option<Vec<u8>>, String> {
    let unreadable = || "Claude Code's settings could not be read.".to_owned();
    let settings: Value = serde_json::from_slice(original).map_err(|_| unreadable())?;
    if trusted_in(&settings, folder) { return Ok(None); }
    let mut expected = settings.clone();
    with_trust(&mut expected, folder).ok_or_else(unreadable)?;
    let text = std::str::from_utf8(original).map_err(|_| unreadable())?;
    let entry = serde_json::to_string(&trusted_entry()).map_err(|_| unreadable())?;
    let edit = plan(text, &trust_key(folder), &entry).ok_or_else(unreadable)?;
    let patched = apply(text, &edit);
    // The edit must read back as exactly the value asked for.
    if serde_json::from_slice::<Value>(&patched).map_err(|_| unreadable())? != expected { return Err(unreadable()); }
    Ok(Some(patched))
}

/// Mirrors the patch on values: the one entry gains `hasTrustDialogAccepted`,
/// and a missing entry or `projects` object is created for it.
fn with_trust(settings: &mut Value, folder: &Path) -> Option<()> {
    let projects = settings.as_object_mut()?.entry("projects").or_insert_with(|| json!({})).as_object_mut()?;
    let entry = projects.entry(trust_key(folder)).or_insert_with(trusted_entry);
    entry.as_object_mut()?.insert("hasTrustDialogAccepted".into(), json!(true));
    Some(())
}

/// The entry Claude Code writes when its trust prompt is accepted.
fn trusted_entry() -> Value {
    json!({"allowedTools":[],"mcpContextUris":[],"enabledMcpjsonServers":[],"disabledMcpjsonServers":[],
        "hasClaudeMdExternalIncludesApproved":false,"hasClaudeMdExternalIncludesWarningShown":false,
        "hasTrustDialogAccepted":true})
}

enum Written { Replaced, Changed }

/// Replaces `file` through a temporary file beside it and a rename, so the
/// settings keep their bytes elsewhere and their permissions. The temporary
/// file takes the settings file's own attributes and access list, and the
/// rename only happens while the file is still the one the patch was made
/// from.
fn write_beside(file: &Path, bytes: &[u8], original: &[u8]) -> Result<Written, String> {
    let name = file.file_name().and_then(|name| name.to_str()).ok_or("Claude Code's settings file has no usable name.")?;
    let parent = file.parent().ok_or("Claude Code's settings file has no folder.")?;
    let permissions = match fs::metadata(file) {
        Ok(meta) => meta.permissions(),
        // Removed while Agent HUD was patching: the next round reports it.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Written::Changed),
        Err(error) => return Err(format!("Claude Code's settings could not be read ({error}).")),
    };
    if permissions.readonly() {
        return Err("Claude Code's settings are read-only, so Agent HUD left them alone.".into());
    }
    let temporary = parent.join(format!(".{name}.agent-hud-{}", Uuid::new_v4().simple()));
    let result = (|| -> std::io::Result<Written> {
        let mut handle = fs::File::create(&temporary)?;
        handle.write_all(bytes)?;
        handle.sync_all()?;
        drop(handle);
        fs::set_permissions(&temporary, permissions.clone())?;
        keep_access(file, &temporary);
        if fs::read(file).ok().as_deref() != Some(original) { return Ok(Written::Changed); }
        fs::rename(&temporary, file)?;
        Ok(Written::Replaced)
    })();
    if !matches!(result, Ok(Written::Replaced)) { let _ = fs::remove_file(&temporary); }
    result.map_err(|error| format!("Claude Code's settings could not be updated ({error})."))
}

/// Gives the temporary file the settings file's own access list, so replacing
/// it neither widens nor narrows who may read it: the list and whether it is
/// protected from inheritance both come from the file being replaced. Best
/// effort: the rename still happens when the list cannot be copied.
fn keep_access(from: &Path, to: &Path) {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorControl, ACL, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED, UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SetNamedSecurityInfoW, SE_FILE_OBJECT};
    let source = wide(from.as_os_str());
    let target = wide(to.as_os_str());
    unsafe {
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let read = GetNamedSecurityInfoW(
            source.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut descriptor,
        );
        if read != 0 || dacl.is_null() { return; }
        let (mut control, mut revision) = (0u16, 0u32);
        let inherited = if GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) == 0
            || control & SE_DACL_PROTECTED == 0
        {
            UNPROTECTED_DACL_SECURITY_INFORMATION
        } else {
            PROTECTED_DACL_SECURITY_INFORMATION
        };
        SetNamedSecurityInfoW(
            target.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | inherited,
            std::ptr::null_mut(), std::ptr::null_mut(), dacl, std::ptr::null_mut(),
        );
        LocalFree(descriptor);
    }
}

fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn settings(temp: &TempDir, bytes: &[u8]) -> PathBuf {
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let file = settings_path(&home, None);
        fs::write(&file, bytes).unwrap();
        file
    }

    fn workspace(temp: &TempDir) -> PathBuf {
        let root = temp.path().join("data").join("session-workspaces");
        let folder = root.join("m-abc123");
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn claude_keeps_its_settings_in_the_home_or_its_config_dir() {
        let home = Path::new(r"C:\Users\me");
        assert_eq!(settings_path(home, None), home.join(".claude.json"));
        let custom = Path::new(r"D:\claude config");
        assert_eq!(settings_path(home, Some(custom)), custom.join(".claude.json"));
    }

    #[test]
    fn keys_are_claude_code_forward_slashes_with_the_drive_letter_fixed() {
        assert_eq!(trust_key(Path::new(r"C:\Users\me")), "C:/Users/me");
        // Only the drive letter is repaired; path text stays as written.
        assert_eq!(trust_key(Path::new(r"c:\users\me")), "C:/users/me");
        // The verbatim prefix a canonicalized path carries is dropped.
        assert_eq!(trust_key(Path::new(r"\\?\C:\My Dir\中文 目录")), "C:/My Dir/中文 目录");
        assert_eq!(trust_key(Path::new(r"\\?\UNC\server\share\dir")), "//server/share/dir");
    }

    #[test]
    fn settings_keys_are_matched_by_the_same_name() {
        let settings = serde_json::from_slice::<Value>(br#"{"projects": {"c:/Users/me": {"hasTrustDialogAccepted": true}}}"#).unwrap();
        assert!(trusted_in(&settings, Path::new(r"C:\Users\me")));
        assert!(trusted_in(&settings, Path::new(r"C:\Users\me\project")));
        assert!(!trusted_in(&settings, Path::new(r"C:\Users\other")));
        // Path text beyond the drive letter must match verbatim.
        let settings: Value = serde_json::from_slice(br#"{"projects": {"C:/Users/me": {"hasTrustDialogAccepted": true}}}"#).unwrap();
        assert!(!trusted_in(&settings, Path::new(r"C:\users\me")));
    }

    #[test]
    fn an_ancestor_passes_its_trust_down() {
        let settings: Value = serde_json::from_slice(br#"{"projects": {"C:/Users/me": {"hasTrustDialogAccepted": true}}}"#).unwrap();
        assert!(trusted_in(&settings, Path::new(r"C:\Users\me\project\deep")));
        assert!(!trusted_in(&settings, Path::new(r"C:\Users\other")));
    }

    #[test]
    fn a_normal_project_is_reported_and_never_written() {
        let temp = TempDir::new().unwrap();
        let file = settings(&temp, br#"{"numStartups": 28, "projects": {"C:/elsewhere": {"hasTrustDialogAccepted": true}}}"#);
        let before = fs::read(&file).unwrap();
        let folder = temp.path().join("project folder");
        fs::create_dir_all(&folder).unwrap();
        let Step::OwnConfirmation(note) = step(temp.path(), &folder, &file) else { panic!("expected the client's own confirmation") };
        assert!(note.contains("trust confirmation"), "{note}");
        assert_eq!(fs::read(&file).unwrap(), before);
    }

    #[test]
    fn an_ancestor_of_a_normal_project_counts_as_trusted() {
        let temp = TempDir::new().unwrap();
        let folder = temp.path().join("trusted").join("deep");
        fs::create_dir_all(&folder).unwrap();
        let key = serde_json::to_string(&trust_key(&temp.path().join("trusted"))).unwrap();
        let file = settings(&temp, format!(r#"{{"projects": {{ {key}: {{"hasTrustDialogAccepted": true}}}} }}"#).as_bytes());
        assert!(matches!(step(temp.path(), &folder, &file), Step::Trusted));
    }

    #[test]
    fn the_workspace_root_is_trusted_once_and_only_its_entry_changes() {
        let temp = TempDir::new().unwrap();
        let folder = workspace(&temp);
        let root = folder.parent().unwrap().to_path_buf();
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let file = settings_path(&home, None);
        fs::write(&file, "{\n  \"numStartups\": 28,\n  \"autoUpdates\": false\n}").unwrap();
        assert!(matches!(record_trust(&file, &root), Ok(Recorded::Wrote)));
        let after_first = fs::read(&file).unwrap();
        let after: Value = serde_json::from_slice(&after_first).unwrap();
        assert_eq!(after["numStartups"], 28);
        // Exactly one new entry, keyed by the workspace root; the task folder
        // itself never gets one.
        assert_eq!(after["projects"].as_object().unwrap().len(), 1);
        assert_eq!(after["projects"][&trust_key(&root)]["hasTrustDialogAccepted"], true);

        // Another start in a different workspace finds the root trusted and
        // writes nothing.
        let second = root.join("m-def456");
        fs::create_dir_all(&second).unwrap();
        assert!(matches!(step(temp.path(), &second, &file), Step::Trusted));
        assert_eq!(fs::read(&file).unwrap(), after_first);
        let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(after["projects"].as_object().unwrap().len(), 1);

        // A root already trusted through an ancestor above it is left alone too.
        let above = serde_json::to_string(&trust_key(root.parent().unwrap())).unwrap();
        fs::write(&file, format!(r#"{{"projects": {{ {above}: {{"hasTrustDialogAccepted": true}}}} }}"#)).unwrap();
        assert!(matches!(record_trust(&file, &root), Ok(Recorded::AlreadyTrusted)));
        assert_eq!(fs::read(&file).unwrap(), format!(r#"{{"projects": {{ {above}: {{"hasTrustDialogAccepted": true}}}} }}"#).into_bytes());
    }

    #[test]
    fn a_missing_settings_file_is_reported_and_not_created() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let file = temp.path().join("home").join(".claude.json");
        assert!(matches!(record_trust(&file, &root), Ok(Recorded::MissingSettings)));
        assert!(!file.exists());
    }

    #[test]
    fn settings_that_do_not_read_are_left_alone() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        for broken in [br#"{"projects": {"#.as_slice(), b"not json at all", b"[]", br#"{"projects": 3}"#] {
            let file = settings(&temp, broken);
            if let Err(reason) = record_trust(&file, &root) {
                assert!(reason.contains("could not be read"), "{reason}");
            } else { panic!("expected a refusal of unreadable settings"); }
            assert_eq!(fs::read(&file).unwrap(), broken);
        }
    }

    #[test]
    fn the_edit_touches_only_its_own_entry() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let key = serde_json::to_string(&trust_key(&root)).unwrap();
        // Claude Code's own order, not alphabetical.
        let before = format!("{{\n  \"numStartups\": 28,\n  \"projects\": {{\n    {key}: {{\n      \"hasTrustDialogAccepted\": false\n    }}\n  }},\n  \"autoUpdates\": false\n}}\n");
        let file = settings(&temp, before.as_bytes());
        assert!(matches!(record_trust(&file, &root), Ok(Recorded::Wrote)));
        assert_eq!(fs::read_to_string(&file).unwrap(), before.replace("\"hasTrustDialogAccepted\": false", "\"hasTrustDialogAccepted\": true"));
    }

    #[test]
    fn an_existing_entry_keeps_what_claude_code_wrote() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let key = trust_key(&root);
        let file = settings(&temp, &serde_json::to_vec(&serde_json::json!({
            "numStartups": 28,
            "projects": {
                "C:/elsewhere": {"hasTrustDialogAccepted": true},
                key.clone(): {"hasTrustDialogAccepted": false, "allowedTools": ["Bash"], "lastCost": 1.5},
            },
        })).unwrap());
        record_trust(&file, &root).unwrap();
        let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(after["numStartups"], 28);
        assert_eq!(after["projects"]["C:/elsewhere"], serde_json::json!({"hasTrustDialogAccepted": true}));
        assert_eq!(after["projects"][&key], serde_json::json!({
            "hasTrustDialogAccepted": true, "allowedTools": ["Bash"], "lastCost": 1.5,
        }));
    }

    #[test]
    fn spaces_and_chinese_survive_the_round_trip() {
        let temp = TempDir::new().unwrap();
        let folder = temp.path().join("project 中文 空间");
        fs::create_dir_all(&folder).unwrap();
        let file = settings(&temp, br#"{"numStartups": 1}"#);
        assert!(matches!(record_trust(&file, &folder), Ok(Recorded::Wrote)));
        let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(after["projects"][&trust_key(&folder)]["hasTrustDialogAccepted"], true);
    }

    #[test]
    fn a_workspace_without_the_settings_file_still_starts_with_a_note() {
        let temp = TempDir::new().unwrap();
        let folder = workspace(&temp);
        let file = temp.path().join("home").join(".claude.json");
        assert!(matches!(step(temp.path(), &folder, &file), Step::OwnConfirmation(_)));
    }

    /// Claude Code writes its own settings while Agent HUD is patching them:
    /// that update is kept, and the trust entry is added on top of it.
    #[test]
    fn settings_written_in_the_meantime_keep_their_update() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let file = settings(&temp, br#"{"numStartups": 28}"#);
        let mut once = true;
        let recorded = record_trust_while(&file, &root, &mut || {
            if !once { return; }
            once = false;
            fs::write(&file, br#"{"numStartups": 29, "projects": {"C:/elsewhere": {"hasTrustDialogAccepted": true, "lastCost": 1.5}}}"#).unwrap();
        }).unwrap();
        assert!(matches!(recorded, Recorded::Wrote));
        let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(after["numStartups"], 29, "the other writer's field survives");
        assert_eq!(after["projects"]["C:/elsewhere"], serde_json::json!({"hasTrustDialogAccepted": true, "lastCost": 1.5}));
        assert_eq!(after["projects"][&trust_key(&root)]["hasTrustDialogAccepted"], true);
    }

    /// Settings removed while Agent HUD was patching them are reported as
    /// missing, and are never brought back by the patch.
    #[test]
    fn settings_removed_in_the_meantime_are_reported_as_missing() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let file = settings(&temp, br#"{"numStartups": 28}"#);
        let mut once = true;
        let recorded = record_trust_while(&file, &root, &mut || {
            if !once { return; }
            once = false;
            fs::remove_file(&file).unwrap();
        }).unwrap();
        assert!(matches!(recorded, Recorded::MissingSettings));
        assert!(!file.exists(), "Agent HUD never creates the settings file");
        assert!(leftovers(&file).is_empty());
    }

    /// A file that is rewritten before every attempt is left to its writer
    /// rather than replaced with a patch made from bytes that are gone.
    #[test]
    fn settings_that_keep_changing_are_left_to_their_writer() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let file = settings(&temp, br#"{"numStartups": 0}"#);
        let mut rounds = 0;
        let result = record_trust_while(&file, &root, &mut || {
            rounds += 1;
            fs::write(&file, format!(r#"{{"numStartups": {rounds}}}"#).as_bytes()).unwrap();
        });
        let reason = result.expect_err("settings that never settle are refused");
        assert!(reason.contains("kept changing"), "{reason}");
        assert_eq!(rounds, RACE_ROUNDS, "every round was retried from the new bytes");
        let after: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(after["numStartups"], rounds as u64);
        assert!(after.get("projects").is_none(), "Agent HUD wrote nothing into a file it could not settle");
    }

    /// The replacement keeps the settings file's own access list, so a file
    /// whose list was tightened does not fall back to the folder's.
    #[test]
    fn the_settings_file_keeps_its_own_access_list() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let file = settings_path(&home, None);
        {
            let mut handle = hud_platform_win::acl::private_file(&file, true).unwrap();
            handle.write_all(br#"{"numStartups": 28}"#).unwrap();
        }
        let plain = home.join("plain.json");
        fs::write(&plain, br#"{"numStartups": 28}"#).unwrap();
        let before = access_list(&file).expect("the fixture has an access list");
        assert_ne!(access_list(&plain), Some(before.clone()), "the fixture is tighter than a plain file");
        assert!(matches!(record_trust(&file, &root), Ok(Recorded::Wrote)));
        assert_eq!(access_list(&file), Some(before), "the replacement keeps that access list");
        assert!(!fs::metadata(&file).unwrap().permissions().readonly());
        assert!(leftovers(&file).is_empty(), "no temporary file is left beside the settings");
    }

    /// The file's own DACL, byte for byte, or `None` when it cannot be read.
    fn access_list(path: &Path) -> Option<Vec<u8>> {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
        use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        let source = wide(path.as_os_str());
        unsafe {
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            let status = GetNamedSecurityInfoW(
                source.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut descriptor,
            );
            if status != 0 || dacl.is_null() { return None; }
            let bytes = std::slice::from_raw_parts(dacl.cast::<u8>(), usize::from((*dacl).AclSize)).to_vec();
            LocalFree(descriptor);
            Some(bytes)
        }
    }

    #[test]
    fn read_only_settings_are_reported_and_left_alone() {
        let temp = TempDir::new().unwrap();
        let root = workspace(&temp).parent().unwrap().to_path_buf();
        let file = settings(&temp, br#"{"numStartups": 28}"#);
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        let reason = record_trust(&file, &root).expect_err("read-only settings are refused");
        assert!(reason.contains("read-only"), "{reason}");
        assert_eq!(fs::read(&file).unwrap(), br#"{"numStartups": 28}"#);
        assert!(leftovers(&file).is_empty());
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        {
            permissions.set_readonly(false);
        }
        fs::set_permissions(&file, permissions).unwrap();
    }

    /// Temporary files Agent HUD left beside the settings file.
    fn leftovers(file: &Path) -> Vec<String> {
        fs::read_dir(file.parent().unwrap()).into_iter().flatten().flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".agent-hud-"))
            .collect()
    }
}
