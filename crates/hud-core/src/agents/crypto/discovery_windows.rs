//! Windows executable discovery from running processes and `.lnk` shortcuts.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};

const MAX_LNK_BYTES: u64 = 128 * 1024;

struct HandleGuard(*mut core::ffi::c_void);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// Finds the full executable path of a currently running process named `exe_name`.
pub fn find_running_exe(exe_name: &str) -> Option<PathBuf> {
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap.is_null() {
        return None;
    }
    let _snap_guard = HandleGuard(snap);
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut ok = unsafe { Process32FirstW(snap, &mut entry) };
    while ok != 0 {
        let len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        if name.eq_ignore_ascii_case(exe_name) {
            if let Some(path) = query_process_image(entry.th32ProcessID) {
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        ok = unsafe { Process32NextW(snap, &mut entry) };
    }
    None
}

fn query_process_image(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc.is_null() {
        return None;
    }
    let _guard = HandleGuard(proc);
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut size) };
    if ok == 0 || size == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..size as usize],
    )))
}

/// Scans Desktop and Start Menu `.lnk` shortcuts for an installed target `exe_name`.
pub fn find_shortcut_exe(exe_name: &str) -> Option<PathBuf> {
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);
    find_named_shortcut_exe(stem, exe_name)
}

pub(crate) fn find_named_shortcut_exe(label: &str, exe_name: &str) -> Option<PathBuf> {
    let stem = label.to_ascii_lowercase();
    let exe_lower = exe_name.to_ascii_lowercase();

    let mut roots = Vec::new();
    for (var, tail) in [
        ("USERPROFILE", "Desktop"),
        ("PUBLIC", "Desktop"),
        ("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
        ("ProgramData", r"Microsoft\Windows\Start Menu\Programs"),
    ] {
        if let Some(base) = std::env::var_os(var) {
            let p = PathBuf::from(base).join(tail);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }

    let mut visited = HashSet::new();
    let mut links = Vec::new();
    for root in roots {
        collect_lnk_files(&root, 0, &stem, &mut visited, &mut links);
    }
    for lnk in links {
        if let Some(found) = extract_exe_from_lnk(&lnk, &exe_lower) {
            return Some(found);
        }
    }
    None
}

fn collect_lnk_files(
    dir: &Path,
    depth: usize,
    stem: &str,
    visited: &mut HashSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) {
    if depth > 2 || !visited.insert(dir.to_path_buf()) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_lnk_files(&p, depth + 1, stem, visited, out);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_ascii_lowercase().contains(stem))
        {
            out.push(p);
        }
    }
}

fn extract_exe_from_lnk(lnk: &Path, exe_lower: &str) -> Option<PathBuf> {
    let meta = fs::metadata(lnk).ok()?;
    if !meta.is_file() || meta.len() > MAX_LNK_BYTES {
        return None;
    }
    let bytes = fs::read(lnk).ok()?;
    extract_ascii_paths(&bytes, exe_lower)
        .into_iter()
        .chain(extract_utf16_paths(&bytes, exe_lower))
        .find(|candidate| candidate.is_file())
}

fn extract_ascii_paths(bytes: &[u8], exe_lower: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = bytes[i..].iter().position(|&b| !(0x20..0x7f).contains(&b)) {
            if let Ok(s) = std::str::from_utf8(&bytes[i..i + end]) {
                push_matching_windows_paths(s, exe_lower, &mut out);
            }
            i += end + 1;
        } else {
            if let Ok(s) = std::str::from_utf8(&bytes[i..]) {
                push_matching_windows_paths(s, exe_lower, &mut out);
            }
            break;
        }
    }
    out
}

fn extract_utf16_paths(bytes: &[u8], exe_lower: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for offset in [0usize, 1] {
        let mut units = Vec::new();
        for pair in bytes[offset..].as_chunks::<2>().0 {
            let u = u16::from_le_bytes([pair[0], pair[1]]);
            if (0x20..0x7f).contains(&u) || u >= 0xA0 {
                units.push(u);
            } else {
                if units.len() >= 10 {
                    let s = String::from_utf16_lossy(&units);
                    push_matching_windows_paths(&s, exe_lower, &mut out);
                }
                units.clear();
            }
        }
        if units.len() >= 10 {
            let s = String::from_utf16_lossy(&units);
            push_matching_windows_paths(&s, exe_lower, &mut out);
        }
    }
    out
}

fn push_matching_windows_paths(text: &str, exe_lower: &str, out: &mut Vec<PathBuf>) {
    let lower = text.to_ascii_lowercase();
    let Some(end_pos) = lower.find(exe_lower).map(|p| p + exe_lower.len()) else {
        return;
    };
    let slice = &text[..end_pos];
    let bytes = slice.as_bytes();
    for idx in 0..bytes.len().saturating_sub(2) {
        if bytes[idx].is_ascii_alphabetic()
            && bytes[idx + 1] == b':'
            && matches!(bytes[idx + 2], b'\\' | b'/')
        {
            out.push(PathBuf::from(&slice[idx..]));
        }
    }
}
