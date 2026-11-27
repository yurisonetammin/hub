//! Windows-specific helpers for WorkBuddy / CodeBuddy credential decryption:
//! - Locates WorkBuddy's installed Electron binary and queries its in-memory
//!   storage key via `ELECTRON_RUN_AS_NODE=1` (read-only, no window, 5s timeout).
//! - Unseals Electron `safeStorage` (`v10` + 12-byte nonce + AES-256-GCM) via
//!   Win32 DPAPI (`CryptUnprotectData`) against `<AppData>/<App>/Local State`.
use super::crypto::{aes_256_gcm_open, NODE_KEY_SCRIPT};
use crate::agents::types::ScanContext;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::ffi::c_void;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AUTH_TAIL: &str = "CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info";

#[repr(C)]
struct CryptIntegerBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptUnprotectData(
        data_in: *const CryptIntegerBlob,
        data_descr: *mut *mut u16,
        optional_entropy: *const CryptIntegerBlob,
        reserved: *mut c_void,
        prompt_struct: *const c_void,
        flags: u32,
        data_out: *mut CryptIntegerBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
}

pub fn workbuddy_auth_candidates(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(ref local) = ctx.local_appdata {
        out.push(local.join(AUTH_TAIL));
    } else if let Some(ref home) = ctx.primary_home {
        out.push(home.join("AppData/Local").join(AUTH_TAIL));
    }
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(AUTH_TAIL));
    }
    out
}

pub fn codebuddy_vscdb_candidates(ctx: &ScanContext, china: bool) -> Vec<PathBuf> {
    let app_dir = if china { "CodeBuddy CN" } else { "CodeBuddy" };
    let mut out = Vec::new();
    if let Some(ref appdata) = ctx.appdata {
        out.push(appdata.join(app_dir).join("User/globalStorage/state.vscdb"));
    } else if let Some(ref home) = ctx.primary_home {
        out.push(
            home.join("AppData/Roaming")
                .join(app_dir)
                .join("User/globalStorage/state.vscdb"),
        );
    }
    out
}

pub fn find_workbuddy_exe(ctx: &ScanContext) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(ref local) = ctx.local_appdata {
        candidates.push(local.join("Programs/WorkBuddy/WorkBuddy.exe"));
    } else if let Some(ref home) = ctx.primary_home {
        candidates.push(home.join("AppData/Local/Programs/WorkBuddy/WorkBuddy.exe"));
    }
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let pf86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    candidates.push(pf.join("WorkBuddy/WorkBuddy.exe"));
    candidates.push(pf86.join("WorkBuddy/WorkBuddy.exe"));
    candidates.into_iter().find(|p| p.is_file())
}

pub fn fetch_workbuddy_at_rest_secret(ctx: &ScanContext) -> Result<String, String> {
    let exe = find_workbuddy_exe(ctx).ok_or_else(|| {
        "WorkBuddy encrypted its local sign-in, and WorkBuddy.exe could not be found to unlock it."
            .to_string()
    })?;
    let mut child = Command::new(&exe)
        .args(["-e", NODE_KEY_SCRIPT])
        .env("ELECTRON_RUN_AS_NODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not launch WorkBuddy in Node mode: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("WorkBuddy did not return its local storage key in time.".into());
            }
        }
    }

    let mut stdout = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let Some(secret) = val["atRestSecretKey"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(secret.to_owned());
            }
        }
    }
    Err("WorkBuddy did not return a valid storage key payload.".into())
}

/// Unseals Electron's `safeStorage.encryptString` (`v10` + 12-byte nonce +
/// AES-256-GCM ciphertext/tag) using the DPAPI key in `<app_data>/<app>/Local State`.
pub fn unseal_safe_storage(app_data: &Path, app: &str, encrypted: &[u8]) -> Result<String, String> {
    let rest = encrypted
        .strip_prefix(b"v10")
        .ok_or_else(|| format!("{app} encrypted secret missing v10 prefix."))?;
    if rest.len() < 28 {
        return Err(format!("{app} encrypted secret is truncated."));
    }
    let state_text = std::fs::read_to_string(app_data.join(app).join("Local State"))
        .map_err(|_| format!("{app} Local State file not found."))?;
    let state: Value = serde_json::from_str(&state_text)
        .map_err(|_| format!("{app} Local State JSON is malformed."))?;
    let encoded = state["os_crypt"]["encrypted_key"]
        .as_str()
        .ok_or_else(|| format!("{app} Local State missing os_crypt.encrypted_key."))?;
    let raw = STANDARD
        .decode(encoded.trim())
        .map_err(|_| format!("{app} encrypted_key base64 decode failed."))?;
    let dpapi = raw
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| format!("{app} encrypted_key missing DPAPI header."))?;

    let input = CryptIntegerBlob {
        cb_data: dpapi.len() as u32,
        pb_data: dpapi.as_ptr().cast_mut(),
    };
    let mut output = CryptIntegerBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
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
        return Err(format!("DPAPI CryptUnprotectData denied for {app}."));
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
    let _guard = LocalGuard(output.pb_data);
    if output.cb_data != 32 || output.pb_data.is_null() {
        return Err(format!("Unexpected DPAPI key length for {app}."));
    }
    let key: [u8; 32] = unsafe { std::slice::from_raw_parts(output.pb_data, 32) }
        .try_into()
        .map_err(|_| format!("Invalid DPAPI key slice for {app}."))?;
    let nonce: &[u8; 12] = rest[..12]
        .try_into()
        .map_err(|_| format!("Invalid nonce length for {app}."))?;
    let plain = aes_256_gcm_open(&key, nonce, b"", &rest[12..])
        .ok_or_else(|| format!("{app} encrypted sign-in could not be unlocked."))?;
    String::from_utf8(plain).map_err(|_| format!("{app} decrypted sign-in is not UTF-8."))
}
