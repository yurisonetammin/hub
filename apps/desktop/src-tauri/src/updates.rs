use crate::AppSharedState;
use hud_core::SessionStatus;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};
use tokio::sync::Mutex;

const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub(crate) struct UpdateState(Mutex<Cached>);

#[derive(Default)]
struct Cached {
    checked_at: Option<Instant>,
    update: Option<Update>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub(crate) enum UpdateStatus {
    Unconfigured,
    Portable,
    Current,
    Available {
        version: String,
        notes: Option<String>,
    },
}

fn updater(app: &AppHandle) -> Result<Result<Updater, UpdateStatus>, String> {
    let (Some(endpoint), Some(key)) = (
        option_env!("AGENT_HUD_UPDATE_URL"),
        option_env!("AGENT_HUD_UPDATE_PUBKEY"),
    ) else {
        return Ok(Err(UpdateStatus::Unconfigured));
    };
    let installed = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.parent()
                .map(|folder| folder.join("uninstall.exe").is_file())
        })
        .unwrap_or(false);
    if !installed {
        return Ok(Err(UpdateStatus::Portable));
    }

    let url: url::Url = endpoint
        .parse()
        .map_err(|_| "The update feed URL is invalid.")?;
    if !valid_url(&url) {
        return Err("The update feed requires HTTPS without credentials in the URL.".into());
    }
    if key.trim().is_empty() {
        return Err("The update verification key is missing.".into());
    }
    let updater = app
        .updater_builder()
        .pubkey(key.trim())
        .endpoints(vec![url])
        .map_err(|error| error.to_string())?
        .timeout(Duration::from_secs(30))
        .configure_client(|client| {
            client.redirect(reqwest::redirect::Policy::custom(|redirect| {
                if redirect.previous().len() >= 8 {
                    return redirect.error("Too many update redirects.");
                }
                if valid_url(redirect.url()) {
                    redirect.follow()
                } else {
                    redirect.error("Update redirects must use HTTPS.")
                }
            }))
        })
        .build()
        .map_err(|error| error.to_string())?;
    Ok(Ok(updater))
}

fn valid_url(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}

#[tauri::command]
pub(crate) async fn check_update(
    window: WebviewWindow,
    app: AppHandle,
    force: bool,
) -> Result<UpdateStatus, String> {
    settings_only(&window)?;
    refresh(&app, force).await
}

async fn refresh(app: &AppHandle, force: bool) -> Result<UpdateStatus, String> {
    let updater = match updater(app)? {
        Ok(updater) => updater,
        Err(status) => return Ok(status),
    };
    let state = app.state::<UpdateState>();
    let mut cache = state.0.lock().await;
    if force || cache.checked_at.is_none_or(|at| at.elapsed() >= INTERVAL) {
        cache.update = None;
        cache.checked_at = None;
        let mut update = updater.check().await.map_err(|error| error.to_string())?;
        if let Some(candidate) = &mut update {
            if !valid_url(&candidate.download_url) {
                return Err("The update download requires HTTPS.".into());
            }
            candidate.timeout = Some(Duration::from_secs(5 * 60));
        }
        cache.update = update;
        cache.checked_at = Some(Instant::now());
    }
    Ok(match &cache.update {
        Some(update) => UpdateStatus::Available {
            version: update.version.clone(),
            notes: update.body.clone(),
        },
        None => UpdateStatus::Current,
    })
}

#[tauri::command]
pub(crate) async fn install_update(
    window: WebviewWindow,
    app: AppHandle,
    version: String,
) -> Result<(), String> {
    settings_only(&window)?;
    if !updater(&app)?.is_ok() {
        return Err("Signed updates are unavailable for this build.".into());
    }
    let state = app.state::<UpdateState>();
    let cache = state.0.lock().await;
    let update = cache
        .update
        .as_ref()
        .filter(|update| update.version == version)
        .ok_or("Check again for the selected update before installing.")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) fn set_automatic_updates(
    window: WebviewWindow,
    app: AppHandle,
    enabled: bool,
) -> Result<(), String> {
    settings_only(&window)?;
    if !updater(&app)?.is_ok() {
        return Err("Signed updates are unavailable for this build.".into());
    }
    app.state::<AppSharedState>()
        .manager
        .update_config(|config| config.auto_install_updates = enabled);
    Ok(())
}

fn can_install_automatically(app: &AppHandle) -> bool {
    let shared = app.state::<AppSharedState>();
    if !shared.manager.config().auto_install_updates {
        return false;
    }
    let snapshot = shared.manager.snapshot();
    snapshot.approvals.is_empty()
        && !snapshot.sessions.iter().any(|session| {
            session.source != hud_core::SessionSource::Simulated
                && matches!(
                    session.status,
                    SessionStatus::Running
                        | SessionStatus::WaitingApproval
                        | SessionStatus::WaitingInput
                )
        })
}

async fn install_when_idle(app: &AppHandle) -> Result<(), String> {
    if !can_install_automatically(app) {
        return Ok(());
    }
    let state = app.state::<UpdateState>();
    let cache = state.0.lock().await;
    let Some(update) = &cache.update else {
        return Ok(());
    };
    let installer = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|error| error.to_string())?;
    if can_install_automatically(app) {
        update
            .install(installer)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn settings_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "hud-settings" {
        Ok(())
    } else {
        Err("Open Agent HUD Settings to manage updates.".into())
    }
}

pub(crate) fn start(app: &AppHandle) {
    if !matches!(updater(app), Ok(Ok(_))) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut retry_install_at = Instant::now();
        let mut retry_check_at = Instant::now();
        loop {
            if Instant::now() >= retry_check_at {
                let result = refresh(&app, false).await;
                retry_check_at = Instant::now()
                    + if result.is_ok() {
                        INTERVAL
                    } else {
                        Duration::from_secs(300)
                    };
            }
            if Instant::now() >= retry_install_at {
                if let Err(error) = install_when_idle(&app).await {
                    tracing::warn!("Agent HUD automatic update failed: {error}");
                    retry_install_at = Instant::now() + Duration::from_secs(30 * 60);
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}
