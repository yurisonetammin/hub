#[path = "media/key_windows.rs"]
mod key;
mod openai;
pub(super) mod options;
mod stream;
mod dimensions;
pub(super) mod local_ref;
mod provider;
pub(super) mod transfer;

use super::{bounded, canonical_id, store::MediaJob, Store};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
mod worker;
pub(super) use worker::step;
use worker::Output;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Snapshot {
        room: String,
    },
    SetKey { key: String, provider: Option<String>, endpoint: Option<String> },
    ClearKey { provider: Option<String> },
    Limits {
        images: u32,
        videos: u32,
    },
    Draft {
        room: String,
        media: String,
        prompt: String,
        aspect: String,
        source: Option<String>,
        #[serde(flatten)]
        options: options::Options,
    },
    Approve {
        job: String,
    },
    Cancel {
        job: String,
    },
    Preview {
        job: String,
    },
    StreamAsset { job: String },
    Open {
        job: String,
    },
    ImportReference {
        #[serde(default)]
        data_base64: Option<String>,
        #[serde(default)]
        file_path: Option<String>,
    },
    ExportToProject {
        room: String,
        job: String,
        relative_path: String,
        target_bot: Option<String>,
    },
}

pub(super) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::Snapshot { room } => Ok(json!({
            "jobs":store.media_list(&room)?,"keyReady":key::read().is_some(),"openaiReady":key::openai().is_some(),"limits":store.media_limits(None)?,"eventSeq":store.event_seq()
        })),
        Action::SetKey { key, provider, endpoint } => {
            match provider.as_deref() {
                None | Some("gemini") => key::save(key.trim())?,
                Some("openai") => key::save_openai(key.trim(),endpoint.as_deref())?,
                _ => return Err("Unknown credential provider.".into()),
            }
            Ok(json!(true))
        }
        Action::ClearKey { provider } => {
            key::clear(provider.as_deref())?;
            Ok(json!(true))
        }
        Action::Limits { images, videos } => store.media_limits(Some((images, videos))),
        Action::Draft {
            room,
            media,
            prompt,
            aspect,
            source, options,
        } => Ok(json!(options::drafts(store,&room,&media,&prompt,&aspect,source.as_deref(),options)?)),
        Action::Approve { job } => {
            let job = canonical_id(&job)?;
            let provider: String = store.connect()?.query_row("SELECT provider FROM media_job WHERE id=?1",[&job],|row| row.get(0))
                .map_err(crate::workspace::store::error)?;
            let ready = if provider == "openai" { key::openai().is_some() } else { key::read().is_some() };
            if !ready { return Err("Connect an API key for this media provider first.".into()); }
            store.media_approve(&job)?;
            Ok(json!(true))
        }
        Action::Cancel { job } => {
            store.media_cancel(&canonical_id(&job)?)?;
            Ok(json!(true))
        }
        Action::Preview { job } => {
            let (path, mime) = store.media_asset(&canonical_id(&job)?)?;
            if !mime.starts_with("image/") {
                return Err("Open the video in the Windows player.".into());
            }
            let mut data = Vec::new();
            std::fs::File::open(path)
                .and_then(|file| file.take(8 * 1024 * 1024 + 1).read_to_end(&mut data))
                .map_err(|err| err.to_string())?;
            if data.len() > 8 * 1024 * 1024 {
                return Err("Open this large image in the Windows viewer.".into());
            }
            Ok(json!(format!(
                "data:{mime};base64,{}",
                STANDARD.encode(data)
            )))
        }
        Action::ImportReference { data_base64, file_path } => transfer::import(store, data_base64.as_deref(), file_path.as_deref()),
        Action::ExportToProject { room, job, relative_path, target_bot } =>
            transfer::export_job(store, &room, &canonical_id(&job)?, &relative_path, target_bot.as_deref()),
        Action::StreamAsset { job } => stream::url(store, &canonical_id(&job)?),
        Action::Open { job } => {
            let (path, _) = store.media_asset(&canonical_id(&job)?)?;
            let file: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str())
                .chain([0])
                .collect();
            let result = unsafe {
                windows_sys::Win32::UI::Shell::ShellExecuteW(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    file.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                )
            };
            if result as isize <= 32 {
                return Err("Windows could not open the generated file.".into());
            }
            Ok(json!(true))
        }
    }
}

pub(super) fn draft(
    store: &Store,
    room: &str,
    kind: &str,
    prompt: &str,
    aspect: &str,
    source: Option<&str>,
    task: Option<&str>,
) -> Result<String, String> {
    validate_shape(kind,aspect)?;
    let source = source.map(canonical_id).transpose()?;
    store.media_add(
        room,
        kind,
        bounded(prompt, 10000)?,
        aspect,
        source.as_deref(),
        task,
    )
}

fn validate_shape(kind: &str, aspect: &str) -> Result<(), String> {
    if matches!((kind,aspect), ("image","1:1" | "16:9" | "9:16") | ("video","16:9" | "9:16")) { Ok(()) }
    else { Err("Choose a supported output type and aspect ratio.".into()) }
}
