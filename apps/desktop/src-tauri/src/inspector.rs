pub(crate) mod clipboard;
mod http;

use crate::mcp::{McpHost, MessageReceipt};
use base64::{engine::general_purpose::STANDARD, Engine};
use hud_platform_win::acl::{private_directory, private_file};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

const EVENT: &str = "hud://inspector";
const MAX_PNG_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 24_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserCapture {
    text: String,
    image: Option<String>,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Clone, Serialize)]
struct CaptureDraft {
    id: String,
    #[serde(flatten)]
    capture: BrowserCapture,
}

#[derive(Clone)]
pub struct Inspector {
    token: Arc<String>,
    port: Arc<Mutex<Option<u16>>>,
    draft: Arc<Mutex<Option<CaptureDraft>>>,
    attachments: Arc<PathBuf>,
}

impl Inspector {
    pub fn new(directory: &Path) -> Self {
        let directory = directory.join("inspector");
        let token = inspector_token(&directory).unwrap_or_else(|error| {
            tracing::warn!("Inspector connection unavailable: {error}");
            String::new()
        });
        let attachments = directory.join("attachments");
        if private_directory(&attachments).is_ok() {
            prune_attachments(&attachments);
        }
        Self {
            token: Arc::new(token),
            port: Arc::new(Mutex::new(None)),
            draft: Arc::new(Mutex::new(None)),
            attachments: Arc::new(attachments),
        }
    }

    pub fn start(&self, app: AppHandle) {
        if self.token.is_empty() {
            return;
        }
        let inspector = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = http::listen(inspector, app).await {
                tracing::warn!("Inspector bridge could not start: {err}");
            }
        });
    }

    fn receive(&self, app: &AppHandle, capture: BrowserCapture) -> Result<(), String> {
        if capture.text.trim().is_empty() || capture.text.len() > MAX_TEXT_BYTES {
            return Err("The browser capture text is empty or exceeds the size limit".into());
        }
        if let Some(image) = capture.image.as_deref() {
            decode_png(image)?;
        }
        self.publish(app, capture)
    }

    fn publish(&self, app: &AppHandle, capture: BrowserCapture) -> Result<(), String> {
        let workspace = capture.target.as_deref() == Some("workspace");
        let draft = CaptureDraft {
            id: uuid::Uuid::new_v4().to_string(),
            capture,
        };
        *self.draft.lock().map_err(|e| e.to_string())? = Some(draft.clone());
        if workspace {
            if let Err(error) = crate::standalone_windows::open_workspace(app) {
                self.clear(&draft.id);
                return Err(error);
            }
            let queued = self.draft.lock().map_err(|e| e.to_string())?.as_ref().map(|item| item.id.clone());
            if queued.as_deref() != Some(draft.id.as_str()) {
                return Err("The inspector draft was discarded.".into());
            }
            if let Some(window) = app.get_webview_window("hud-workspace") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
                let _ = window.emit("workspace://inspector-draft", &draft);
            }
            return Ok(());
        }
        if let Some(shared) = app.try_state::<crate::AppSharedState>() {
            let _ = shared.manager.set_rail_collapsed(false);
            crate::position_windows(app, &shared.manager.config(), false);
        }
        if let Some(shared) = app.try_state::<crate::AppSharedState>() {
            if let Some(screen) = shared.manager.screens().into_iter().find(|s| s.is_target) {
                let _ = shared.manager.set_screen_drawer_open(&screen.screen_id, true);
                if let Some(canvas) = app.get_webview_window(&screen.window_label) {
                    let _ = canvas.emit(EVENT, ());
                }
            }
        }
        Ok(())
    }

    fn clear(&self, id: &str) {
        if let Ok(mut draft) = self.draft.lock() {
            if draft.as_ref().is_some_and(|draft| draft.id == id) {
                *draft = None;
            }
        }
    }

    fn save_image(&self, image: &str) -> Result<PathBuf, String> {
        let png = decode_png(image)?;
        let path = self
            .attachments
            .join(format!("{}.png", uuid::Uuid::new_v4()));
        private_directory(self.attachments.as_path())?;
        private_file(&path, true)
            .and_then(|mut file| file.write_all(&png))
            .map_err(|e| format!("Could not save the attachment: {e}"))?;
        Ok(path)
    }
}

