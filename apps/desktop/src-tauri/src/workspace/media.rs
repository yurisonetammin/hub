mod key;
pub(super) mod local_ref;
mod provider;
mod transfer;

use super::{bounded, canonical_id, store::MediaJob, Store};
use base64::{engine::general_purpose::STANDARD, Engine};
use provider::{Api, Error};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Snapshot {
        room: String,
    },
    SetKey {
        key: String,
    },
    ClearKey,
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
    },
}

pub(super) fn command(store: &Store, action: Action) -> Result<Value, String> {
    match action {
        Action::Snapshot { room } => Ok(json!({
            "jobs":store.media_list(&room)?,"keyReady":key::read().is_some(),"limits":store.media_limits(None)?,"eventSeq":store.event_seq()
        })),
        Action::SetKey { key } => {
            key::save(key.trim())?;
            Ok(json!(true))
        }
        Action::ClearKey => {
            key::clear()?;
            Ok(json!(true))
        }
        Action::Limits { images, videos } => store.media_limits(Some((images, videos))),
        Action::Draft {
            room,
            media,
            prompt,
            aspect,
            source,
        } => Ok(json!(draft(
            store,
            &room,
            &media,
            &prompt,
            &aspect,
            source.as_deref(),
            None
        )?)),
        Action::Approve { job } => {
            if key::read().is_none() {
                return Err("Connect a Gemini API key first.".into());
            }
            store.media_approve(&canonical_id(&job)?)?;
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
        Action::ExportToProject { room, job, relative_path } => transfer::export_job(store, &room, &canonical_id(&job)?, &relative_path),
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
    if !matches!(
        (kind, aspect),
        ("image", "1:1" | "16:9" | "9:16") | ("video", "16:9" | "9:16")
    ) {
        return Err("Choose a supported output type and aspect ratio.".into());
    }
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

pub(super) fn step(store: &Store) -> Result<(), String> {
    let Some(key) = key::read() else {
        return Ok(());
    };
    let api = Api::new(key)?;
    for job in store.media_pending()? {
        let Some(remote) = job.remote.as_deref() else {
            continue;
        };
        let result = api.poll(remote).and_then(|value| {
            if remote.starts_with("files/") {
                match value["state"].as_str() {
                    Some("ACTIVE") => {
                        return api
                            .download(remote)
                            .map(|data| Output::Bytes("video/mp4".into(), data))
                    }
                    Some("FAILED") => return Ok(Output::Failed),
                    _ => return Ok(Output::Pending(remote.into())),
                }
            }
            Ok(response(&job, &value))
        });
        finish(store, &job, result, false)?;
    }
    if let Some(job) = store.media_claim()? {
        let result = api.submit(store, &job).map(|value| response(&job, &value));
        finish(store, &job, result, true)?;
    }
    Ok(())
}

enum Output {
    Bytes(String, Vec<u8>),
    Pending(String),
    Failed,
}

fn response(job: &MediaJob, value: &Value) -> Output {
    if let Some((mime, data)) = provider::file_result(value, &job.kind) {
        return STANDARD
            .decode(data)
            .map(|data| Output::Bytes(mime.to_owned(), data))
            .unwrap_or(Output::Failed);
    }
    if job.kind == "video" {
        if let Some(file) = provider::video_file(value) {
            return Output::Pending(file);
        }
    }
    if matches!(value["status"].as_str(), Some("pending" | "in_progress")) {
        if let Some(id) = value["id"].as_str() {
            return Output::Pending(id.into());
        }
    }
    Output::Failed
}

fn finish(
    store: &Store,
    job: &MediaJob,
    result: Result<Output, Error>,
    submitted: bool,
) -> Result<(), String> {
    match result {
        Ok(Output::Pending(remote)) => {
            store.media_state(&job.id, "remote", Some(&remote), None, None)
        }
        Ok(Output::Failed) => store.media_state(
            &job.id,
            "failed",
            None,
            None,
            Some("Gemini returned no usable media output."),
        ),
        Ok(Output::Bytes(mime, data)) => match save(store, job, &mime, &data) {
            Ok(name) => store.media_state(&job.id, "completed", None, Some((&name, &mime)), None),
            Err(detail) => store.media_state(&job.id, "failed", None, None, Some(&detail)),
        },
        Err(Error::Rejected(detail)) => {
            store.media_state(&job.id, "failed", None, None, Some(&detail))
        }
        Err(Error::Transport(detail)) => store.media_state(
            &job.id,
            if submitted { "uncertain" } else { "remote" },
            None,
            None,
            Some(&detail),
        ),
    }
}

fn save(store: &Store, job: &MediaJob, mime: &str, data: &[u8]) -> Result<String, String> {
    let extension = match (job.kind.as_str(), mime) {
        ("image", "image/png") if data.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        ("image", "image/jpeg") if data.starts_with(b"\xff\xd8\xff") => "jpg",
        ("image", "image/webp")
            if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") =>
        {
            "webp"
        }
        ("video", "video/mp4") if data.get(4..8) == Some(b"ftyp") => "mp4",
        _ => return Err("Gemini returned an unsupported media format.".into()),
    };
    let folder = store.media_directory()?;
    hud_platform_win::acl::private_directory(&folder)?;
    let name = format!("{}.{extension}", job.id);
    let mut temp = tempfile::NamedTempFile::new_in(&folder).map_err(|err| err.to_string())?;
    temp.write_all(data)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|err| err.to_string())?;
    temp.persist(folder.join(&name))
        .map_err(|err| err.to_string())?;
    Ok(name)
}
