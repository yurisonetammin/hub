use super::{refresh, require_drawer};
use crate::AppSharedState;
use hud_core::agents::cursor::account::{USAGE_COOKIE_NAME, USAGE_SUMMARY_URL};
use hud_core::AgentKind;
use hud_platform_win::{acl::private_directory, ipc::default_data_dir};
use tauri::{webview::{NewWindowResponse, PageLoadEvent}, AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use url::Url;

fn account_url(agent: AgentKind) -> Option<&'static str> {
    Some(match agent {
        AgentKind::WorkBuddy => "https://www.workbuddy.cn/profile/plans-usage",
        AgentKind::Cursor => "https://cursor.com/dashboard",
        AgentKind::Trae => "https://www.trae.ai/",
        AgentKind::TraeCn => "https://www.trae.com.cn/",
        AgentKind::Qoder => "https://qoder.com/account",
        AgentKind::QoderCn => "https://qoder.cn/account",
        AgentKind::QoderWork => "https://qoder.com/account",
        _ => return None,
    })
}

fn safe_navigation(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            !host.eq_ignore_ascii_case("localhost")
                && !host.to_ascii_lowercase().ends_with(".localhost")
                && matches!(url.host(), Some(url::Host::Domain(_)))
        })
}

fn cursor_usage_cookie(window: &WebviewWindow) -> Option<String> {
    let url = Url::parse(USAGE_SUMMARY_URL).ok()?;
    window.cookies_for_url(url).ok()?.into_iter()
        .find(|cookie| {
            cookie.name() == USAGE_COOKIE_NAME
                && cookie.domain().is_some_and(|domain| domain.trim_start_matches('.') == "cursor.com")
                && cookie.secure() == Some(true)
                && !cookie.value().is_empty()
                && cookie.value().len() <= 8192
                && cookie.value().bytes().all(|byte| byte.is_ascii_graphic() && byte != b';')
        })
        .map(|cookie| cookie.value().to_owned())
}

#[tauri::command]
pub async fn open_account_sign_in(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> Result<(), String> {
    require_drawer(&window)?;
    let url = account_url(agent).ok_or("This account has no web sign-in page.")?;
    let label = format!("account-sign-in-{}", agent.cli_arg());
    if let Some(existing) = app.get_webview_window(&label) {
        return existing.set_focus().map_err(|error| error.to_string());
    }
    let profile = default_data_dir().join("account-web").join(agent.cli_arg());
    private_directory(&profile)?;
    let cursor_manager = state.manager.clone();
    let login = WebviewWindowBuilder::new(&app, label, WebviewUrl::External(Url::parse(url).map_err(|error| error.to_string())?))
        .title(agent.label())
        .inner_size(1000.0, 760.0)
        .min_inner_size(560.0, 440.0)
        .data_directory(profile)
        .on_navigation(safe_navigation)
        .on_new_window(|url, _| {
            if safe_navigation(&url) { NewWindowResponse::Allow } else { NewWindowResponse::Deny }
        })
        .on_page_load(move |webview, load| {
            if agent != AgentKind::Cursor || load.event() != PageLoadEvent::Finished
                || !matches!(load.url().host_str(), Some("cursor.com" | "www.cursor.com"))
            {
                return;
            }
            let manager = cursor_manager.clone();
            tauri::async_runtime::spawn(async move {
                // This explicit browser window has a dedicated profile. The session
                // is never read from a separate browser or sent off cursor.com.
                if let Ok(cookie) = tauri::async_runtime::spawn_blocking(move || cursor_usage_cookie(&webview)).await {
                    if manager.set_cursor_web_cookie(cookie) {
                        refresh(&manager).await;
                    }
                }
            });
        })
        .build()
        .map_err(|error| error.to_string())?;
    let manager = state.manager.clone();
    login.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            let manager = manager.clone();
            tauri::async_runtime::spawn(async move { refresh(&manager).await; });
        }
    });
    Ok(())
}
