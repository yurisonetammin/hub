//! TRAE and TRAE CN local workspace scanner & delegated quota polling (`trae_auth`).
use super::trae_auth;
use crate::agents::common::{file_mtime_ms, is_recently_modified};
use crate::agents::crypto::aes_128_cbc_open;
use crate::agents::types::{
    AccountQuotaView, ScanContext, ScanOutput, SessionDelta, TrackerState,
};
use crate::protocol::{AgentKind, SessionStatus};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::digest::{digest, SHA512};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const HEADER_AES: [u8; 6] = [116, 99, 5, 16, 0, 0];
const HEADER_PRIV: [u8; 6] = [18, 57, 32, 32, 2, 3];
const AES_A: [u8; 64] = [
    82, 9, 106, 213, 48, 54, 165, 56, 191, 64, 163, 158, 129, 243, 215, 251, 124, 227, 57, 130,
    155, 47, 255, 135, 52, 142, 67, 68, 196, 222, 233, 203, 84, 123, 148, 50, 166, 194, 35, 61,
    238, 76, 149, 11, 66, 250, 195, 78, 8, 46, 161, 102, 40, 217, 36, 178, 118, 91, 162, 73, 109,
    139, 209, 37,
];
const AES_B: [u8; 64] = [
    31, 221, 168, 51, 136, 7, 199, 49, 177, 18, 16, 89, 39, 128, 236, 95, 96, 81, 127, 169, 25,
    181, 74, 13, 45, 229, 122, 159, 147, 201, 156, 239, 160, 224, 59, 77, 174, 42, 245, 176, 200,
    235, 187, 60, 131, 83, 153, 97, 23, 43, 4, 126, 186, 119, 214, 38, 225, 105, 20, 99, 85, 33,
    12, 125,
];
const PRIV_A: [u8; 64] = [
    191, 192, 216, 250, 122, 246, 220, 97, 31, 254, 98, 27, 8, 72, 71, 176, 135, 99, 96, 18, 127,
    101, 203, 104, 211, 102, 191, 125, 37, 72, 150, 156, 51, 229, 121, 35, 17, 153, 141, 177, 110,
    131, 150, 128, 172, 255, 254, 6, 18, 140, 55, 62, 236, 249, 135, 64, 135, 12, 117, 4, 89, 149,
    168, 209,
];
const PRIV_B: [u8; 64] = [
    246, 204, 26, 232, 232, 70, 129, 109, 223, 146, 169, 242, 23, 241, 105, 145, 50, 196, 165, 42,
    254, 120, 3, 54, 244, 207, 209, 85, 53, 6, 138, 106, 175, 148, 31, 204, 186, 186, 165, 182, 87,
    142, 49, 10, 39, 110, 26, 154, 86, 56, 173, 125, 18, 64, 198, 225, 99, 99, 83, 82, 191, 134,
    76, 170,
];

pub(crate) fn decrypt_byte_crypto(encoded: &str) -> Option<Vec<u8>> {
    let raw = STANDARD.decode(encoded.trim()).ok()?;
    if raw.len() <= 38 || !(raw.len() - 38).is_multiple_of(16) {
        return None;
    }
    let header: [u8; 6] = raw[..6].try_into().ok()?;
    let (a, b) = match header {
        HEADER_AES => (&AES_A, &AES_B),
        HEADER_PRIV => (&PRIV_A, &PRIV_B),
        _ => return None,
    };
    let mut salt = [0u8; 64];
    for i in 0..64 {
        salt[i] = a[i] ^ b[i];
    }
    let key_hash = digest(&SHA512, &raw[6..38]);
    let mut merged_in = [0u8; 128];
    merged_in[..64].copy_from_slice(key_hash.as_ref());
    merged_in[64..].copy_from_slice(&salt);
    let merged = digest(&SHA512, &merged_in);
    let aes_key: &[u8; 16] = merged.as_ref()[..16].try_into().ok()?;
    let iv: &[u8; 16] = merged.as_ref()[16..32].try_into().ok()?;
    let plain = aes_128_cbc_open(aes_key, iv, &raw[38..])?;
    if plain.len() < 64 {
        return None;
    }
    (digest(&SHA512, &plain[64..]).as_ref() == &plain[..64]).then(|| plain[64..].to_vec())
}

const TRAE_SCAN: [(&str, AgentKind, &str, &[&str]); 2] = [
    ("trae", AgentKind::Trae, "TRAE", &["Trae", "TRAE", "TRAE SOLO"]),
    ("trae_cn", AgentKind::TraeCn, "TRAE CN", &["Trae CN", "TRAE CN", "TRAE SOLO CN"]),
];

pub fn scan(ctx: &ScanContext, _tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    let Some(ref appdata) = ctx.appdata else { return out };
    for (id_prefix, agent, label, dirs) in TRAE_SCAN {
        for dir_name in dirs {
            let ws_root = appdata.join(dir_name).join("User").join("workspaceStorage");
            let Ok(entries) = fs::read_dir(&ws_root) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() || !is_recently_modified(&p, 15 * 60) {
                    continue;
                }
                let folder_id = p.file_name().and_then(|s| s.to_str()).unwrap_or("ws");
                let cwd = read_workspace_folder(&p.join("workspace.json"));
                let mut delta = SessionDelta::new(
                    agent,
                    format!("{id_prefix}:ws:{folder_id}"),
                    SessionStatus::Running,
                    format!("{label} IDE 工作区活跃"),
                    file_mtime_ms(&p),
                );
                delta.cwd = cwd;
                delta.client_surface = Some("IDE".into());
                out.sessions.push(delta);
            }
        }
    }
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    trae_auth::poll_accounts(ctx)
}

fn read_workspace_folder(path: &Path) -> Option<String> {
    let val: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let uri = val["folder"].as_str()?;
    if let Ok(u) = url::Url::parse(uri) {
        if let Ok(p) = u.to_file_path() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    Some(PathBuf::from(uri).to_string_lossy().into_owned())
}
