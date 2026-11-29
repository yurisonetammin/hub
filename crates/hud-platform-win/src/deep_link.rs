//! Session deep links: verify the operating system actually owns a handler
//! for the link's scheme before handing the link to the shell, so a HUD click
//! can wake an agent client's exact session (`codex://threads/<id>`,
//! `cursor://anysphere.cursor-deeplink/agent?id=<id>`, ...) instead of only
//! raising a window. Only registered schemes are ever passed on: an
//! arbitrary URL can never start a program here.

#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
use windows_sys::Win32::{
    System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY_CLASSES_ROOT, KEY_READ},
    UI::Shell::ShellExecuteW,
    UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY},
};

/// A link's scheme: the letters before its first colon, as RFC 3986 spells
/// it. Anything else opens no app.
pub fn url_scheme(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once(':')?;
    (!rest.is_empty()
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')))
    .then_some(scheme)
}

/// Whether an installer registered an open command for the scheme. Registry
/// keys are case-insensitive, so the scheme goes to the lookup as written.
#[cfg(windows)]
pub fn scheme_registered(scheme: &str) -> bool {
    let path = OsStr::new(&format!("{scheme}\\shell\\open\\command"))
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut key = std::ptr::null_mut();
    // SAFETY: `path` is NUL-terminated and `key` a valid out pointer; an
    // opened key is closed right away.
    let opened =
        unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, path.as_ptr(), 0, KEY_READ, &mut key) } == 0;
    if opened {
        unsafe { RegCloseKey(key) };
    }
    opened
}

#[cfg(not(windows))]
pub fn scheme_registered(_scheme: &str) -> bool {
    false
}

/// Whether this machine opens the link: an installer pointed its scheme at a
/// program.
pub fn registered_url(url: &str) -> bool {
    url_scheme(url).is_some_and(scheme_registered)
}

/// Opens a session deep link through the shell. Hands the foreground on to
/// whatever the link starts; errors when the scheme is unregistered or the
/// shell refuses the link.
#[cfg(windows)]
pub fn open_session_url(url: &str) -> Result<(), String> {
    if !registered_url(url) {
        return Err("no registered handler for this session link".into());
    }
    let wide = OsStr::new(url)
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let operation = "open\0".encode_utf16().collect::<Vec<_>>();
    // SAFETY: all string pointers are NUL-terminated UTF-16; the returned
    // instance handle is only compared against the > 32 success threshold.
    let result = unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if (result as isize) > 32 {
        Ok(())
    } else {
        Err("the shell could not open this session link".into())
    }
}

#[cfg(not(windows))]
pub fn open_session_url(_url: &str) -> Result<(), String> {
    Err("session deep links are Windows-only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_scheme_is_the_name_before_its_first_colon() {
        for (url, scheme) in [
            ("codex://threads/x", Some("codex")),
            ("dsh:open", Some("dsh")),
            ("a+b-c.d://x", Some("a+b-c.d")),
        ] {
            assert_eq!(url_scheme(url), scheme, "{url}");
        }
        // Nothing before the colon, or a name that is not a scheme, opens nothing.
        for url in ["", "open", "://x", "1dsh://x", "ds h://x"] {
            assert_eq!(url_scheme(url), None, "{url}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_scheme_no_installer_owns_is_not_registered() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let url = format!("agent-hud-unregistered-{}-{now}://open", std::process::id());
        assert!(!registered_url(&url), "{url}");
        assert!(!registered_url("open"));
    }
}
