use crate::protocol::AccountQuotaView;

pub fn same_entitlement(left: &AccountQuotaView, right: &AccountQuotaView) -> bool {
    if !left.id.is_empty() && left.id == right.id { return true; }
    let claude_id = |account: &AccountQuotaView| {
        account.id.strip_prefix("claude-desktop:").or_else(|| account.id.strip_prefix("claude:"))
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
    };
    claude_id(left).zip(claude_id(right)).is_some_and(|(left, right)| left == right)
}
