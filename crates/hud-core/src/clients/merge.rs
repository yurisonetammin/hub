use crate::protocol::AccountQuotaView;

pub fn same_entitlement(left: &AccountQuotaView, right: &AccountQuotaView) -> bool {
    !left.id.is_empty() && left.id == right.id
}
