use super::web_sessions::WebSessionsStore;
use super::{refresh, require_ui_window};
use crate::AppSharedState;
use chrono::Utc;
use hud_core::agents::crypto::{WebSession, WEB_USER_AGENT};
use hud_core::agents::cursor::account::{poll_web_account, USAGE_COOKIE_NAME};
use hud_core::agents::eco::{qoder_auth, trae_auth};
use hud_core::agents::types::QuotaStatus;
use hud_core::agents::workbuddy;
use hud_core::AgentKind;
use hud_platform_win::{acl::private_directory, ipc::default_data_dir};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{
    webview::{NewWindowFeatures, NewWindowResponse, PageLoadEvent},
    AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use url::Url;

#[derive(Clone, Copy)]
struct WebSignInSpec {
    agent: AgentKind,
    session_key: &'static str,
    host: &'static str,
    login_url: &'static str,
    cookie_urls: &'static [&'static str],
    cursor_cookie_only: bool,
}

fn sign_in_spec(agent: AgentKind) -> Option<WebSignInSpec> {
    Some(match agent {
        AgentKind::Cursor => WebSignInSpec {
            agent, session_key: "cursor@cursor.com", host: "cursor.com",
            login_url: "https://cursor.com/dashboard",
            cookie_urls: &["https://cursor.com/api/usage-summary", "https://cursor.com/"],
            cursor_cookie_only: true,
        },
        AgentKind::WorkBuddy => WebSignInSpec {
            agent, session_key: "workbuddy@www.workbuddy.cn", host: "www.workbuddy.cn",
            login_url: "https://www.workbuddy.cn/profile/plans-usage",
            cookie_urls: &[
                "https://www.workbuddy.cn/billing/meter/get-user-resource-summary",
                "https://www.workbuddy.cn/",
            ],
            cursor_cookie_only: false,
        },
        AgentKind::Trae => WebSignInSpec {
            agent, session_key: "trae@trae.ai", host: "trae.ai",
            login_url: "https://www.trae.ai/login",
            cookie_urls: &[
                "https://ug-normal.trae.ai/cloudide/api/v3/common/GetUserToken",
                "https://www.trae.ai/",
            ],
            cursor_cookie_only: false,
        },
        AgentKind::TraeCn => WebSignInSpec {
            agent, session_key: "trae-cn@trae.cn", host: "trae.cn",
            login_url: "https://www.trae.cn/login",
            cookie_urls: &[
                "https://api.trae.cn/cloudide/api/v3/common/GetUserToken",
                "https://www.trae.cn/",
            ],
            cursor_cookie_only: false,
        },
        AgentKind::Qoder | AgentKind::QoderWork => WebSignInSpec {
            agent, session_key: "qoder@qoder.com", host: "qoder.com",
            login_url: "https://qoder.com/account/usage",
            cookie_urls: &[
                "https://qoder.com/api/v2/me/usages/big_model_credits",
                "https://qoder.com/",
            ],
            cursor_cookie_only: false,
        },
        AgentKind::QoderCn => WebSignInSpec {
            agent, session_key: "qoder-cn@qoder.com.cn", host: "qoder.com.cn",
            login_url: "https://qoder.com.cn/account/usage",
            cookie_urls: &[
                "https://qoder.com.cn/api/v2/me/usages/big_model_credits",
                "https://qoder.com.cn/",
            ],
            cursor_cookie_only: false,
        },
        _ => return None,
    })
}

fn safe_navigation(url: &Url) -> bool {
    if url.scheme() == "about" {
        return true;
    }
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| {
            !host.eq_ignore_ascii_case("localhost")
                && !host.to_ascii_lowercase().ends_with(".localhost")
                && matches!(url.host(), Some(url::Host::Domain(_)))
        })
}

fn valid_cookie_text(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32_768 && !s.bytes().any(|b| matches!(b, 0 | b'\r' | b'\n'))
}

fn capture_web_session(window: &WebviewWindow, spec: WebSignInSpec) -> Option<WebSession> {
    if spec.cursor_cookie_only {
        for raw_url in spec.cookie_urls {
            let Ok(url) = Url::parse(raw_url) else { continue; };
            let Ok(cookies) = window.cookies_for_url(url) else { continue; };
            if let Some(found) = cookies.into_iter().find(|c| {
                c.name() == USAGE_COOKIE_NAME
                    && c.domain()
                        .is_some_and(|d| d.trim_start_matches('.').eq_ignore_ascii_case("cursor.com"))
                    && c.secure() == Some(true)
                    && valid_cookie_text(c.value())
                    && !c.value().contains(';')
            }) {
                return Some(WebSession {
                    host: spec.host.to_owned(),
                    cookie: found.value().to_owned(),
                    user_agent: WEB_USER_AGENT.to_owned(),
                });
            }
        }
        return None;
    }
    let mut pairs: BTreeMap<String, String> = BTreeMap::new();
    for raw_url in spec.cookie_urls {
        let Ok(url) = Url::parse(raw_url) else { continue; };
        let Ok(cookies) = window.cookies_for_url(url) else { continue; };
        for c in cookies {
            let (name, val) = (c.name().trim(), c.value().trim());
            if valid_cookie_text(name) && valid_cookie_text(val) && !name.contains(['=', ';']) {
                pairs.insert(name.to_owned(), val.to_owned());
            }
        }
    }
    (!pairs.is_empty()).then(|| WebSession {
        host: spec.host.to_owned(),
        cookie: pairs.into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "),
        user_agent: WEB_USER_AGENT.to_owned(),
    })
}

