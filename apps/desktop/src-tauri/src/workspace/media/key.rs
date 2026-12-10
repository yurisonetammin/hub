const TARGET: &str = "Agent HUD/Workspace Media/Gemini";

pub(super) fn read() -> Option<String> {
    hud_core::agents::crypto::read_generic_credential(TARGET)
        .or_else(|| std::env::var("GEMINI_API_KEY").ok())
        .filter(|key| valid(key))
}

pub(super) fn save(key: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let mut target: Vec<u16> = TARGET.encode_utf16().chain([0]).collect();
    if !valid(key) {
        return Err("Enter a valid Gemini API key.".into());
    }
    let mut bytes = key.as_bytes().to_vec();
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    let saved = unsafe { CredWriteW(&entry, 0) };
    bytes.fill(0);
    if saved == 0 {
        return Err("Windows Credential Manager could not store the key.".into());
    }
    Ok(())
}

pub(super) fn clear() -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let target: Vec<u16> = TARGET.encode_utf16().chain([0]).collect();
    if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
        && std::io::Error::last_os_error().raw_os_error() != Some(1168)
    {
        return Err("Windows Credential Manager could not clear the key.".into());
    }
    Ok(())
}

fn valid(key: &str) -> bool {
    (12..=256).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
