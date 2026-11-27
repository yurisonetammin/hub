//! Windows current-user Run registry launch-at-login management.
use super::acl::wide;
use std::ffi::OsStr;
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    },
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "AgentHUD";

struct RegKeyGuard(HKEY);
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RegCloseKey(self.0) };
        }
    }
}

pub fn expected_command() -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|_| "The current executable path is unavailable".to_string())?;
    let exe = exe
        .to_str()
        .ok_or_else(|| "The executable path is not valid UTF-8".to_string())?;
    if exe.contains(['\0', '\n', '\r', '"']) {
        return Err("The executable path contains unsupported characters".into());
    }
    Ok(format!("\"{exe}\""))
}

pub fn is_enabled() -> bool {
    is_enabled_in_subkey(RUN_SUBKEY, VALUE_NAME)
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    set_enabled_in_subkey(RUN_SUBKEY, VALUE_NAME, enabled)
}

fn open_subkey(subkey: &str, access: u32) -> Option<RegKeyGuard> {
    let subkey_w = wide(OsStr::new(subkey));
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            access,
            &mut hkey,
        )
    };
    (status == ERROR_SUCCESS).then_some(RegKeyGuard(hkey))
}

fn create_subkey(subkey: &str, access: u32) -> Result<RegKeyGuard, String> {
    let subkey_w = wide(OsStr::new(subkey));
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            access,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("Failed opening startup registry key (error {status})"));
    }
    Ok(RegKeyGuard(hkey))
}

fn query_string(key: HKEY, name: &str) -> Option<String> {
    let name_w = wide(OsStr::new(name));
    let mut kind = 0u32;
    let mut byte_len = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            name_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS || kind != REG_SZ || byte_len == 0 {
        return None;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub(crate) fn is_enabled_in_subkey(subkey: &str, value_name: &str) -> bool {
    let Some(key) = open_subkey(subkey, KEY_QUERY_VALUE) else {
        return false;
    };
    let Some(stored) = query_string(key.0, value_name) else {
        return false;
    };
    expected_command().is_ok_and(|cur| cur == stored)
}

pub(crate) fn set_enabled_in_subkey(
    subkey: &str,
    value_name: &str,
    enabled: bool,
) -> Result<(), String> {
    let key = create_subkey(subkey, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let name_w = wide(OsStr::new(value_name));
    if enabled {
        let cmd = expected_command()?;
        let val_w = wide(OsStr::new(&cmd));
        let byte_len = (val_w.len() * size_of::<u16>()) as u32;
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name_w.as_ptr(),
                0,
                REG_SZ,
                val_w.as_ptr().cast(),
                byte_len,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("Failed writing startup entry (error {status})"));
        }
        Ok(())
    } else {
        let status = unsafe { RegDeleteValueW(key.0, name_w.as_ptr()) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(format!("Failed removing startup entry (error {status})"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    struct Fixture(String);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let path = wide(OsStr::new(&self.0));
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
        }
    }

    #[test]
    fn disposable_registry_entry_round_trips() {
        let subkey = format!(r"Software\AgentHUDTests\{}", Uuid::new_v4());
        let _guard = Fixture(subkey.clone());

        assert!(!is_enabled_in_subkey(&subkey, VALUE_NAME));
        set_enabled_in_subkey(&subkey, VALUE_NAME, true).expect("enable startup");
        assert!(is_enabled_in_subkey(&subkey, VALUE_NAME));
        set_enabled_in_subkey(&subkey, VALUE_NAME, false).expect("disable startup");
        assert!(!is_enabled_in_subkey(&subkey, VALUE_NAME));
    }
}
