//! Lightweight evidence that a person has an interactive Agent open.
//! Sampling never starts a client, and it does not read command lines or window text.

use hud_core::AgentKind;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct ProcessSight {
    pub pid: u32,
    pub image: String,
    pub parent_image: String,
    pub creation: u64,
    pub main_window: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveInstance {
    pub agent: AgentKind,
    pub client_id: &'static str,
    pub instance_id: String,
    pub generation: u64,
}

const TERMINALS: &[&str] = &[
    "windowsterminal.exe", "wt.exe", "cmd.exe", "powershell.exe", "pwsh.exe", "conhost.exe",
];

pub fn classify(sights: &[ProcessSight]) -> Vec<LiveInstance> {
    let mut live = Vec::new();
    for sight in sights {
        let Some((agent, client_id)) = identity(sight) else { continue };
        live.push(LiveInstance {
            agent,
            client_id,
            instance_id: format!("{client_id}:{}", sight.pid),
            generation: sight.creation,
        });
    }
    live
}

fn identity(sight: &ProcessSight) -> Option<(AgentKind, &'static str)> {
    let image = sight.image.to_ascii_lowercase();
    let parent = sight.parent_image.to_ascii_lowercase();
    if image.contains("antigravity") || parent.contains("antigravity") {
        return None;
    }
    if parent.starts_with("agent-hud") || parent.starts_with("agent_hud") {
        return None;
    }
    let terminal = TERMINALS.contains(&parent.as_str());
    match image.as_str() {
        "codex.exe" | "openai.codex.exe" if terminal => Some((AgentKind::Codex, "codex")),
        "codex.exe" | "openai.codex.exe" if sight.main_window => Some((AgentKind::Codex, "codex-desktop")),
        "claude.exe" if terminal => Some((AgentKind::ClaudeCode, "claude")),
        "claude.exe" if sight.main_window => Some((AgentKind::ClaudeCode, "claude-desktop")),
        _ => None,
    }
}

pub fn sample() -> Result<Vec<LiveInstance>, String> {
    let processes = snapshot_processes()?;
    let windows = window_pids();
    let names: HashMap<u32, String> = processes.iter().map(|row| (row.pid, row.image.clone())).collect();
    let sights = processes.into_iter().map(|row| {
        let parent_image = names.get(&row.parent_pid).cloned().unwrap_or_default();
        ProcessSight {
            pid: row.pid,
            image: row.image,
            parent_image,
            creation: creation_of(row.pid).unwrap_or(row.pid as u64),
            main_window: windows.contains(&row.pid),
        }
    }).collect::<Vec<_>>();
    Ok(classify(&sights))
}

struct RawProcess {
    pid: u32,
    parent_pid: u32,
    image: String,
}

fn snapshot_processes() -> Result<Vec<RawProcess>, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE {
                return Err("Process snapshot failed.".into());
            }
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..std::mem::zeroed()
            };
            let mut rows = Vec::new();
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    rows.push(RawProcess {
                        pid: entry.th32ProcessID,
                        parent_pid: entry.th32ParentProcessID,
                        image: String::from_utf16_lossy(&entry.szExeFile[..len]),
                    });
                    if Process32NextW(snap, &mut entry) == 0 { break; }
                }
            }
            CloseHandle(snap);
            Ok(rows)
        }
    }
    #[cfg(not(windows))]
    {
        Err("Instance sampling is only implemented for Windows.".into())
    }
}

fn window_pids() -> HashSet<u32> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowLongW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
            WS_EX_TOOLWINDOW,
        };
        unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let pids = &mut *(lparam as *mut HashSet<u32>);
            let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
            if !tool && (IsWindowVisible(hwnd) != 0 || IsIconic(hwnd) != 0) {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != 0 { pids.insert(pid); }
            }
            TRUE
        }
        let mut pids = HashSet::new();
        unsafe { EnumWindows(Some(each), &mut pids as *mut HashSet<u32> as LPARAM); }
        pids
    }
    #[cfg(not(windows))]
    HashSet::new()
}

fn creation_of(pid: u32) -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() { return None; }
            let mut created = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let mut unused = created;
            let ok = GetProcessTimes(handle, &mut created, &mut unused, &mut unused, &mut unused);
            CloseHandle(handle);
            if ok == 0 { return None; }
            Some(((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight(image: &str, parent: &str, window: bool, pid: u32) -> ProcessSight {
        ProcessSight { pid, image: image.into(), parent_image: parent.into(), creation: 9, main_window: window }
    }

    #[test]
    fn only_interactive_codex_and_claude_become_instances() {
        let live = classify(&[
            sight("Codex.exe", "explorer.exe", true, 1),
            sight("codex.exe", "WindowsTerminal.exe", false, 2),
            sight("codex.exe", "agent-hud.exe", false, 3),
            sight("claude.exe", "pwsh.exe", false, 4),
            sight("Claude.exe", "explorer.exe", true, 5),
            sight("Antigravity.exe", "explorer.exe", true, 6),
            sight("node.exe", "Code.exe", true, 7),
            sight("Codex.exe", "explorer.exe", false, 8),
        ]);
        let ids: Vec<_> = live.iter().map(|item| item.client_id).collect();
        assert_eq!(ids, vec!["codex-desktop", "codex", "claude", "claude-desktop"]);
        assert!(live.iter().all(|item| item.agent == AgentKind::Codex || item.agent == AgentKind::ClaudeCode));
    }
}
