use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{bounded, canonical_id, Store};

#[derive(Default, Deserialize)]
pub(crate) struct Options {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub resolution: Option<String>,
    pub duration: Option<u32>,
    pub count: Option<u32>,
    pub source_path: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub(in crate::workspace) struct Parameters {
    pub resolution: Option<String>,
    pub duration: Option<u32>,
}

pub(super) fn drafts(
    store: &Store,
    room: &str,
    kind: &str,
    prompt: &str,
    aspect: &str,
    source: Option<&str>,
    options: Options,
) -> Result<String, String> {
    super::validate_shape(kind, aspect)?;
    let provider = options.provider.as_deref().unwrap_or("gemini");
    if !matches!(
        (provider, kind),
        ("gemini", "image" | "video") | ("openai", "image")
    ) {
        return Err("The selected media provider does not support this output type.".into());
    }
    let model = options
        .model
        .as_deref()
        .filter(|model| !model.trim().is_empty())
        .map(str::trim);
    if model.is_some_and(|model| {
        model.len() > 100
            || !model
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_./:".contains(&byte))
    }) {
        return Err("Invalid media model name.".into());
    }
    let count = options.count.unwrap_or(1);
    if !(1..=4).contains(&count) || (kind == "video" && count != 1) {
        return Err("Choose one to four images or one video.".into());
    }
    let resolution = options.resolution;
    if resolution.as_deref().is_some_and(|size| match kind {
        "video" => !matches!(size, "720p" | "1080p"),
        _ => !matches!(size, "1K" | "2K"),
    }) || options
        .duration
        .is_some_and(|value| kind != "video" || !matches!(value, 5 | 8 | 10))
    {
        return Err("Choose a supported resolution and duration.".into());
    }
    let source = source.map(canonical_id).transpose()?;
    let source_path = options.source_path.as_deref();
    if let Some(path) = source_path {
        if source.is_some() {
            return Err("Choose one reference image.".into());
        }
        super::local_ref::read_reference(store, path)?;
    }
    let parameters = json!(Parameters {
        resolution,
        duration: options.duration
    })
    .to_string();
    super::super::store::media_options::insert(
        store,
        super::super::store::media_options::DraftBatch {
            room,
            kind,
            prompt: bounded(prompt, 10000)?,
            aspect,
            source: source.as_deref(),
            source_path,
            provider,
            model,
            parameters: &parameters,
            count,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn image_batch_cannot_partially_consume_a_daily_cap() {
        let dir = TempDir::new().unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(dir.path(), "Main").unwrap();
        let job = drafts(
            &store,
            &room,
            "image",
            "Graphic",
            "1:1",
            None,
            Options {
                count: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        store.media_limits(Some((2, 1))).unwrap();
        assert!(store.media_approve(&job).is_err());
        assert!(store
            .media_list(&room)
            .unwrap()
            .iter()
            .all(|job| job["state"] == "draft"));
        store.media_limits(Some((3, 1))).unwrap();
        store.media_approve(&job).unwrap();
        assert_eq!(
            store
                .media_list(&room)
                .unwrap()
                .iter()
                .filter(|job| job["state"] == "queued")
                .count(),
            3
        );
        assert!(store.media_approve(&job).is_err());
    }
}
