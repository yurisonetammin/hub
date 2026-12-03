//! Windows DPAPI `safeStorage` unsealing, Credential Manager reader, and
//! Windows Registry executable discovery.
use super::aes_256_gcm_open;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Foundation::{LocalFree, ERROR_SUCCESS},
    Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC},
    Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB},
    System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ,
    },
};

const MAX_CRED_BYTES: usize = 32 * 1024;

/// Unseals Electron's `safeStorage.encryptString` (`v10` + 12-byte nonce +
/// AES-256-GCM ciphertext/tag) using `<app_data>/<app>/Local State`.
pub fn unseal_safe_storage(app_data: &Path, app: &str, encrypted: &[u8]) -> Result<String, String> {
    let folders: &[&str] = match app {
        "Qoder App" => &["com.qoder.app.stable", "Qoder App"],
        "Qoder CN" => &["com.qoder.cn.stable", "Qoder CN", "QoderCN"],
        "QoderWork" => &["com.qoder.work.stable", "QoderWork", "Qoder Work"],
        _ => std::slice::from_ref(&app),
    };
    let mut last_err = format!("{app} Local State file not found.");
    for folder in folders {
        match unseal_safe_storage_dir(&app_data.join(folder), app, encrypted) {
            Ok(plain) => return Ok(plain),
            Err(why) => last_err = why,
        }
    }
    Err(last_err)
}

/// Unseals Electron's `safeStorage.encryptString` against an explicit `<app_dir>/Local State`.
pub fn unseal_safe_storage_dir(
    app_dir: &Path,
    label: &str,
    encrypted: &[u8],
) -> Result<String, String> {
    let rest = encrypted
        .strip_prefix(b"v10")
        .ok_or_else(|| format!("{label} encrypted secret missing v10 prefix."))?;
    if rest.len() < 28 {
        return Err(format!("{label} encrypted secret is truncated."));
    }
    let state_text = std::fs::read_to_string(app_dir.join("Local State"))
        .map_err(|_| format!("{label} Local State file not found."))?;
    let state: Value = serde_json::from_str(&state_text)
        .map_err(|_| format!("{label} Local State JSON is malformed."))?;
    let encoded = state["os_crypt"]["encrypted_key"]
        .as_str()
        .ok_or_else(|| format!("{label} Local State missing os_crypt.encrypted_key."))?;
    let raw = STANDARD
        .decode(encoded.trim())
        .map_err(|_| format!("{label} encrypted_key base64 decode failed."))?;
    let dpapi = raw
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| format!("{label} encrypted_key missing DPAPI header."))?;

    let input = CRYPT_INTEGER_BLOB {
        cbData: dpapi.len() as u32,
        pbData: dpapi.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(format!("DPAPI CryptUnprotectData denied for {label}."));
    }

    struct LocalGuard(*mut u8);
    impl Drop for LocalGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    LocalFree(self.0.cast());
                }
            }
        }
    }
    let _guard = LocalGuard(output.pbData);
    if output.cbData != 32 || output.pbData.is_null() {
        return Err(format!("Unexpected DPAPI key length for {label}."));
    }
    let key: [u8; 32] = unsafe { std::slice::from_raw_parts(output.pbData, 32) }
        .try_into()
        .map_err(|_| format!("Invalid DPAPI key slice for {label}."))?;
    let nonce: &[u8; 12] = rest[..12]
        .try_into()
        .map_err(|_| format!("Invalid nonce length for {label}."))?;
    let plain = aes_256_gcm_open(&key, nonce, b"", &rest[12..])
        .ok_or_else(|| format!("{label} encrypted sign-in could not be unlocked."))?;
    String::from_utf8(plain).map_err(|_| format!("{label} decrypted sign-in is not UTF-8."))
}

