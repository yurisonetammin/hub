//! Hooks native WebView2 COM ProcessFailed & NavigationCompleted events.
use super::PageEvent;
use std::sync::Arc;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    },
    NavigationCompletedEventHandler, ProcessFailedEventHandler,
};
use windows::core::BOOL;

type OnEvent = Arc<dyn Fn(PageEvent) + Send + Sync>;

pub(super) fn watch_page(window: &tauri::WebviewWindow, on_event: OnEvent) -> Result<(), String> {
    window
        .with_webview(move |platform| {
            if let Err(err) = register(&platform, on_event) {
                tracing::warn!("WebView2 CoreWebView2 registration failed: {err}");
            }
        })
        .map_err(|err| err.to_string())
}

fn lost_reason(kind: COREWEBVIEW2_PROCESS_FAILED_KIND) -> Option<&'static str> {
    match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => Some("render process exited"),
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => {
            Some("render process unresponsive")
        }
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => Some("browser process exited"),
        _ => None,
    }
}

fn register(
    platform: &tauri::webview::PlatformWebview,
    on_event: OnEvent,
) -> windows::core::Result<()> {
    let webview = unsafe { platform.controller().CoreWebView2() }?;
    let mut token = 0i64;
    let on_fail_cb = Arc::clone(&on_event);
    let fail_handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        unsafe { args.ProcessFailedKind(&mut kind) }?;
        if let Some(reason) = lost_reason(kind) {
            on_fail_cb(PageEvent::Lost(reason));
        }
        Ok(())
    }));
    unsafe { webview.add_ProcessFailed(&fail_handler, &mut token) }?;

    let load_handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut success = BOOL::default();
        unsafe { args.IsSuccess(&mut success) }?;
        on_event(PageEvent::Loaded(success.as_bool()));
        Ok(())
    }));
    unsafe { webview.add_NavigationCompleted(&load_handler, &mut token) }?;
    Ok(())
}
