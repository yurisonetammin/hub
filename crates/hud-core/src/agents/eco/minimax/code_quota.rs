use super::{
    make_view, parse_minimax_remains, AccountQuotaView, AgentKind, QuotaStatus, Region, Value,
};
use std::time::Duration;

fn fetch(token: &str, region: Region) -> Result<Value, (QuotaStatus, String)> {
    let url = match region {
        Region::China => "https://api.minimaxi.com/backend/account/token_plan/remains_percent",
        Region::Global => "https://api.minimax.io/backend/account/token_plan/remains_percent",
    };
    let unavailable = || {
        (
            QuotaStatus::Unavailable,
            "Unable to read the MiniMax Code usage endpoint.".to_owned(),
        )
    };
    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .and_then(|client| {
            client
                .get(url)
                .bearer_auth(token)
                .header("Accept", "application/json")
                .send()
        })
        .map_err(|_| unavailable())?;
    let status = response.status().as_u16();
    match status {
        401 | 403 => Err((
            QuotaStatus::AuthRequired,
            "Open MiniMax Code to renew its sign-in.".into(),
        )),
        200..=299 => response.json().map_err(|_| unavailable()),
        _ => Err((
            QuotaStatus::Unavailable,
            format!("MiniMax Code usage endpoint returned HTTP {status}."),
        )),
    }
}

pub(super) fn poll(token: &str, region: Region, id: &str, now_ms: i64) -> AccountQuotaView {
    let (status, note) = match fetch(token, region) {
        Ok(body) => {
            if let Some(mut view) = parse_minimax_remains(&body, AgentKind::MiniMaxCode, id, now_ms)
            {
                view.provider = "MiniMax Code".into();
                return view;
            }
            (
                QuotaStatus::Unavailable,
                "MiniMax Code did not report a metered plan.".into(),
            )
        }
        Err(error) => error,
    };
    make_view(
        id.into(),
        AgentKind::MiniMaxCode,
        "MiniMax Code",
        None,
        status,
        vec![],
        Some(note),
        now_ms,
    )
}
