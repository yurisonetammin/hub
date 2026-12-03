//! Official account quota orchestration for WorkBuddy, CodeBuddy, and CodeBuddy CN.
use super::copilot::{auth_required_view, query_copilot, CopilotSpec};
use super::crypto::{has_logged_out_marker, read_workbuddy_local};
use super::platform;
use super::vscdb::read_codebuddy_local;
use super::web::poll_workbuddy_web;
use crate::agents::types::{AccountQuotaView, QuotaStatus, ScanContext};
use crate::protocol::AgentKind;

const WORKBUDDY_SPEC: CopilotSpec = CopilotSpec {
    agent: AgentKind::WorkBuddy,
    base: "https://copilot.tencent.com",
    summary_billing: true,
    sign_in_url: "https://www.workbuddy.cn/profile/plans-usage",
};

const CODEBUDDY_SPEC: CopilotSpec = CopilotSpec {
    agent: AgentKind::CodeBuddy,
    base: "https://www.codebuddy.ai",
    summary_billing: false,
    sign_in_url: "https://www.codebuddy.ai",
};

const CODEBUDDY_CN_SPEC: CopilotSpec = CopilotSpec {
    agent: AgentKind::CodeBuddyCn,
    base: "https://www.codebuddy.cn",
    summary_billing: false,
    sign_in_url: "https://www.codebuddy.cn",
};

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    if let Some(view) = poll_workbuddy(ctx) {
        out.push(view);
    }
    if let Some(view) = poll_codebuddy(ctx, false) {
        out.push(view);
    }
    if let Some(view) = poll_codebuddy(ctx, true) {
        out.push(view);
    }
    out
}

fn poll_workbuddy(ctx: &ScanContext) -> Option<AccountQuotaView> {
    let now_ms = ctx.now_ms;
    let local_err = match read_workbuddy_local(ctx) {
        Ok(Some(auth)) => {
            let view = query_copilot(&WORKBUDDY_SPEC, auth, now_ms);
            if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited) {
                return Some(view);
            }
            Some(view)
        }
        Ok(None) => None,
        Err(why) => Some(auth_required_view(
            AgentKind::WorkBuddy,
            format!("{why} Sign in at www.workbuddy.cn to refresh WorkBuddy quota."),
            now_ms,
        )),
    };

    if let Some(session) = ctx.web_session("workbuddy", "www.workbuddy.cn") {
        let mut web_view = poll_workbuddy_web(session, now_ms);
        if matches!(web_view.status, QuotaStatus::Ok | QuotaStatus::RateLimited)
            || local_err.is_none()
        {
            return Some(web_view);
        }
        if let Some(local) = local_err {
            if let Some(ref local_note) = local.note {
                let web_note = web_view.note.take().unwrap_or_default();
                web_view.note = Some(if web_note.is_empty() {
                    local_note.clone()
                } else {
                    format!("{web_note} ({local_note})")
                });
            }
            return Some(web_view);
        }
    }

    if let Some(view) = local_err {
        return Some(view);
    }

    if is_workbuddy_present(ctx) {
        Some(auth_required_view(
            AgentKind::WorkBuddy,
            "WorkBuddy local sign-in not found; please sign in via www.workbuddy.cn or WorkBuddy desktop."
                .to_owned(),
            now_ms,
        ))
    } else {
        None
    }
}

fn poll_codebuddy(ctx: &ScanContext, china: bool) -> Option<AccountQuotaView> {
    let spec = if china {
        &CODEBUDDY_CN_SPEC
    } else {
        &CODEBUDDY_SPEC
    };
    let now_ms = ctx.now_ms;
    match read_codebuddy_local(ctx, china) {
        Ok(Some(auth)) => Some(query_copilot(spec, auth, now_ms)),
        Ok(None) => {
            if is_codebuddy_present(ctx, china) {
                Some(auth_required_view(
                    spec.agent,
                    format!(
                        "{} local sign-in not found; please sign in via {}.",
                        spec.agent.label(),
                        spec.sign_in_url
                    ),
                    now_ms,
                ))
            } else {
                None
            }
        }
        Err(why) => Some(auth_required_view(
            spec.agent,
            format!("{why} Sign in via {} to refresh quota.", spec.sign_in_url),
            now_ms,
        )),
    }
}

fn is_workbuddy_present(ctx: &ScanContext) -> bool {
    if platform::workbuddy_auth_candidates(ctx)
        .iter()
        .any(|p| p.exists() || has_logged_out_marker(p))
    {
        return true;
    }
    ctx.homes
        .iter()
        .any(|h| h.join(".workbuddy").is_dir() || h.join(".workbuddy-ai").is_dir())
}

fn is_codebuddy_present(ctx: &ScanContext, china: bool) -> bool {
    if platform::codebuddy_vscdb_candidates(ctx, china)
        .iter()
        .any(|p| p.is_file())
    {
        return true;
    }
    let dir_name = if china { ".codebuddy-cn" } else { ".codebuddy" };
    ctx.homes.iter().any(|h| h.join(dir_name).is_dir())
}
