//! Windows child-process configuration helpers (keeps Win32 creation flags out
//! of shared crates).

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitStatus};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn configure_no_window(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub fn configure_no_window_tokio(cmd: &mut tokio::process::Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub fn status_no_window(cwd: &Path, program: &str, args: &[String]) -> Result<ExitStatus, String> {
    let mut command = Command::new(if needs_shell(program) { "cmd.exe" } else { program });
    if needs_shell(program) {
        let mut line = program.to_owned();
        for arg in args {
            line.push(' ');
            if arg.contains(' ') {
                line.push('"');
                line.push_str(arg);
                line.push('"');
            } else {
                line.push_str(arg);
            }
        }
        command.args(["/D", "/S", "/C"]).arg(line);
    } else {
        command.args(args);
    }
    configure_no_window(&mut command);
    command.current_dir(cwd).status().map_err(|error| error.to_string())
}

pub fn link_directory(link: &Path, target: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut command = Command::new("cmd.exe");
    configure_no_window(&mut command);
    let status = command.args(["/D", "/C", "mklink", "/J"]).arg(link).arg(target).status().map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Could not create a directory junction for {}.", link.display()))
    }
}

fn needs_shell(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program).to_ascii_lowercase();
    name.ends_with(".cmd") || name.ends_with(".bat") || matches!(name.as_str(), "pnpm" | "npm" | "npx")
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
