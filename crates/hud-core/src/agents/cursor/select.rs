use crate::agents::types::{AccountQuotaView, QuotaStatus};

/// Keeps reading later Cursor databases after one candidate fails.
pub fn first_readable<I>(views: I) -> Option<AccountQuotaView>
where
    I: IntoIterator<Item = AccountQuotaView>,
{
    let mut fallback = None;
    for view in views {
        if matches!(view.status, QuotaStatus::Ok | QuotaStatus::RateLimited) {
            return Some(view);
        }
        if fallback.is_none() {
            fallback = Some(view);
        }
    }
    fallback
}
