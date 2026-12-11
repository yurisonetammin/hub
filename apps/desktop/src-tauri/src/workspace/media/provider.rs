use super::{MediaJob, Store};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};

const BASE: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";
const FILES: &str = "https://generativelanguage.googleapis.com/v1beta/files";
const LIMIT: u64 = 92 * 1024 * 1024;

pub(super) struct Api {
    client: Client,
    key: String,
}
#[derive(Debug)]
pub(super) enum Error {
    Rejected(String),
    Transport(String),
}

impl Api {
    pub fn new(key: String) -> Result<Self, String> {
        let client = Client::builder()
            .timeout(Duration::from_secs(300))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Could not initialize the Gemini connection.")?;
        Ok(Self { client, key })
    }

    pub fn submit(&self, store: &Store, job: &MediaJob) -> Result<Value, Error> {
        self.request(self.client.post(BASE).json(&gemini_body(store,job)?))
    }

    pub fn poll(&self, id: &str) -> Result<Value, Error> {
        if let Some(file) = id.strip_prefix("files/") {
            validate_id(file)?;
            return self.request(
                self.client
                    .get(format!("{FILES}/{file}"))
                    .timeout(Duration::from_secs(35)),
            );
        }
        validate_id(id)?;
        self.request(
            self.client
                .get(format!("{BASE}/{id}"))
                .timeout(Duration::from_secs(35)),
        )
    }

    pub fn download(&self, id: &str) -> Result<Vec<u8>, Error> {
        let file = id
            .strip_prefix("files/")
            .ok_or_else(|| Error::Rejected("Invalid video file id.".into()))?;
        validate_id(file)?;
        let mut response = self
            .client
            .get(format!("{FILES}/{file}:download?alt=media"))
            .header("x-goog-api-key", &self.key)
            .send()
            .map_err(|_| Error::Transport("Could not download the generated video.".into()))?;
        if response.status().is_redirection() {
            let url = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url::Url::parse(v).ok())
                .filter(|url| {
                    url.scheme() == "https"
                        && url.host_str().is_some_and(|host| {
                            host == "storage.googleapis.com"
                                || host.ends_with(".googleusercontent.com")
                        })
                })
                .ok_or_else(|| {
                    Error::Rejected("Gemini returned an unexpected download location.".into())
                })?;
            response =
                self.client.get(url).send().map_err(|_| {
                    Error::Transport("Could not download the generated video.".into())
                })?;
        }
        read_response(response)
    }

    fn request(&self, request: RequestBuilder) -> Result<Value, Error> {
        let response = request
            .header("x-goog-api-key", &self.key)
            .header("Api-Revision", "2026-05-20")
            .send()
            .map_err(|_| Error::Transport("Gemini did not confirm the request.".into()))?;
        serde_json::from_slice(&read_response(response)?)
            .map_err(|_| Error::Transport("Gemini returned an invalid response.".into()))
    }
}

fn validate_id(id: &str) -> Result<(), Error> {
    if id.is_empty()
        || id.len() > 256
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(Error::Rejected(
            "The provider returned an invalid interaction id.".into(),
        ));
    }
    Ok(())
}

fn gemini_body(store: &Store, job: &MediaJob) -> Result<Value, Error> {
    let mut input = vec![json!({"type":"text","text":job.prompt})];
    if let Some((bytes, mime)) = reference(store, job)? {
        input.insert(
            0,
            json!({"type":"image","data":STANDARD.encode(bytes),"mime_type":mime}),
        );
        if job.kind == "video" {
            input[1]["text"] = json!(format!("Use the provided image as the opening frame. {}", job.prompt));
        }
    }
    let body = if job.kind == "image" {
        json!({"model":job.model.as_deref().unwrap_or("gemini-nano-banana-3"),"input":input,"store":false,"response_format":{"type":"image","aspect_ratio":job.aspect,"image_size":job.params.resolution.as_deref().unwrap_or("1K"),"mime_type":"image/png"}})
    } else {
        json!({"model":job.model.as_deref().unwrap_or("gemini-omni-1.2-flash"),"input":input,"store":true,"response_format":{"type":"video","aspect_ratio":job.aspect,"resolution":job.params.resolution.as_deref().unwrap_or("720p"),"duration":format!("{}s", job.params.duration.unwrap_or(5)),"delivery":"uri"}})
    };
    Ok(body)
}

