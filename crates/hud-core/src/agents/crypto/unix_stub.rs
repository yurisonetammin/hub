use std::path::{Path, PathBuf};

pub fn unseal_safe_storage(_app_data: &Path, app: &str, _encrypted: &[u8]) -> Result<String, String> {
    Err(format!("{app} DPAPI safeStorage decryption is only available on Windows."))
}

pub fn unseal_safe_storage_dir(
    _app_dir: &Path,
    label: &str,
    _encrypted: &[u8],
) -> Result<String, String> {
    Err(format!(
        "{label} DPAPI safeStorage decryption is only available on Windows."
    ))
}

pub fn read_generic_credential(_target: &str) -> Option<String> {
    None
}

pub fn find_installed_exe(_app_name: &str, _exe_name: &str) -> Option<PathBuf> {
    None
}

pub fn find_running_exe(_exe_name: &str) -> Option<PathBuf> {
    None
}

pub fn find_shortcut_exe(_exe_name: &str) -> Option<PathBuf> {
    None
}
