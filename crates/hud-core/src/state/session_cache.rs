use super::HudStateInner;
use crate::protocol::SessionSource;
use chrono::Utc;

pub(super) fn persist(guard: &mut HudStateInner) {
    let now_ms = Utc::now().timestamp_millis();
    if now_ms - guard.sessions_saved_at_ms <= 10_000 || guard.sessions.is_empty() {
        return;
    }
    guard.sessions_saved_at_ms = now_ms;
    let mut list: Vec<_> = guard
        .sessions
        .values()
        .filter(|session| session.source != SessionSource::Process)
        .cloned()
        .collect();
    list.sort_by_key(|session| std::cmp::Reverse(session.updated_at_ms));
    list.truncate(120);
    guard.ledger.save_sessions(&list);
}
