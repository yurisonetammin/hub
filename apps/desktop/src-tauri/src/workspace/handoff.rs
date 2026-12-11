//! Engine-neutral handoff bundle: goal, recent conclusions, and git state.

use std::path::Path;

pub fn bundle(goal: &str, notes: &[String], cwd: &Path, include_diff: bool) -> String {
    let status = super::git::git(cwd, &["status", "--short"]).unwrap_or_default();
    let diff = if include_diff { super::git::git(cwd, &["diff", "--stat"]).unwrap_or_default() } else { String::new() };
    let mut text = format!("Handoff from Agent HUD.\n\nGoal:\n{goal}\n\n");
    if !notes.is_empty() {
        text.push_str("Session messages:\n");
        for note in notes.iter().take(40) {
            text.push_str("- ");
            text.push_str(&note.chars().take(500).collect::<String>());
            text.push('\n');
        }
    }
    if !status.trim().is_empty() {
        text.push_str("\nGit status:\n");
        text.push_str(status.trim());
        text.push('\n');
    }
    if !diff.trim().is_empty() {
        text.push_str("\nDiff stat:\n");
        text.push_str(diff.trim());
        text.push('\n');
    }
    text
}

pub fn prompt_from(messages: &[String], cwd: &Path) -> String {
    let goal = messages.iter().find_map(|line| line.strip_prefix("user: ")).unwrap_or("Continue the current workbench task.");
    bundle(goal, messages, cwd, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_includes_the_goal_without_a_repository() {
        let text = bundle("Ship the parser", &["Kept the index untouched".into()], Path::new("."), false);
        assert!(text.contains("Ship the parser"));
        assert!(text.contains("Kept the index untouched"));
    }

    #[test]
    fn prompt_includes_the_original_session_messages() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = crate::workspace::store::Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let chat = store.create_chat(&room, "Codex", dir.path().to_str().unwrap(), "codex").unwrap();
        store.chat_message(&chat, "u1", "user", "Keep the parser", false).unwrap();
        store.chat_message(&chat, "a1", "assistant", "Parser kept", false).unwrap();
        let messages = store.transcript(&chat).unwrap();
        let text = prompt_from(&messages, dir.path());
        assert!(text.contains("Keep the parser"), "{text}");
        assert!(text.contains("Parser kept"), "{text}");
        assert!(text.contains("Session messages"), "{text}");
    }

    #[test]
    fn transcript_keeps_the_latest_messages_in_order_and_handoff_saves_the_model() {
        let dir = crate::test_support::TempDir::new().unwrap();
        let store = crate::workspace::store::Store::initialize(dir.path().join("ws.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let chat = store.create_chat(&room, "Codex", dir.path().to_str().unwrap(), "codex").unwrap();
        for index in 0..45 {
            store.chat_message(&chat, &format!("m{index}"), "user", &format!("message-{index}"), false).unwrap();
        }
        let messages = store.transcript(&chat).unwrap();
        assert_eq!(messages.len(), 40);
        assert!(messages[0].contains("message-5"), "{messages:?}");
        assert!(messages.last().unwrap().contains("message-44"), "{messages:?}");
        let created = store.create_chat(&room, "handoff-pi", dir.path().to_str().unwrap(), "pi").unwrap();
        store.save_chat_prefs(&created, Some("pi-model"), None, "workspace-write", "on-request").unwrap();
        store.set_handoff_from(&created, &chat).unwrap();
        let entry = store.chat(&created).unwrap();
        assert_eq!(entry.model.as_deref(), Some("pi-model"));
        assert_eq!(store.handoff_from(&created).unwrap().as_deref(), Some(chat.as_str()));
    }
}
