use super::{
    key,
    provider::{self, Api, Error},
    MediaJob, Store,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::io::Write;

pub(in crate::workspace) fn step(store: &Store) -> Result<(), String> {
    let gemini = key::read().map(Api::new).transpose()?;
    let openai = key::openai();
    if let Some(api) = &gemini {
        for job in store.media_pending()? {
            let Some(remote) = job.remote.as_deref() else {
                continue;
            };
            let result = api.poll(remote).and_then(|value| {
                if remote.starts_with("files/") {
                    return match value["state"].as_str() {
                        Some("ACTIVE") => api
                            .download(remote)
                            .map(|data| Output::Bytes("video/mp4".into(), data)),
                        Some("FAILED") => Ok(Output::Failed),
                        _ => Ok(Output::Pending(remote.into())),
                    };
                }
                Ok(response(&job, &value))
            });
            finish(store, &job, result, false)?;
        }
    }
    if let Some(job) = store.media_claim(gemini.is_some(), openai.is_some())? {
        let result = match (job.provider.as_str(), gemini.as_ref(), openai.as_ref()) {
            ("gemini", Some(api), _) => api.submit(store, &job).map(|value| response(&job, &value)),
            ("openai", _, Some(auth)) => super::openai::submit(store, &job, auth),
            _ => Err(Error::Rejected("Media provider credential unavailable.".into())),
        };
        finish(store, &job, result, true)?;
    }
    Ok(())
}

pub(super) enum Output {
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
        Ok(Output::Pending(remote)) => store.media_state(&job.id, "remote", Some(&remote), None, None),
        Ok(Output::Failed) => store.media_state(
            &job.id,
            "failed",
            None,
            None,
            Some("The provider returned no usable media output."),
        ),
        Ok(Output::Bytes(mime, data)) => match save(store, job, &mime, &data) {
            Ok(name) => store.media_state(&job.id, "completed", None, Some((&name, &mime)), None),
            Err(detail) => store.media_state(&job.id, "failed", None, None, Some(&detail)),
        },
        Err(Error::Rejected(detail)) => store.media_state(&job.id, "failed", None, None, Some(&detail)),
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
        ("image", "image/webp") if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") => "webp",
        ("video", "video/mp4") if data.get(4..8) == Some(b"ftyp") => "mp4",
        _ => return Err("The provider returned an unsupported media format.".into()),
    };
    let folder = store.media_directory()?;
    hud_platform_win::acl::private_directory(&folder)?;
    let name = format!("{}.{extension}", job.id);
    let mut temp = tempfile::NamedTempFile::new_in(&folder).map_err(|err| err.to_string())?;
    hud_platform_win::acl::private_file(temp.path(), false).map_err(|error| error.to_string())?;
    temp.write_all(data)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|err| err.to_string())?;
    temp.persist(folder.join(&name)).map_err(|err| err.to_string())?;
    Ok(name)
}