/// Reads a UTF-8 generic credential from the Windows Credential Manager.
pub fn read_generic_credential(target: &str) -> Option<String> {
    let wide: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
    let ok = unsafe { CredReadW(wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 || cred_ptr.is_null() {
        return None;
    }
    struct CredGuard(*mut CREDENTIALW);
    impl Drop for CredGuard {
        fn drop(&mut self) {
            unsafe { CredFree(self.0.cast()) };
        }
    }
    let _guard = CredGuard(cred_ptr);
    let cred = unsafe { &*cred_ptr };
    if cred.CredentialBlobSize == 0
        || cred.CredentialBlobSize as usize > MAX_CRED_BYTES
        || cred.CredentialBlob.is_null()
    {
        return None;
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize) };
    String::from_utf8(bytes.to_vec()).ok()
}

/// Locates an installed desktop executable (`exe_name`) via Windows Registry `App Paths`
/// and `Uninstall` keys when default install folders do not match.
pub fn find_installed_exe(app_name: &str, exe_name: &str) -> Option<PathBuf> {
    let app_path_sub = format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{exe_name}");
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(val) = read_reg_string(hive, &app_path_sub, None) {
            if let Some(p) = resolve_exe_candidate(&val, exe_name) {
                return Some(p);
            }
        }
    }

    const UNINSTALL_KEYS: &[(HKEY, &str)] = &[
        (HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (HKEY_LOCAL_MACHINE, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (HKEY_LOCAL_MACHINE, "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
    ];
    let needle = app_name.to_ascii_lowercase();
    for &(hive, subkey) in UNINSTALL_KEYS {
        let Some(root) = open_reg_key(hive, subkey) else { continue };
        for child_name in enum_subkeys(root.0) {
            let full = format!("{subkey}\\{child_name}");
            let matches_name = child_name.to_ascii_lowercase().contains(&needle)
                || read_reg_string(hive, &full, Some("DisplayName"))
                    .is_some_and(|n| n.to_ascii_lowercase().contains(&needle));
            if !matches_name {
                continue;
            }
            for value_name in ["InstallLocation", "DisplayIcon", "UninstallString"] {
                if let Some(raw) = read_reg_string(hive, &full, Some(value_name)) {
                    if let Some(p) = resolve_exe_candidate(&raw, exe_name) {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

struct RegKey(HKEY);
impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn open_reg_key(hive: HKEY, subkey: &str) -> Option<RegKey> {
    let wide: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let mut handle = std::ptr::null_mut();
    let status = unsafe { RegOpenKeyExW(hive, wide.as_ptr(), 0, KEY_READ, &mut handle) };
    (status == ERROR_SUCCESS && !handle.is_null()).then_some(RegKey(handle))
}

fn enum_subkeys(key: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                idx,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        idx += 1;
    }
    out
}

fn read_reg_string(hive: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let key = open_reg_key(hive, subkey)?;
    let name_wide = value_name.map(|n| n.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let name_ptr = name_wide.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let mut ty = 0u32;
    let mut size = 0u32;
    let first = unsafe {
        RegQueryValueExW(
            key.0,
            name_ptr,
            std::ptr::null_mut(),
            &mut ty,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if first != ERROR_SUCCESS || size == 0 || size > 16_384 || !matches!(ty, REG_SZ | REG_EXPAND_SZ)
    {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let mut actual = (buf.len() * 2) as u32;
    let second = unsafe {
        RegQueryValueExW(
            key.0,
            name_ptr,
            std::ptr::null_mut(),
            &mut ty,
            buf.as_mut_ptr().cast(),
            &mut actual,
        )
    };
    if second != ERROR_SUCCESS {
        return None;
    }
    let words = &buf[..(actual as usize / 2).min(buf.len())];
    let trimmed_len = words.iter().position(|&c| c == 0).unwrap_or(words.len());
    let s = String::from_utf16_lossy(&words[..trimmed_len]).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn resolve_exe_candidate(raw: &str, exe_name: &str) -> Option<PathBuf> {
    let cleaned = raw.trim().trim_matches('"');
    let without_icon = cleaned
        .split_once(',')
        .map(|(head, _)| head.trim().trim_matches('"'))
        .unwrap_or(cleaned);
    let direct = PathBuf::from(without_icon);
    if direct.is_dir() {
        let joined = direct.join(exe_name);
        return joined.is_file().then_some(joined);
    }
    if direct.is_file()
        && direct
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(exe_name))
    {
        return Some(direct);
    }
    direct
        .parent()
        .map(|p| p.join(exe_name))
        .filter(|p| p.is_file())
}
