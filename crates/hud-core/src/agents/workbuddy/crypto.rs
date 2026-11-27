//! Read-only reader & AES-256-GCM decryptor for WorkBuddy's `workbuddy-desktop.info`.
//! When `$wbEncrypted == 1`, obtains the official at-rest secret key in memory from
//! WorkBuddy's own Electron binary (`ELECTRON_RUN_AS_NODE=1`) without mutating any file.
use super::platform;
use super::vscdb::{parse_buddy_session, BuddyAuth};
use crate::agents::types::ScanContext;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::digest::{digest, SHA256};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

const MAX_AUTH_BYTES: u64 = 1024 * 1024;

pub const NODE_KEY_SCRIPT: &str = "const b=process._linkedBinding(\"electron_browser_workbuddy_storage\");const s=b&&typeof b.loggerGet===\"function\"?b.loggerGet():\"\";if(!s)process.exit(2);console.log(s);";

static KEYS: Mutex<BTreeMap<String, [u8; 32]>> = Mutex::new(BTreeMap::new());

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

/// Derives `(key_id_hex_16, aes_256_key)` from WorkBuddy's `atRestSecretKey`.
pub fn derive_workbuddy_key(at_rest_secret: &str) -> (String, [u8; 32]) {
    let raw = digest(&SHA256, at_rest_secret.as_bytes());
    let mut key = [0u8; 32];
    key.copy_from_slice(raw.as_ref());
    let id_hash = digest(&SHA256, &key);
    let mut id = String::with_capacity(16);
    for b in &id_hash.as_ref()[..8] {
        use std::fmt::Write;
        let _ = write!(&mut id, "{b:02x}");
    }
    (id, key)
}

/// Builds WorkBuddy's 54-byte WBEV1 / sym-v1 AES-GCM AAD header.
pub fn build_aad(key_id: &str) -> [u8; 54] {
    let mut aad = [0u8; 54];
    aad[..8].copy_from_slice(b"WB-AAD\0\x01");
    aad[8..12].copy_from_slice(&5u32.to_be_bytes());
    aad[12..17].copy_from_slice(b"WBEV1");
    aad[17..21].copy_from_slice(&6u32.to_be_bytes());
    aad[21..27].copy_from_slice(b"sym-v1");
    aad[27..31].copy_from_slice(&1u32.to_be_bytes());
    aad[31..35].copy_from_slice(&16u32.to_be_bytes());
    aad[35..51].copy_from_slice(key_id.as_bytes());
    aad[51..54].copy_from_slice(&[2, 0, 0]);
    aad
}

/// Reads WorkBuddy's local desktop auth file (read-only), respecting `.logged-out`.
pub fn read_workbuddy_local(ctx: &ScanContext) -> Result<Option<BuddyAuth>, String> {
    for path in platform::workbuddy_auth_candidates(ctx) {
        if let Some(auth) = read_workbuddy_auth_file(&path, |key_id| resolve_key(ctx, key_id))? {
            return Ok(Some(auth));
        }
        if has_logged_out_marker(&path) {
            return Ok(None);
        }
    }
    Ok(None)
}

/// Reads and optionally decrypts a specific `workbuddy-desktop.info` file using `resolve_key_fn`.
pub fn read_workbuddy_auth_file<F>(
    path: &Path,
    resolve_key_fn: F,
) -> Result<Option<BuddyAuth>, String>
where
    F: FnOnce(&str) -> Result<[u8; 32], String>,
{
    if has_logged_out_marker(path) {
        return Ok(None);
    }
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err("Permission denied reading WorkBuddy local sign-in file.".into());
        }
        Err(_) => return Ok(None),
    };
    if meta.len() > MAX_AUTH_BYTES {
        return Err("WorkBuddy local sign-in file exceeds size limit.".into());
    }
    let raw = fs::read(path).map_err(|e| format!("Failed to read WorkBuddy sign-in: {e}"))?;
    let root: Value = serde_json::from_slice(&raw)
        .map_err(|_| "WorkBuddy account authentication has an unsupported format.".to_string())?;
    let session = if root["$wbEncrypted"] == 1 {
        open_envelope(&root, resolve_key_fn)?
    } else {
        root
    };
    Ok(parse_buddy_session(&session))
}

/// Decrypts a `$wbEncrypted == 1` envelope using a caller-supplied key resolver.
pub fn open_envelope<F>(root: &Value, resolve_key_fn: F) -> Result<Value, String>
where
    F: FnOnce(&str) -> Result<[u8; 32], String>,
{
    let encoded = root["envelope"]
        .as_str()
        .ok_or_else(auth_format_err)?;
    let env_bytes = STANDARD
        .decode(encoded.trim())
        .map_err(|_| auth_format_err())?;
    let env: Value = serde_json::from_slice(&env_bytes).map_err(|_| auth_format_err())?;
    if env["suite"] != 1 {
        return Err(auth_format_err());
    }
    let key_id = env["keyId"]
        .as_str()
        .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(auth_format_err)?
        .to_ascii_lowercase();
    let nonce: [u8; 12] = decode_b64(&env["nonce"])?
        .try_into()
        .map_err(|_| auth_format_err())?;
    let tag: [u8; 16] = decode_b64(&env["authTag"])?
        .try_into()
        .map_err(|_| auth_format_err())?;
    let mut ct_and_tag = decode_b64(&env["ciphertext"])?;
    ct_and_tag.extend_from_slice(&tag);

    let key = resolve_key_fn(&key_id)?;
    let aad = build_aad(&key_id);
    let plain = aes_256_gcm_open(&key, &nonce, &aad, &ct_and_tag)
        .ok_or_else(|| "WorkBuddy encrypted sign-in could not be unlocked.".to_string())?;
    serde_json::from_slice(&plain).map_err(|_| auth_format_err())
}

pub fn has_logged_out_marker(path: &Path) -> bool {
    let mut marker = path.as_os_str().to_os_string();
    marker.push(".logged-out");
    Path::new(&marker).exists()
}

fn resolve_key(ctx: &ScanContext, key_id: &str) -> Result<[u8; 32], String> {
    if let Some(cached) = KEYS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(key_id)
        .copied()
    {
        return Ok(cached);
    }
    let secret = platform::fetch_workbuddy_at_rest_secret(ctx)?;
    let (derived_id, key_bytes) = derive_workbuddy_key(&secret);
    if derived_id != key_id {
        return Err("WorkBuddy storage key did not match the encrypted sign-in.".into());
    }
    KEYS.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(derived_id, key_bytes);
    Ok(key_bytes)
}

fn decode_b64(value: &Value) -> Result<Vec<u8>, String> {
    let s = value.as_str().ok_or_else(auth_format_err)?;
    STANDARD.decode(s.trim()).map_err(|_| auth_format_err())
}

fn auth_format_err() -> String {
    "WorkBuddy account authentication has an unsupported format.".into()
}
