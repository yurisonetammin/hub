//! Shared in-memory credential decryption (`safeStorage`, AES-256-GCM, AES-128-CBC),
//! OS credential reading, and web session metadata for account quota providers.

mod aes_cbc;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod discovery_windows;
#[cfg(windows)]
use windows as platform;
#[cfg(windows)]
use discovery_windows as discovery;
#[cfg(not(windows))]
mod unix_stub;
#[cfg(not(windows))]
use unix_stub as platform;
#[cfg(not(windows))]
use unix_stub as discovery;

pub use aes_cbc::aes_128_cbc_open;
pub use discovery::{find_running_exe, find_shortcut_exe};
#[cfg(windows)]
pub(crate) use discovery::find_named_shortcut_exe;
pub use platform::{
    find_installed_exe, read_generic_credential, unseal_safe_storage, unseal_safe_storage_dir,
};

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub const WEB_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Persisted or active web login cookie bundle for a quota provider website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSession {
    pub host: String,
    pub cookie: String,
    pub user_agent: String,
}

/// Opens `ciphertext_and_tag` (`ciphertext || 16-byte tag`) with AES-256-GCM.
pub fn aes_256_gcm_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext_and_tag: &[u8],
) -> Option<Vec<u8>> {
    if ciphertext_and_tag.len() < 16 {
        return None;
    }
    let unbound = UnboundKey::new(&AES_256_GCM, key).ok()?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(*nonce);
    let mut buffer = ciphertext_and_tag.to_vec();
    let plain = key.open_in_place(nonce, Aad::from(aad), &mut buffer).ok()?;
    let len = plain.len();
    buffer.truncate(len);
    Some(buffer)
}

/// Opens an Electron `safeStorage` ciphertext under the first matching app folder in `app_data`.
pub fn unseal_safe_storage_apps(
    app_data: &Path,
    apps: &[&str],
    label: &str,
    encrypted: &[u8],
) -> Result<String, String> {
    let mut last_err = format!("{label} encrypted sign-in could not be unlocked.");
    for app in apps {
        match unseal_safe_storage(app_data, app, encrypted) {
            Ok(plain) => return Ok(plain),
            Err(why) => last_err = why,
        }
    }
    Err(last_err)
}

/// Unseals a VS Code `ItemTable` `secret://...` value (`{"type":"Buffer","data":[...]}` or plain).
pub fn unseal_vscode_secret(
    app_data: &Path,
    apps: &[&str],
    label: &str,
    stored: &str,
) -> Result<String, String> {
    if let Ok(parsed) = serde_json::from_str::<Value>(stored) {
        if parsed["type"] == "Buffer" {
            let data = parsed["data"]
                .as_array()
                .ok_or_else(|| format!("{label} account authentication has an unsupported format."))?;
            let mut bytes = Vec::with_capacity(data.len());
            for item in data {
                let b = item
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| format!("{label} account authentication has an unsupported format."))?;
                bytes.push(b);
            }
            return match unseal_safe_storage_apps(app_data, apps, label, &bytes) {
                Ok(plain) => Ok(plain),
                Err(why) => {
                    if bytes.starts_with(b"{") {
                        std::str::from_utf8(&bytes)
                            .map(str::to_owned)
                            .map_err(|_| why)
                    } else {
                        Err(why)
                    }
                }
            };
        }
    }
    Ok(stored.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_128_cbc_open_rejects_bad_length_and_padding() {
        let key = [0u8; 16];
        let iv = [0u8; 16];
        assert!(aes_128_cbc_open(&key, &iv, &[]).is_none());
        assert!(aes_128_cbc_open(&key, &iv, &[1, 2, 3]).is_none());
        // Single block of zeros is extremely unlikely to end in valid PKCS#7 padding under zero key.
        assert!(aes_128_cbc_open(&key, &iv, &[0u8; 16]).is_none());
    }
}