fn inspector_token(directory: &Path) -> Result<String, String> {
    private_directory(directory)?;
    let path = directory.join("capture.token");
    let mut file = private_file(&path, false).map_err(|e| e.to_string())?;
    let mut saved = String::new();
    (&mut file)
        .take(65)
        .read_to_string(&mut saved)
        .map_err(|e| e.to_string())?;
    if saved.len() == 64 && saved.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(saved);
    }
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    file.set_len(0)
        .and_then(|()| file.rewind())
        .and_then(|()| file.write_all(token.as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(token)
}

fn decode_png(image: &str) -> Result<Vec<u8>, String> {
    if image.len() > MAX_PNG_BYTES.div_ceil(3) * 4 {
        return Err("The PNG exceeds 4 MB".into());
    }
    let png = STANDARD.decode(image).map_err(|_| "Invalid PNG encoding")?;
    if png.len() > MAX_PNG_BYTES
        || png.len() < 33
        || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR")
    {
        return Err("The image must be a PNG under 4 MB".into());
    }
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    if !(1..=2560).contains(&width) || !(1..=2560).contains(&height) {
        return Err("The PNG dimensions exceed 2560 pixels".into());
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2560);
    limits.max_image_height = Some(2560);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| "The PNG is corrupt or incomplete")?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};

    #[test]
    fn validates_png_body_dimensions_encoding_and_size() {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&[0, 0, 0, 255], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(decode_png(&STANDARD.encode(&png)).unwrap(), png);
        assert!(decode_png(&STANDARD.encode(&png[..33])).is_err());
        png[16..20].copy_from_slice(&2561_u32.to_be_bytes());
        assert!(decode_png(&STANDARD.encode(png)).is_err());
        assert!(decode_png("?").is_err());
        assert!(decode_png(&"A".repeat(MAX_PNG_BYTES.div_ceil(3) * 4 + 1)).is_err());
    }
}

fn prune_attachments(directory: &Path) {
    let cutoff = SystemTime::now() - Duration::from_secs(7 * 24 * 60 * 60);
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("png")
            || path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| uuid::Uuid::parse_str(stem).ok())
                .is_none()
        {
            continue;
        }
        if entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| time < cutoff)
        {
            let _ = fs::remove_file(path);
        }
    }
}

fn drawer_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label().starts_with("hud-rail") {
        Ok(())
    } else {
        Err("Open the Agent HUD drawer to use Inspector.".into())
    }
}

#[tauri::command]
pub fn inspector_info(
    window: WebviewWindow,
    inspector: State<'_, Inspector>,
) -> Result<Value, String> {
    drawer_only(&window)?;
    let port = *inspector.port.lock().map_err(|e| e.to_string())?;
    Ok(json!({
        "endpoint": port.map(|port| format!("http://127.0.0.1:{port}/capture")),
        "token": inspector.token.as_str(),
    }))
}

#[tauri::command]
pub fn take_workspace_inspector_draft(
    window: WebviewWindow,
    inspector: State<'_, Inspector>,
) -> Result<Value, String> {
    if window.label() != "hud-workspace" {
        return Err("Open the project workbench to read this draft.".into());
    }
    let mut draft = inspector.draft.lock().map_err(|e| e.to_string())?;
    let take = draft.clone().filter(|item| item.capture.target.as_deref() == Some("workspace"));
    if take.is_some() {
        *draft = None;
    }
    Ok(json!(take))
}

#[tauri::command]
pub fn inspector_draft(
    window: WebviewWindow,
    inspector: State<'_, Inspector>,
) -> Result<Value, String> {
    drawer_only(&window)?;
    let draft = inspector.draft.lock().map_err(|e| e.to_string())?;
    Ok(json!(*draft))
}

#[tauri::command]
pub fn discard_inspector_draft(
    window: WebviewWindow,
    inspector: State<'_, Inspector>,
    id: String,
) -> Result<(), String> {
    drawer_only(&window)?;
    inspector.clear(&id);
    Ok(())
}

#[tauri::command]
pub async fn send_inspector_message(
    window: WebviewWindow,
    inspector: State<'_, Inspector>,
    mcp: State<'_, McpHost>,
    to: String,
    text: String,
    image: Option<String>,
    draft_id: Option<String>,
) -> Result<MessageReceipt, String> {
    drawer_only(&window)?;
    let inspector = inspector.inner().clone();
    let mcp = mcp.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if text.len() > MAX_TEXT_BYTES || (text.trim().is_empty() && image.is_none()) {
            return Err("Write a message or include an image under the size limit.".into());
        }
        let mut message = text;
        let attachment = image
            .as_deref()
            .map(|image| inspector.save_image(image))
            .transpose()?;
        if let Some(path) = &attachment {
            message.push_str(&format!("\n\nLocal PNG attachment: {}", path.display()));
        }
        let result = mcp.user_send(&to, &message);
        if result
            .as_ref()
            .is_ok_and(|receipt| receipt.state != "failed")
        {
            if let Some(id) = draft_id {
                inspector.clear(&id);
            }
        } else if let Some(path) = attachment {
            let _ = fs::remove_file(path);
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}
