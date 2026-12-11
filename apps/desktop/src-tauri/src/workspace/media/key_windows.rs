const GEMINI: &str = "Agent HUD/Workspace Media/Gemini";
const OPENAI: &str = "Agent HUD/Workspace Media/OpenAI";

#[derive(serde::Deserialize, serde::Serialize)]
pub(super) struct OpenAi {
    pub endpoint: String,
    pub key: String,
}

pub(super) fn openai() -> Option<OpenAi> {
    let content = hud_core::agents::crypto::read_generic_credential(OPENAI)?;
    serde_json::from_str(&content).ok()
}

pub(super) fn save_openai(key: &str, endpoint: Option<&str>) -> Result<(), String> {
    let endpoint = endpoint
        .unwrap_or("https://api.openai.com/v1")
        .trim_end_matches('/');
    let url = url::Url::parse(endpoint).map_err(|_| "Enter a valid HTTPS images API base URL.")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || endpoint.len() > 400
        || !valid(key)
    {
        return Err("Enter a valid key and an HTTPS images API base URL without credentials.".into());
    }
    let data = serde_json::to_string(&OpenAi {
        endpoint: endpoint.to_owned(),
        key: key.to_owned(),
    })
    .map_err(|_| "Could not encode the OpenAI credential.")?;
    write(OPENAI, &data)
}

pub(super) fn read() -> Option<String> {
    hud_core::agents::crypto::read_generic_credential(GEMINI)
        .or_else(|| std::env::var("GEMINI_API_KEY").ok())
        .filter(|key| valid(key))
}

pub(super) fn save(key: &str) -> Result<(), String> {
    if !valid(key) {
        return Err("Enter a valid Gemini API key.".into());
    }
    write(GEMINI, key)
}

fn write(target: &str, key: &str) -> Result<(), String> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };
    let mut target: Vec<u16> = target.encode_utf16().chain([0]).collect();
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

pub(super) fn clear(provider: Option<&str>) -> Result<(), String> {
    let target = match provider {
        Some("openai") => OPENAI,
        None | Some("gemini") => GEMINI,
        _ => return Err("Unknown credential provider.".into()),
    };
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let target: Vec<u16> = target.encode_utf16().chain([0]).collect();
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
