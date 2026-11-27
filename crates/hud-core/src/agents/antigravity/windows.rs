//! Windows read-only process & loopback TCP listener discovery for Antigravity
//! language servers and CLI (`agy.exe`). Uses direct Win32 FFI with same-user
//! SID verification and install-folder filtering before reading command lines.
use core::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const MAX_COMMAND_BYTES: u32 = 64 * 1024 + 64;

#[derive(Debug, Clone)]
pub(crate) struct ProcessInfo {
    pub pid: u32,
    pub executable: String,
    pub command: String,
}

type Handle = *mut c_void;
const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;

struct OwnedHandle(Handle);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
struct TokenUser {
    sid: *mut c_void,
    attributes: u32,
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TcpRow {
    state: u32,
    local_addr: u32,
    local_port: u32,
    remote_addr: u32,
    remote_port: u32,
    pid: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn CloseHandle(handle: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn QueryFullProcessImageNameW(p: Handle, f: u32, buf: *mut u16, sz: *mut u32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(t: Handle, c: u32, i: *mut c_void, l: u32, r: *mut u32) -> i32;
    fn EqualSid(sid1: *mut c_void, sid2: *mut c_void) -> i32;
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(p: Handle, c: u32, i: *mut c_void, l: u32, r: *mut u32) -> i32;
}

#[link(name = "iphlpapi")]
extern "system" {
    fn GetExtendedTcpTable(t: *mut c_void, s: *mut u32, o: i32, f: u32, c: u32, r: u32) -> u32;
}

pub(crate) fn configure_hidden_command(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub(crate) fn discover_processes() -> Vec<ProcessInfo> {
    let Some(me) = token_user(unsafe { GetCurrentProcess() }) else {
        return Vec::new();
    };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Vec::new();
    }
    let snapshot = OwnedHandle(snapshot);
    let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
    while more {
        if entry.th32_process_id != 0 && is_wanted_exe(&entry.sz_exe_file) {
            if let Some(info) = inspect_same_user_process(entry.th32_process_id, &me) {
                found.push(info);
            }
        }
        more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
    }
    found
}

pub(crate) fn listening_ports(pid: u32) -> Vec<u16> {
    const AF_INET: u32 = 2;
    const TCP_TABLE_OWNER_PID_LISTENER: u32 = 3;
    const INSUFFICIENT_BUFFER: u32 = 122;

    let mut bytes = 0u32;
    let init = unsafe {
        GetExtendedTcpTable(std::ptr::null_mut(), &mut bytes, 0, AF_INET, TCP_TABLE_OWNER_PID_LISTENER, 0)
    };
    if init != INSUFFICIENT_BUFFER || bytes > 16 * 1024 * 1024 {
        return Vec::new();
    }
    for _ in 0..3 {
        let mut buf = vec![0u32; (bytes as usize).div_ceil(4)];
        let st = unsafe {
            GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut bytes, 0, AF_INET, TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        if st == INSUFFICIENT_BUFFER && bytes <= 16 * 1024 * 1024 {
            continue;
        }
        if st != 0 || buf.is_empty() {
            return Vec::new();
        }
        let count = buf[0] as usize;
        if count > (buf.len() * 4 - 4) / std::mem::size_of::<TcpRow>() {
            return Vec::new();
        }
        let rows = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<TcpRow>(), count) };
        let mut ports: Vec<u16> = rows
            .iter()
            .filter(|r| r.pid == pid && (r.local_addr == 0 || r.local_addr.to_ne_bytes()[0] == 127))
            .map(|r| u16::from_be(r.local_port as u16))
            .filter(|p| *p != 0)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        return ports;
    }
    Vec::new()
}

fn is_wanted_exe(name: &[u16]) -> bool {
    let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    let name = String::from_utf16_lossy(&name[..len]).to_ascii_lowercase();
    name == "agy.exe"
        || (name.ends_with(".exe")
            && (name.starts_with("language_server") || name.starts_with("language-server")))
}

fn is_antigravity_image(executable: &str) -> bool {
    let normalized = executable.to_ascii_lowercase().replace('\\', "/");
    let Some((dir, name)) = normalized.rsplit_once('/') else {
        return false;
    };
    if name == "agy.exe" {
        return true;
    }
    if !(name.ends_with(".exe")
        && (name.starts_with("language_server") || name.starts_with("language-server")))
    {
        return false;
    }
    let dir = format!("{dir}/");
    dir.contains("/antigravity/")
        || dir.contains("/antigravity ide/")
        || dir.contains("/antigravity-cli/")
        || dir.contains("/antigravity_cli/")
}

fn inspect_same_user_process(pid: u32, me: &[u64]) -> Option<ProcessInfo> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = OwnedHandle(process);
    let owner = token_user(process.0)?;
    if unsafe { EqualSid(sid_ptr(&owner), sid_ptr(me)) } == 0 {
        return None;
    }
    let executable = image_path(process.0)?;
    if !is_antigravity_image(&executable) {
        return None;
    }
    Some(ProcessInfo {
        pid,
        executable,
        command: command_line(process.0).unwrap_or_default(),
    })
}

fn token_user(process: Handle) -> Option<Vec<u64>> {
    let mut token: Handle = std::ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = OwnedHandle(token);
    let mut bytes = 0u32;
    unsafe { GetTokenInformation(token.0, TOKEN_USER_CLASS, std::ptr::null_mut(), 0, &mut bytes) };
    if bytes == 0 || bytes > 4096 {
        return None;
    }
    let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
    let ok = unsafe {
        GetTokenInformation(token.0, TOKEN_USER_CLASS, buf.as_mut_ptr().cast(), bytes, &mut bytes)
    };
    (ok != 0).then_some(buf)
}

fn sid_ptr(token_user: &[u64]) -> *mut c_void {
    unsafe { (*token_user.as_ptr().cast::<TokenUser>()).sid }
}

fn image_path(process: Handle) -> Option<String> {
    let mut buf = vec![0u16; 4096];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn command_line(process: Handle) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    let mut bytes = 0u32;
    unsafe {
        NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut bytes)
    };
    if (bytes as usize) < std::mem::size_of::<UnicodeString>() || bytes > MAX_COMMAND_BYTES {
        return None;
    }
    let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
    let st = unsafe {
        NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), bytes, &mut bytes)
    };
    if st < 0 {
        return None;
    }
    let text = unsafe { &*buf.as_ptr().cast::<UnicodeString>() };
    let start = buf.as_ptr() as usize;
    let end = start + buf.len() * 8;
    let chars = text.length as usize / 2;
    let first = text.buffer as usize;
    if chars == 0 || first < start || first + chars * 2 > end {
        return None;
    }
    let units = unsafe { std::slice::from_raw_parts(text.buffer, chars) };
    Some(String::from_utf16_lossy(units))
}
