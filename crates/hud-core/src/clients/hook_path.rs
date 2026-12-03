use std::path::{Path, PathBuf};

/// Prefers an existing helper, and otherwise reports the install-sibling path
/// so the settings page can show that the packaged hook is missing.
pub fn resolve_hook_exe() -> PathBuf {
    let current = std::env::current_exe().ok();
    let mut candidates = Vec::new();
    if let Some(path) = current.as_ref().and_then(|path| path.parent()) {
        candidates.push(path.join("agent-hud-hook.exe"));
        candidates.push(path.join("agent-hud-hook-x86_64-pc-windows-msvc.exe"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("bin").join("agent-hud-hook.exe"));
        candidates.push(cwd.join("target").join("debug").join("agent-hud-hook.exe"));
        candidates.push(cwd.join("target").join("release").join("agent-hud-hook.exe"));
    }
    first_existing(&candidates).unwrap_or_else(|| {
        preferred_install_path(current.as_ref().and_then(|path| path.parent()).unwrap_or(Path::new(".")))
    })
}

pub fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| path.is_file()).cloned()
}

pub fn preferred_install_path(install_dir: &Path) -> PathBuf {
    install_dir.join("agent-hud-hook.exe")
}
