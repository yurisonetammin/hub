use super::{BrowserCapture, Inspector, MAX_PNG_BYTES, MAX_TEXT_BYTES};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, imageops, ExtendedColorType, ImageEncoder, RgbaImage};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use windows_sys::Win32::System::DataExchange::{
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
};

const CHANGE_EVENT: &str = "hud://clipboard-offer";
const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const MAX_SOURCE_PIXELS: usize = 64_000_000;

#[derive(Default)]
pub(crate) struct ClipboardOffer(AtomicU32);

fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn registered_format(name: &str) -> u32 {
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(name.as_ptr()) }
}

fn available(format: u32) -> bool {
    format != 0 && unsafe { IsClipboardFormatAvailable(format) != 0 }
}

pub(crate) fn start(app: AppHandle, manager: hud_core::HudStateManager) {
    let mut previous = None;
    app.manage(ClipboardOffer::default());
    tauri::async_runtime::spawn(async move {
        let private = registered_format("ExcludeClipboardContentFromMonitorProcessing");
        let png = registered_format("PNG");
        let mut timer = tokio::time::interval(Duration::from_millis(500));
        loop {
            timer.tick().await;
            let offer = app.state::<ClipboardOffer>();
            let enabled = manager.config().clipboard_watch;
            let offered = offer.0.load(Ordering::Acquire);
            if !enabled {
                previous = None;
                if offered != 0 {
                    offer.0.store(0, Ordering::Release);
                    let _ = app.emit(CHANGE_EVENT, false);
                }
                continue;
            }
            let now = sequence();
            if previous
                .replace(now)
                .is_some_and(|previous| previous != now)
            {
                let next = if now != 0
                    && !available(private)
                    && [CF_UNICODETEXT, CF_DIB, CF_DIBV5, png]
                        .into_iter()
                        .any(available)
                {
                    now
                } else {
                    0
                };
                if offered != next {
                    offer.0.store(next, Ordering::Release);
                    let _ = app.emit(CHANGE_EVENT, next != 0);
                }
            }
        }
    });
}

fn capture() -> Result<(u32, BrowserCapture), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|err| err.to_string())?;
    for _ in 0..2 {
        let number = sequence();
        let text = clipboard.get_text().ok().filter(|text| {
            !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES && !text.contains('\0')
        });
        let image = clipboard.get_image().ok();
        if number != sequence() {
            continue;
        }
        if text.is_none() && image.is_none() {
            return Err("The clipboard does not contain text under 24 KB or a supported image.".into());
        }
        return Ok((number, BrowserCapture {
            text: text.unwrap_or_default(),
            image: image.map(encode_png).transpose()?,
            target: None,
        }));
    }
    Err("The clipboard changed during import. Try importing the new content.".into())
}

fn encode_png(image: arboard::ImageData<'_>) -> Result<String, String> {
    if image.width == 0
        || image.height == 0
        || !image
            .width
            .checked_mul(image.height)
            .is_some_and(|pixels| pixels <= MAX_SOURCE_PIXELS)
    {
        return Err("The clipboard image is too large.".into());
    }
    let raw = RgbaImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.bytes.into_owned(),
    )
    .ok_or("Invalid clipboard image")?;
    let scale = (1024.0 / image.width.max(image.height) as f64).min(1.0);
    let pixels = if scale < 1.0 {
        let dimensions = |value| (value as f64 * scale).round().max(1.0) as u32;
        imageops::resize(
            &raw,
            dimensions(image.width),
            dimensions(image.height),
            imageops::FilterType::Triangle,
        )
    } else {
        raw
    };
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            pixels.as_raw(),
            pixels.width(),
            pixels.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|err| err.to_string())?;
    if bytes.len() > MAX_PNG_BYTES {
        return Err("The clipboard PNG exceeds 4 MB.".into());
    }
    Ok(STANDARD.encode(bytes))
}

async fn import(app: AppHandle) -> Result<(), String> {
    let (number, capture) = tauri::async_runtime::spawn_blocking(capture)
        .await
        .map_err(|e| e.to_string())??;
    app.state::<Inspector>().publish(&app, capture)?;
    if number != 0 && app.state::<ClipboardOffer>().0
        .compare_exchange(number, 0, Ordering::AcqRel, Ordering::Acquire).is_ok()
    {
        let _ = app.emit(CHANGE_EVENT, false);
    }
    // Focus the drawer of whichever canvas hosts it: the target screen.
    if let Some(shared) = app.try_state::<crate::AppSharedState>() {
        if let Some(screen) = shared.manager.screens().into_iter().find(|s| s.is_target) {
            if let Some(canvas) = app.get_webview_window(&screen.window_label) {
                return crate::drawer_focus::activate(&canvas);
            }
        }
    }
    Ok(())
}

pub(crate) fn shortcut(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(error) = import(app.clone()).await {
            let _ = app.emit("hud://toast", error);
        }
    });
}

#[tauri::command]
pub(crate) fn clipboard_offer(state: State<'_, ClipboardOffer>) -> bool {
    let offered = state.0.load(Ordering::Acquire);
    offered != 0 && offered == sequence()
}

#[tauri::command]
pub(crate) async fn capture_clipboard(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    if !window.label().starts_with("hud-rail") {
        return Err("Open Agent HUD to import the clipboard.".into());
    }
    import(app).await
}

#[tauri::command]
pub(crate) fn set_clipboard_watch(
    window: WebviewWindow,
    app: AppHandle,
    shared: State<'_, crate::AppSharedState>,
    enabled: bool,
) -> Result<(), String> {
    super::drawer_only(&window)?;
    shared
        .manager
        .update_config(|config| config.clipboard_watch = enabled);
    if !enabled {
        app.state::<ClipboardOffer>().0.store(0, Ordering::Release);
        let _ = app.emit(CHANGE_EVENT, false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_image_is_resized_and_validated_as_an_inspector_attachment() {
        let image = arboard::ImageData {
            width: 2048,
            height: 2,
            bytes: vec![127; 2048 * 2 * 4].into(),
        };
        let encoded = encode_png(image).unwrap();
        let png = super::super::decode_png(&encoded).unwrap();
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1024);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1);
    }
}
