use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

use super::{
    key::OpenAi,
    provider::{read_provider_response, reference, Error},
    MediaJob, Store,
};

pub(super) fn submit(store: &Store, job: &MediaJob, auth: &OpenAi) -> Result<super::Output, Error> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Rejected("Could not initialize the images API connection.".into()))?;
    let model = job.model.as_deref().unwrap_or("gpt-image-2");
    let size = size(job);
    let request = if let Some((image, mime)) = reference(store, job)? {
        let boundary = uuid::Uuid::new_v4().simple().to_string();
        let mut body = Vec::with_capacity(image.len() + job.prompt.len() + 1024);
        for (key, value) in [
            ("model", model),
            ("prompt", job.prompt.as_str()),
            ("size", size),
            ("n", "1"),
        ] {
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n")
                    .as_bytes(),
            );
        }
        let extension = match mime {
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => "png",
        };
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"reference.{extension}\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
        body.extend_from_slice(&image);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        client
            .post(format!("{}/images/edits", auth.endpoint))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
    } else {
        let mut body = json!({"model":model,"prompt":job.prompt,"size":size,"n":1});
        if !model.starts_with("gpt-image") {
            body["response_format"] = json!("b64_json");
        }
        client
            .post(format!("{}/images/generations", auth.endpoint))
            .json(&body)
    };
    let response = request
        .bearer_auth(&auth.key)
        .send()
        .map_err(|_| Error::Transport("The images API did not confirm the request.".into()))?;
    let data = read_provider_response(response, "OpenAI-compatible API")?;
    let reply: Value = serde_json::from_slice(&data)
        .map_err(|_| Error::Transport("The images API returned invalid JSON.".into()))?;
    let encoded = reply["data"][0]["b64_json"]
        .as_str()
        .ok_or_else(|| Error::Rejected("The images API did not return base64 output.".into()))?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| Error::Rejected("Invalid images API output.".into()))?;
    let mime = if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "image/png"
    };
    Ok(super::Output::Bytes(mime.into(), bytes))
}

fn size(job: &MediaJob) -> &'static str {
    match (job.params.resolution.as_deref(), job.aspect.as_str()) {
        (Some("2K"), "16:9") => "2048x1152",
        (Some("2K"), "9:16") => "1152x2048",
        (Some("2K"), _) => "2048x2048",
        (_, "16:9") => "1536x1024",
        (_, "9:16") => "1024x1536",
        _ => "1024x1024",
    }
}
