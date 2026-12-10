use super::*;
use hud_core::{SessionSource, SessionStatus};

fn session(agent: AgentKind, surface: Option<&str>) -> SessionView {
    let mut row = SessionView::new_base(
        "fixture".into(), agent, "Fixture".into(), None, None,
        SessionStatus::Idle, String::new(), SessionSource::Hook, 0,
    );
    row.client_surface = surface.map(str::to_owned);
    row
}

/// A pinned route is used alone: one that cannot reach the card is
/// refused naming the choice, one that only inserts refuses a first
/// message, and a switched-off channel is not silently swapped for
/// another route.
#[test]
fn a_pinned_route_is_used_alone_and_refuses_what_it_cannot_carry() {
    let temp = crate::test_support::TempDir::new().unwrap();
    let data = temp.path().join("mcp");
    let kimi = session(AgentKind::Kimi, Some("desktop"));
    let defs = Preferences::default();
    let hook = send_pinned(&data, &kimi, "m-1", "hi", false, true, None, &defs, Some(Route::CompletionHook));
    assert_eq!(hook.state, "failed");
    assert!(hook.reason.unwrap().contains("hook_needs_check_in"), "the choice is named");
    let owner = send_pinned(&data, &session(AgentKind::Codex, Some("desktop")), "m-2", "hi", false, true, None, &defs, Some(Route::CodexOwner));
    assert_eq!(owner.state, "failed");
    assert!(owner.reason.unwrap().contains("only inserts"), "a first message has nowhere to go");
    let off = send_pinned(&data, &kimi, "m-3", "hi", false, true, None, &defs, Some(Route::KimiKap));
    assert_eq!(off.state, "failed");
    assert!(off.reason.unwrap().contains("turned off"));
    // The CLI card cannot be reached by the desktop app's owner channel.
    let cli = send_pinned(&data, &session(AgentKind::Codex, None), "m-4", "hi", true, true, None, &defs, Some(Route::CodexOwner));
    assert_eq!(cli.state, "failed");
    assert!(cli.reason.unwrap().contains("owner_desktop_only"));
}

/// A stop and a permission level are offered only where a Windows route
/// for them was verified: Codex, Claude Code and Kimi Code keep their
/// real state, and no channel takes a level at a start yet.
#[test]
fn only_verified_stop_routes_and_permission_levels_are_offered() {
    for agent in [AgentKind::Codex, AgentKind::ClaudeCode, AgentKind::Kimi] {
        assert!(!stoppable_turn(agent), "{agent:?} has no verified Windows stop route");
        assert!(stop_control(Path::new("."), &session(agent, None)).is_none());
        let refused = stop_turn(Path::new("."), &session(agent, None), "m-stop", None);
        assert_eq!(refused.state, "failed");
        assert!(refused.reason.unwrap().contains("no verified Windows route"));
    }
    assert!(stoppable_turn(AgentKind::DeepSeek));
    for agent in START_CLIENTS {
        assert!(permission_levels(*agent).is_empty(), "{agent:?} takes no level at a start here");
    }
}
