//! Engine-neutral handoff bundle: goal, recent conclusions, and git state.

use std::path::Path;

pub fn bundle(goal: &str, notes: &[String], cwd: &Path, include_diff: bool) -> String {
    let status = super::git::git(cwd, &["status", "--short"]).unwrap_or_default();
    let diff = if include_diff { super::git::git(cwd, &["diff", "--stat"]).unwrap_or_default() } else { String::new() };
    let mut text = format!("Handoff from Agent HUD.\n\nGoal:\n{goal}\n\n");
    if !notes.is_empty() {
        text.push_str("Recent conclusions:\n");
        for note in notes.iter().take(8) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_includes_the_goal_without_a_repository() {
        let text = bundle("Ship the parser", &["Kept the index untouched".into()], Path::new("."), false);
        assert!(text.contains("Ship the parser"));
        assert!(text.contains("Kept the index untouched"));
    }
}
