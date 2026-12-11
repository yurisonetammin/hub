use super::*;

#[test]
fn remote_high_risk_approval_requires_desktop_opt_in_and_the_current_token() {
    let card =
        json!({"kind":"command","high_risk":true,"description":"Restricted","token":"token","allow":true});
    let request = json!({"token":"token","remember":"project"});
    let blocked = approval_action(&card, "chat".into(), &request, true, false)
        .err()
        .unwrap();
    assert_eq!(blocked.code, "desktop_approval_required");
    assert!(approval_action(&card, "chat".into(), &request, false, false).is_ok());
    assert!(matches!(
        approval_action(&card, "chat".into(), &request, true, true),
        Ok(managed::Action::Approval { remember: None, .. })
    ));
    assert!(approval_action(&card, "chat".into(), &json!({"token":"old"}), true, true).is_err());
}