fn validate_web_session(agent: AgentKind, session: &WebSession) -> bool {
    let now_ms = Utc::now().timestamp_millis();
    let view = match agent {
        AgentKind::Cursor => Some(poll_web_account(&session.cookie, now_ms)),
        AgentKind::WorkBuddy => Some(workbuddy::web::poll_workbuddy_web(session, now_ms)),
        AgentKind::Trae | AgentKind::TraeCn => trae_auth::poll_web_session(agent, session, now_ms),
        AgentKind::Qoder | AgentKind::QoderCn | AgentKind::QoderWork => {
            qoder_auth::poll_web_session(agent, session, now_ms)
        }
        _ => None,
    };
    view.is_some_and(|v| matches!(v.status, QuotaStatus::Ok | QuotaStatus::RateLimited))
}

async fn try_capture_and_verify(
    app: &AppHandle,
    webview: WebviewWindow,
    spec: WebSignInSpec,
    last_tried: &Arc<Mutex<String>>,
) -> bool {
    let wv_read = webview.clone();
    let Ok(Some(session)) =
        tauri::async_runtime::spawn_blocking(move || capture_web_session(&wv_read, spec)).await
    else {
        return false;
    };
    {
        let mut guard = last_tried.lock().unwrap_or_else(|p| p.into_inner());
        if *guard == session.cookie {
            return false;
        }
        *guard = session.cookie.clone();
    }
    let test_sess = session.clone();
    let ok = tauri::async_runtime::spawn_blocking(move || validate_web_session(spec.agent, &test_sess))
        .await
        .unwrap_or(false);
    if !ok {
        return false;
    }
    let manager = &app.state::<AppSharedState>().manager;
    let _ = app.state::<WebSessionsStore>().save(spec.session_key, &session);
    manager.set_web_session(spec.session_key.to_owned(), Some(session));
    refresh(manager).await;
    let _ = webview.close();
    true
}

fn popup_handler(
    app: AppHandle,
    parent: String,
    profile: PathBuf,
) -> impl Fn(Url, NewWindowFeatures) -> NewWindowResponse<tauri::Wry> + Send + 'static {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    move |url, features| {
        if !safe_navigation(&url) {
            return NewWindowResponse::Deny;
        }
        let label = format!("{parent}-popup-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let Ok(blank) = "about:blank".parse() else {
            return NewWindowResponse::Deny;
        };
        let built = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(blank))
            .title(url.host_str().unwrap_or_default())
            .inner_size(480.0, 760.0)
            .min_inner_size(380.0, 520.0)
            .window_features(features)
            .data_directory(profile.clone())
            .user_agent(WEB_USER_AGENT)
            .on_navigation(safe_navigation)
            .on_new_window(popup_handler(app.clone(), parent.clone(), profile.clone()))
            .build();
        match built {
            Ok(window) => NewWindowResponse::Create { window },
            Err(_) => NewWindowResponse::Deny,
        }
    }
}

#[tauri::command]
pub async fn open_account_sign_in(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppSharedState>,
    agent: AgentKind,
) -> Result<(), String> {
    require_ui_window(&window)?;
    let spec = sign_in_spec(agent).ok_or("This account has no web sign-in page.")?;
    let label = format!("account-sign-in-{}", agent.cli_arg());
    if let Some(existing) = app.get_webview_window(&label) {
        return existing.set_focus().map_err(|error| error.to_string());
    }
    let profile = default_data_dir().join("account-web").join(agent.cli_arg());
    private_directory(&profile)?;

    let last_tried = Arc::new(Mutex::new(String::new()));
    let (app_load, tried_load) = (app.clone(), Arc::clone(&last_tried));
    let external = Url::parse(spec.login_url).map_err(|error| error.to_string())?;
    let login = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(external))
        .title(agent.label())
        .inner_size(1000.0, 760.0)
        .min_inner_size(560.0, 440.0)
        .data_directory(profile.clone())
        .user_agent(WEB_USER_AGENT)
        .on_navigation(safe_navigation)
        .on_new_window(popup_handler(app.clone(), label.clone(), profile))
        .on_page_load(move |webview, load| {
            if load.event() != PageLoadEvent::Finished {
                return;
            }
            let (app_c, tried_c) = (app_load.clone(), Arc::clone(&tried_load));
            tauri::async_runtime::spawn(async move {
                try_capture_and_verify(&app_c, webview, spec, &tried_c).await;
            });
        })
        .build()
        .map_err(|error| error.to_string())?;

    let (app_poll, poll_label, tried_poll) = (app.clone(), label.clone(), Arc::clone(&last_tried));
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(1500));
        loop {
            interval.tick().await;
            let Some(wv) = app_poll.get_webview_window(&poll_label) else { break; };
            if try_capture_and_verify(&app_poll, wv, spec, &tried_poll).await {
                break;
            }
        }
    });

    let (manager, app_destroy, popup_prefix) = (state.manager.clone(), app.clone(), format!("{label}-popup-"));
    login.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            for (wlabel, popup) in app_destroy.webview_windows() {
                if wlabel.starts_with(&popup_prefix) {
                    let _ = popup.close();
                }
            }
            let manager = manager.clone();
            tauri::async_runtime::spawn(async move { refresh(&manager).await; });
        }
    });
    Ok(())
}
