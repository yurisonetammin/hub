//! One paper plane per pass, shared by every HUD that is listening.
use super::sender::client_id;
use hud_core::SessionView;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    pub lane: String,
    pub from: String,
    pub to: String,
    pub from_left: bool,
    pub arrives: bool,
    pub falls: bool,
    pub from_session: String,
    pub to_session: String,
}

pub(super) fn between(
    from: &SessionView,
    to_client: &str,
    to_session: &str,
    from_left: bool,
    arrives: bool,
    falls: bool,
) -> Flight {
    ends(client_id(from.agent), &from.id, to_client, to_session, from_left, arrives, falls)
}

pub(super) fn back(
    from_client: &str,
    from_session: &str,
    to_client: &str,
    to_session: &str,
    from_left: bool,
) -> Flight {
    ends(from_client, from_session, to_client, to_session, from_left, false, false)
}

pub(super) fn from_user(to_client: &str, to_session: &str, failed: bool) -> Flight {
    ends("user", "", to_client, to_session, true, false, failed)
}

fn ends(
    from_client: &str,
    from_session: &str,
    to_client: &str,
    to_session: &str,
    from_left: bool,
    arrives: bool,
    falls: bool,
) -> Flight {
    let mut pair = [
        format!("{from_client}:{from_session}"),
        format!("{to_client}:{to_session}"),
    ];
    pair.sort();
    Flight {
        lane: pair.join("|"),
        from: from_client.to_owned(),
        to: to_client.to_owned(),
        from_left,
        arrives,
        falls,
        from_session: from_session.to_owned(),
        to_session: to_session.to_owned(),
    }
}
