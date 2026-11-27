//! Windows child-process configuration helpers (keeps Win32 creation flags out
//! of shared crates).

pub fn configure_no_window_tokio(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub fn open_codex_thread(thread: uuid::Uuid) -> bool {
    open_uri(&format!("codex://threads/{thread}"))
}

pub fn wake_codex_thread(thread: uuid::Uuid) -> bool {
    open_uri(&format!("codex://threads/wake/{thread}"))
}

fn open_uri(uri: &str) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let verb = super::acl::wide(std::ffi::OsStr::new("open"));
    let target = super::acl::wide(std::ffi::OsStr::new(uri));
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(),
            std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    result as isize > 32
}
