//! Windows process evidence for the Codex cut-tool-server diagnosis: after
//! an Agent HUD update the installer stops the `Agent HUD.exe --mcp` relays
//! (they hold the file being replaced) and Codex starts them again only for
//! a new session, so Codex keeps running with no tool server. Read-only:
//! process names, and command lines of the few processes named like ours or
//! Codex's own. ntdll is bound at run time, never through an import table.
use super::state::CodexEvidence;
use hud_platform_win::jump_back::snapshot_processes;
use std::path::Path;
use std::sync::OnceLock;

pub(super) fn codex_process_evidence(own_exe: &Path) -> CodexEvidence {
    let own = own_exe.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut evidence = CodexEvidence::default();
    for process in snapshot_processes() {
        let name = process.name.to_ascii_lowercase();
        let command = match name.as_str() {
            "codex.exe" => command_line(process.pid).unwrap_or_default(),
            name if !own.is_empty() && name == own => command_line(process.pid).unwrap_or_default(),
            _ => continue,
        };
        if name == "codex.exe" {
            evidence.codex_running |= command.contains("app-server");
        } else {
            evidence.hud_tools_running |= command.contains("--mcp")
                && (command.contains("--client codex") || command.contains("--client=codex"));
        }
    }
    evidence
}

type Handle = *mut core::ffi::c_void;
type NtQuery = unsafe extern "system" fn(Handle, u32, *mut core::ffi::c_void, u32, *mut u32) -> i32;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn LoadLibraryA(name: *const core::ffi::c_char) -> Handle;
    fn GetProcAddress(module: Handle, name: *const core::ffi::c_char) -> Handle;
}

/// `NtQueryInformationProcess`, bound on first use so the binary carries no
/// ntdll import entry.
fn nt_query() -> Option<NtQuery> {
    static NT_QUERY: OnceLock<Option<NtQuery>> = OnceLock::new();
    *NT_QUERY.get_or_init(|| unsafe {
        let module = LoadLibraryA(c"ntdll".as_ptr());
        if module.is_null() { return None; }
        let address = GetProcAddress(module, c"NtQueryInformationProcess".as_ptr().cast());
        (!address.is_null()).then(|| std::mem::transmute::<Handle, NtQuery>(address))
    })
}

/// A process's command line, when this user may read it.
fn command_line(pid: u32) -> Option<String> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const MAX_BYTES: u32 = 64 * 1024 + 64;
    let query = nt_query()?;
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() { return None; }
    let result = (|| unsafe {
        let mut bytes = 0u32;
        query(process, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut bytes);
        if (bytes as usize) < std::mem::size_of::<UnicodeString>() || bytes > MAX_BYTES { return None; }
        let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
        if query(process, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), bytes, &mut bytes) < 0 {
            return None;
        }
        let text = &*buf.as_ptr().cast::<UnicodeString>();
        let (start, end) = (buf.as_ptr() as usize, buf.as_ptr() as usize + buf.len() * 8);
        let chars = text.length as usize / 2;
        let first = text.buffer as usize;
        if chars == 0 || first < start || first + chars * 2 > end { return None; }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.buffer, chars)))
    })();
    unsafe { CloseHandle(process) };
    result
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}
