use hud_core::{agents::registry, AgentKind};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, BOOL, HWND, LPARAM, TRUE},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    },
    UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_MENU,
    },
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetWindowLongW,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, GWL_EXSTYLE,
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE,
        SW_SHOW, WS_EX_TOPMOST,
    },
};

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
}

#[cfg(windows)]
pub fn snapshot_processes() -> Vec<ProcessEntry> {
    let mut result = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return result;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..std::mem::zeroed()
        };
        if Process32FirstW(snap, &mut entry) == TRUE {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                result.push(ProcessEntry {
                    pid: entry.th32ProcessID,
                    parent_pid: entry.th32ParentProcessID,
                    name,
                });
                if Process32NextW(snap, &mut entry) != TRUE {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    result
}

#[cfg(not(windows))]
pub fn snapshot_processes() -> Vec<ProcessEntry> {
    Vec::new()
}

pub fn get_parent_pid(pid: u32) -> Option<u32> {
    snapshot_processes()
        .into_iter()
        .find(|p| p.pid == pid)
        .map(|p| p.parent_pid)
        .filter(|&ppid| ppid != 0)
}

pub fn detect_agent_processes() -> Vec<(AgentKind, u32, String)> {
    snapshot_processes()
        .into_iter()
        .filter_map(|p| {
            let lower = p.name.to_ascii_lowercase();
            registry::by_process_name(&lower).map(|agent| (agent, p.pid, p.name))
        })
        .collect()
}

#[cfg(windows)]
struct WindowCandidate {
    hwnd: HWND,
    pid: u32,
    title: String,
}

#[cfg(windows)]
unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 {
        return TRUE;
    }
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return TRUE;
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if copied <= 0 {
        return TRUE;
    }
    let title = String::from_utf16_lossy(&buf[..copied as usize]);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);

    let list = &mut *(lparam as *mut Vec<WindowCandidate>);
    list.push(WindowCandidate { hwnd, pid, title });
    TRUE
}

/// Brings a top-level window in front even where Windows keeps the foreground
/// from a background process: restore/show, a brief topmost lift for windows
/// that are not already topmost, a lone Alt press (Windows grants the
/// foreground after keyboard input), then BringWindowToTop + focus.
///
/// # Safety
/// `target` must be a valid top-level window handle.
#[cfg(windows)]
pub unsafe fn bring_window_forward(target: HWND) -> bool {
    let key = |flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe {
        if IsIconic(target) != 0 {
            ShowWindow(target, SW_RESTORE);
        } else {
            ShowWindow(target, SW_SHOW);
        }
        // Lifted over the other windows even where Windows keeps the
        // foreground from it; one that keeps itself always on top is already
        // over them, and lowering it again would take that away.
        if GetWindowLongW(target, GWL_EXSTYLE) & (WS_EX_TOPMOST as i32) == 0 {
            let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW;
            SetWindowPos(target, HWND_TOPMOST, 0, 0, 0, 0, flags);
            SetWindowPos(target, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        }
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        BringWindowToTop(target);
        SetForegroundWindow(target) != 0
    }
}

/// Brings a desktop client's own window in front, found from its registry
/// process names — the fallback when a client offers no deep link (or an
/// Antigravity conversation navigation succeeded and the window should
/// surface). False when the client shows no window here.
pub fn raise_agent_process(agent: AgentKind) -> bool {
    let names = registry::descriptor(agent).process_names;
    let wanted: HashSet<u32> = snapshot_processes()
        .into_iter()
        .filter(|p| {
            let lower = p.name.to_ascii_lowercase();
            names.iter().any(|n| lower == *n)
        })
        .map(|p| p.pid)
        .collect();
    if wanted.is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        let mut windows: Vec<WindowCandidate> = Vec::new();
        unsafe {
            EnumWindows(
                Some(enum_windows_cb),
                (&mut windows as *mut Vec<WindowCandidate>) as LPARAM,
            );
        }
        for win in windows {
            let lower_title = win.title.to_ascii_lowercase();
            if lower_title == "agent hud" || lower_title.contains("agent-hud") {
                continue;
            }
            if wanted.contains(&win.pid) {
                unsafe {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    return bring_window_forward(win.hwnd);
                }
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
pub fn jump_to_session(
    pid: Option<u32>,
    cwd: Option<&str>,
    agent: AgentKind,
) -> Result<String, String> {
    let procs = snapshot_processes();
    let proc_map: HashMap<u32, ProcessEntry> = procs.into_iter().map(|p| (p.pid, p)).collect();

    let mut ancestors = Vec::new();
    let mut ancestor_set = HashSet::new();
    if let Some(mut cur) = pid {
        for _ in 0..12 {
            if !ancestor_set.insert(cur) {
                break;
            }
            ancestors.push(cur);
            match proc_map.get(&cur).map(|p| p.parent_pid).filter(|&p| p != 0) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }

    let mut windows: Vec<WindowCandidate> = Vec::new();
    unsafe {
        EnumWindows(
            Some(enum_windows_cb),
            (&mut windows as *mut Vec<WindowCandidate>) as LPARAM,
        );
    }

    let folder_hint = cwd
        .map(|d| d.trim_start_matches(r"\\?\").trim_end_matches(['\\', '/']))
        .and_then(|d| Path::new(d).file_name())
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());

    let desc = registry::descriptor(agent);
    let mut best: Option<(i32, &WindowCandidate)> = None;

    for win in &windows {
        let lower_title = win.title.to_ascii_lowercase();
        if lower_title == "agent hud" || lower_title.contains("agent-hud") {
            continue;
        }
        let proc_name = proc_map
            .get(&win.pid)
            .map(|p| p.name.to_ascii_lowercase())
            .unwrap_or_default();

        let mut score = 0i32;

        if let Some(pos) = ancestors.iter().position(|&ap| ap == win.pid) {
            score += 1000 - (pos as i32 * 25);
        }

        if let Some(ref folder) = folder_hint {
            if !folder.is_empty() && lower_title.contains(folder) {
                score += 320;
            }
        }

        let is_terminal = proc_name.contains("windowsterminal")
            || proc_name.contains("wezterm")
            || proc_name.contains("alacritty")
            || proc_name.contains("pwsh")
            || proc_name.contains("powershell")
            || proc_name.contains("cmd")
            || proc_name == "code.exe"
            || proc_name == "code - insiders.exe";

        let proc_match = desc.process_names.iter().any(|p| proc_name == *p);
        let title_match = desc
            .title_keywords
            .iter()
            .any(|kw| lower_title.contains(*kw));

        if proc_match {
            score += 260;
        } else if title_match {
            score += 220;
        } else if desc.terminal_hosted && (is_terminal || proc_name == "cursor.exe") {
            score += 180;
        } else if matches!(agent, AgentKind::Cline | AgentKind::RooCode)
            && (proc_name == "code.exe" || proc_name == "cursor.exe")
        {
            score += 200;
        }

        if score > 0 && best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, win));
        }
    }

    let Some((_, target)) = best else {
        return Err(format!("未找到 {} 对应的可聚焦桌面窗口", agent.label()));
    };

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        bring_window_forward(target.hwnd);
    }

    Ok(target.title.clone())
}

#[cfg(not(windows))]
pub fn jump_to_session(
    _pid: Option<u32>,
    _cwd: Option<&str>,
    agent: AgentKind,
) -> Result<String, String> {
    Err(format!("非 Windows 平台暂不支持跳回 {}", agent.label()))
}
