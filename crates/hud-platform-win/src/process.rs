//! Windows child-process configuration helpers (keeps Win32 creation flags out
//! of shared crates).

pub fn configure_no_window_tokio(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}
