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
        let mut input = vec![json!({"type":"text","text":job.prompt})];
        if let Some(source) = &job.source {
            let (path, mime) = store.media_asset(source).map_err(Error::Rejected)?;
            let bytes = std::fs::File::open(path)
                .and_then(|file| {
                    let mut buf = Vec::new();
                    file.take(8 * 1024 * 1024 + 1).read_to_end(&mut buf)?;
                    Ok(buf)
                })
                .map_err(|_| Error::Rejected("Could not read the source image.".into()))?;
            if bytes.len() > 8 * 1024 * 1024 {
                return Err(Error::Rejected("The source image exceeds 8 MB.".into()));
            }
            input.insert(
                0,
                json!({"type":"image","data":STANDARD.encode(bytes),"mime_type":mime}),
            );
            input[1]["text"] = json!(format!(
                "Use the provided image as the opening frame. {}",
                job.prompt
            ));
        }
        let body = if job.kind == "image" {
            json!({"model":"gemini-nano-banana-3","input":input,"store":false,"response_format":{"type":"image","aspect_ratio":job.aspect,"image_size":"1K","mime_type":"image/png"}})
        } else {
            json!({"model":"gemini-omni-1.2-flash","input":input,"store":true,"response_format":{"type":"video","aspect_ratio":job.aspect,"resolution":"720p","duration":"5s","delivery":"uri"}})
        };
        self.request(self.client.post(BASE).json(&body))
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

fn read_response(response: reqwest::blocking::Response) -> Result<Vec<u8>, Error> {
    let code = response.status();
    if !code.is_success() {
        let message = format!(
            "Gemini returned HTTP {}. Check key access and the model's availability.",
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
