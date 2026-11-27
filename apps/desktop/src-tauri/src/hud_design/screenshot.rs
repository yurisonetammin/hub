use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    sync::{mpsc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::Win32::{
    System::Com::{IStream, STREAM_SEEK_SET},
    UI::Shell::SHCreateMemStream,
};

pub(super) const LABEL: &str = "hud-preview";
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(8);
type PngReply = mpsc::Sender<Result<Vec<u8>, String>>;

#[derive(Default)]
pub(super) struct Capture {
    pending: Mutex<Option<(String, mpsc::Sender<()>)>>,
    gate: Mutex<()>,
}

impl Capture {
    pub(super) fn ready(&self, key: &str) {
        if let Ok(pending) = self.pending.lock() {
            if let Some((expected, tx)) = pending.as_ref() {
                if key == expected {
                    let _ = tx.send(());
                }
            }
        }
    }

    pub(super) fn png(&self, app: &AppHandle, surface: &str, tab: &str) -> Result<Value, String> {
        let _gate = self
            .gate
            .try_lock()
            .map_err(|_| "A HUD capture is already running")?;
        let key = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = mpsc::channel();
        *self.pending.lock().map_err(|e| e.to_string())? = Some((key.clone(), tx));
        let (width, height) = if surface == "rail" {
            (56., 340.)
        } else {
            (416., 580.)
        };
        let url = WebviewUrl::App(
            format!("index.html?view=hud-preview&surface={surface}&tab={tab}&capture={key}").into(),
        );
        let window = WebviewWindowBuilder::new(app, LABEL, url)
            .title("Agent HUD Layout Preview")
            .inner_size(width, height)
            .focused(false)
            .decorations(false)
            .skip_taskbar(true)
            .resizable(false)
            .build();
        let result = match window {
            Ok(window) => {
                let result = rx
                    .recv_timeout(CAPTURE_TIMEOUT)
                    .map_err(|_| "The redacted preview did not finish rendering".to_owned())
                    .and_then(|_| capture_png(&window));
                let _ = window.destroy();
                result
            }
            Err(err) => Err(format!("Could not open the redacted preview: {err}")),
        };
        *self.pending.lock().map_err(|e| e.to_string())? = None;
        Ok(
            json!({"content":[{"type":"image","mimeType":"image/png","data":STANDARD.encode(result?)}]}),
        )
    }
}

fn capture_png(window: &WebviewWindow) -> Result<Vec<u8>, String> {
    let (tx, rx) = mpsc::channel();
    window
        .with_webview(move |platform| {
            if let Err(err) = prepare(platform, &tx) {
                let _ = tx.send(Err(err));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(CAPTURE_TIMEOUT)
        .map_err(|_| "WebView2 capture timed out".to_owned())?
}

fn prepare(platform: tauri::webview::PlatformWebview, tx: &PngReply) -> Result<(), String> {
    let webview = unsafe { platform.controller().CoreWebView2() }.map_err(|e| e.to_string())?;
    let stream = unsafe { SHCreateMemStream(None) }.ok_or("Could not allocate the PNG stream")?;
    let output = stream.clone();
    let callback_tx = tx.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let result = result
            .map_err(|e| e.to_string())
            .and_then(|_| read_png(&output));
        let _ = callback_tx.send(result);
        Ok(())
    }));
    unsafe {
        webview.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
    }
    .map_err(|e| e.to_string())
}

fn read_png(stream: &IStream) -> Result<Vec<u8>, String> {
    unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }.map_err(|e| e.to_string())?;
    let mut png = Vec::new();
    let mut bytes = [0_u8; 16 * 1024];
    loop {
        let mut count = 0;
        unsafe {
            stream.Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut count),
            )
        }
        .ok()
        .map_err(|e| e.to_string())?;
        png.extend_from_slice(&bytes[..count as usize]);
        if count < bytes.len() as u32 {
            break;
        }
        if png.len() > 8 * 1024 * 1024 {
            return Err("The HUD capture exceeded 8 MB".into());
        }
    }
    if png.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(png)
    } else {
        Err("WebView2 did not return a PNG".into())
    }
}
