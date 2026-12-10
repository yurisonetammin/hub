//! Windows install evidence: registry display names, known folders, PATH and processes.
use super::catalog::{catalog, watched_dirs};
use super::discover::HostFacts;
use crate::agents::crypto::{find_named_shortcut_exe, find_running_exe, find_shortcut_exe};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};

const UNINSTALL: &[&str] = &[
    "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
];

const FOLDERS: &[(&str, &str)] = &[
    ("Claude", "claude"),
    ("Cursor", "cursor"),
    ("Programs\\Codex", "codex desktop"),
    ("OpenAI\\Codex", "codex desktop"),
    ("Programs\\Kimi", "kimi"),
    ("Kimi", "kimi"),
    ("QwenWork", "qwen work"),
    ("千问办公", "千问办公"),
    ("Doubao", "豆包"),
    ("豆包", "豆包"),
    ("Gemini", "gemini"),
    ("Perplexity", "perplexity"),
    ("Manus", "manus"),
    ("Antigravity", "antigravity"),
    ("Antigravity IDE", "antigravity ide"),
];

struct Cache {
    at: Instant,
    facts: HostFacts,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static PROBING: Mutex<bool> = Mutex::new(false);

pub fn collect() -> HostFacts {
    if let Ok(guard) = CACHE.lock() {
        if let Some(cache) = guard.as_ref() {
            if cache.at.elapsed() < Duration::from_secs(20) {
                return cache.facts.clone();
            }
        }
    }
    let facts = scan();
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(Cache { at: Instant::now(), facts: facts.clone() });
    }
    facts
}

/// The last facts this process kept, with a worker asked to look again when
/// they are older than the time-to-live. A card build never waits for the
/// registry, the Start Menu or the process list: the first build after a
/// start answers `unknown` and the worker fills the cache behind it.
pub fn cached() -> HostFacts {
    if let Ok(guard) = CACHE.lock() {
        if let Some(cache) = guard.as_ref() {
            if cache.at.elapsed() < Duration::from_secs(20) {
                return cache.facts.clone();
            }
        }
    }
    schedule();
    CACHE.lock().ok().and_then(|guard| guard.as_ref().map(|cache| cache.facts.clone())).unwrap_or_default()
}

fn schedule() {
    let Ok(mut probing) = PROBING.lock() else { return };
    if *probing {
        return;
    }
    *probing = true;
    let _ = std::thread::Builder::new().name("hud-host-facts".into()).spawn(|| {
        super::installation::probe_begin();
        let facts = scan();
        if let Ok(mut guard) = CACHE.lock() {
            *guard = Some(Cache { at: Instant::now(), facts });
        }
        if let Ok(mut probing) = PROBING.lock() {
            *probing = false;
        }
        super::installation::probe_end();
    });
}

pub fn forget() {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = None;
    }
}

fn scan() -> HostFacts {
    let mut facts = HostFacts { probed: true, ..HostFacts::default() };
    if let Some(home) = home_dir() {
        for rel in watched_dirs() {
            classify(&home, rel, &mut facts);
        }
    }
    for root in roots() {
        for (folder, label) in FOLDERS {
            if root.join(folder).is_dir() {
                facts.apps.push((*label).to_string());
            }
        }
    }
    facts.apps.extend(uninstall_names());
    facts.apps.extend(shortcut_stems());
    if let Some(path) = find_named_shortcut_exe("千问办公", "Launcher.exe") {
        facts.shortcut_targets.push(("qwen_work".into(), path.to_string_lossy().into_owned()));
    }
    let mut seen_exe = HashSet::new();
    for client in catalog() {
        for exe in client.find.exes {
            if !seen_exe.insert(exe.to_ascii_lowercase()) {
                continue;
            }
            if let Some(path) = on_path(exe).or_else(|| find_running_exe(exe)).or_else(|| find_shortcut_exe(exe)) {
                facts.exes.push((*exe).to_string());
                facts.exe_paths.push(((*exe).to_string(), path.to_string_lossy().to_string()));
            }
            if find_running_exe(exe).is_some() {
                facts.running.push((*exe).to_string());
            }
        }
    }
    facts
}

fn classify(home: &Path, rel: &str, facts: &mut HostFacts) {
    let path = home.join(rel);
    if !path.exists() {
        return;
    }
    let key = rel.trim_start_matches(['.', '/', '\\']).replace('\\', "/").to_ascii_lowercase();
    if path.is_dir() {
        facts.config_dirs.push(key.clone());
    }
    if has_file(&path, 2) {
        facts.session_dirs.push(key);
    }
}

fn has_file(path: &Path, depth: u8) -> bool {
    if path.is_file() {
        return true;
    }
    if depth == 0 || !path.is_dir() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in entries.flatten().take(40) {
        if has_file(&entry.path(), depth - 1) {
            return true;
        }
    }
    false
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

fn roots() -> Vec<PathBuf> {
    ["APPDATA", "LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(|key| std::env::var_os(key).map(PathBuf::from))
        .collect()
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file())
}

fn shortcut_stems() -> Vec<String> {
    let mut out = Vec::new();
    for root in roots() {
        let programs = root.join("Microsoft\\Windows\\Start Menu\\Programs");
        collect_links(&programs, &mut out, 2);
    }
    out
}

fn collect_links(dir: &Path, out: &mut Vec<String>, depth: u8) {
    if depth == 0 || out.len() >= 400 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(200) {
        let path = entry.path();
        if path.is_dir() {
            collect_links(&path, out, depth - 1);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("lnk") {
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                out.push(stem.to_ascii_lowercase());
            }
        }
    }
}

fn uninstall_names() -> Vec<String> {
    let mut names = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for subkey in UNINSTALL {
            if let Some(root) = open_key(hive, subkey) {
                for child in enum_keys(root).into_iter().take(500) {
                    let full = format!("{subkey}\\{child}");
                    if let Some(name) = query_sz(hive, &full, "DisplayName") {
                        names.push(name.to_ascii_lowercase());
                    }
                }
                close_key(root);
            }
        }
    }
    names
}

fn open_key(hive: HKEY, subkey: &str) -> Option<HKEY> {
    let wide: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let mut handle = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(hive, wide.as_ptr(), 0, KEY_READ, &mut handle) };
    (status == ERROR_SUCCESS && !handle.is_null()).then_some(handle)
}

fn close_key(key: HKEY) {
    unsafe { RegCloseKey(key) };
}

fn enum_keys(key: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(key, index, buf.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        };
        if status == ERROR_NO_MORE_ITEMS || status != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        index += 1;
        if index > 800 {
            break;
        }
    }
    out
}

fn query_sz(hive: HKEY, subkey: &str, value: &str) -> Option<String> {
    let key = open_key(hive, subkey)?;
    let name: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let mut kind = 0u32;
    let mut size = 0u32;
    let probe = unsafe {
        RegQueryValueExW(key, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut size)
    };
    if probe != ERROR_SUCCESS || kind != REG_SZ || size == 0 || size > 1024 {
        close_key(key);
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 1];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    close_key(key);
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|unit| *unit == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}