pub(super) fn reference(store: &Store, job: &MediaJob) -> Result<Option<(Vec<u8>, &'static str)>, Error> {
    if let Some(path) = &job.source_path {
        return super::local_ref::read_reference(store,path).map(Some).map_err(Error::Rejected);
    }
    let Some(source) = &job.source else { return Ok(None); };
    let (path, _) = store.media_asset(source).map_err(Error::Rejected)?;
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|file| file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|_| Error::Rejected("Could not read the source image.".into()))?;
    let mime = super::local_ref::sniff(&bytes).map_err(Error::Rejected)?;
    Ok(Some((bytes,mime)))
}

fn read_response(response: reqwest::blocking::Response) -> Result<Vec<u8>, Error> {
    read_provider_response(response, "Gemini")
}

pub(super) fn read_provider_response(response: reqwest::blocking::Response, provider: &str) -> Result<Vec<u8>, Error> {
    let code = response.status();
    if !code.is_success() {
        let message = format!(
            "{provider} returned HTTP {}. Check key access and the model's availability.",
            code.as_u16()
        );
        return Err(if code.is_server_error() || code.as_u16() == 429 {
            Error::Transport(message)
        } else {
            Error::Rejected(message)
        });
    }
    let mut bytes = Vec::new();
    response
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport("Could not read the provider response.".into()))?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Rejected(
            "The provider response exceeds the supported size.".into(),
        ));
    }
    Ok(bytes)
}

pub(super) fn file_result<'a>(reply: &'a Value, kind: &str) -> Option<(&'a str, &'a str)> {
    reply["steps"]
        .as_array()?
        .iter()
        .filter(|step| step["type"] == "model_output")
        .flat_map(|step| step["content"].as_array().into_iter().flatten())
        .find_map(|part| {
            if part["type"] == kind {
                Some((part["mime_type"].as_str()?, part["data"].as_str()?))
            } else {
                None
            }
        })
}

pub(super) fn video_file(reply: &Value) -> Option<String> {
    let uri = reply["steps"]
        .as_array()?
        .iter()
        .filter(|step| step["type"] == "model_output")
        .flat_map(|step| step["content"].as_array().into_iter().flatten())
        .find_map(|part| {
            if part["type"] == "video" {
                part["uri"].as_str()
            } else {
                None
            }
        })?;
    let file = if let Some(name) = uri.strip_prefix("files/") {
        name.to_owned()
    } else {
        let uri = url::Url::parse(uri).ok()?;
        if uri.scheme() != "https" || uri.host_str() != Some("generativelanguage.googleapis.com") {
            return None;
        }
        uri.path()
            .strip_prefix("/v1beta/files/")?
            .trim_end_matches(":download")
            .to_owned()
    };
    validate_id(&file).ok()?;
    Some(format!("files/{file}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn imported_reference_bytes_and_video_options_are_in_the_provider_payload() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(dir.path(),"Main").unwrap();
        let png = b"\x89PNG\r\n\x1a\ntest reference";
        let (path,_) = super::super::local_ref::store_reference(&store.media_directory().unwrap(),png).unwrap();
        let id = super::super::options::drafts(&store,&room,"video","Animate it","16:9",None,super::super::options::Options {
            source_path: Some(path.to_string_lossy().into_owned()), model: Some("custom-model".into()),
            resolution: Some("1080p".into()),duration: Some(8),..Default::default()
        }).unwrap();
        store.media_approve(&id).unwrap();
        let job = store.media_claim(true,false).unwrap().unwrap();
        let body = gemini_body(&store,&job).unwrap();
        assert_eq!(body["input"][0]["data"],STANDARD.encode(png));
        assert_eq!(body["input"][0]["mime_type"],"image/png");
        assert_eq!(body["model"],"custom-model");
        assert_eq!(body["response_format"]["resolution"],"1080p");
        assert_eq!(body["response_format"]["duration"],"8s");
    }
}
