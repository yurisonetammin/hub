use super::presence::{PresenceEvent, PresenceTable, PollSight};
use crate::protocol::{AgentKind, HudConfig};

fn sight(agent: AgentKind, client: &str, id: &str, generation: u64) -> PollSight {
    PollSight { agent, client_id: client.into(), instance_id: id.into(), generation }
}

fn open(table: &mut PresenceTable, agent: AgentKind, client: &str, id: &str, generation: u64) {
    table.apply(PresenceEvent::Open {
        agent, client_id: client.into(), instance_id: id.into(), generation,
    });
}

fn close(table: &mut PresenceTable, agent: AgentKind, id: &str, generation: u64) {
    table.apply(PresenceEvent::Close { agent, instance_id: id.into(), generation });
}

fn counts(table: &PresenceTable) -> Vec<(AgentKind, u32)> {
    super::presence::publish(table, &HudConfig::default()).into_iter().map(|view| (view.agent, view.instance_count)).collect()
}

#[test]
fn products_merge_and_the_last_close_removes_the_icon() {
    let mut table = PresenceTable::default();
    assert!(counts(&table).is_empty(), "history alone is not an icon");
    open(&mut table, AgentKind::Codex, "codex-desktop", "desk", 1);
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 1)]);
    open(&mut table, AgentKind::Codex, "codex", "cli", 1);
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 2)]);
    open(&mut table, AgentKind::ClaudeCode, "claude", "claude", 1);
    assert_eq!(counts(&table).len(), 2);
    close(&mut table, AgentKind::Codex, "cli", 1);
    assert_eq!(counts(&table).iter().find(|(agent, _)| *agent == AgentKind::Codex).unwrap().1, 1);
    close(&mut table, AgentKind::Codex, "desk", 1);
    assert_eq!(counts(&table), vec![(AgentKind::ClaudeCode, 1)]);
    close(&mut table, AgentKind::ClaudeCode, "claude", 1);
    assert!(counts(&table).is_empty());
}

#[test]
fn pid_reuse_does_not_keep_the_old_generation() {
    let mut table = PresenceTable::default();
    open(&mut table, AgentKind::Codex, "codex-desktop", "same", 1);
    open(&mut table, AgentKind::Codex, "codex-desktop", "same", 2);
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 1)]);
    close(&mut table, AgentKind::Codex, "same", 1);
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 1)]);
    close(&mut table, AgentKind::Codex, "same", 2);
    assert!(counts(&table).is_empty());
}

#[test]
fn polling_needs_two_misses_and_a_lifecycle_close_is_immediate() {
    let mut table = PresenceTable::default();
    table.apply(PresenceEvent::Poll { seen: vec![sight(AgentKind::Codex, "codex", "cli", 4)] });
    table.apply(PresenceEvent::Poll { seen: vec![] });
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 1)]);
    table.apply(PresenceEvent::Poll { seen: vec![] });
    assert!(counts(&table).is_empty());

    open(&mut table, AgentKind::Codex, "codex-desktop", "desk", 1);
    table.apply(PresenceEvent::Poll { seen: vec![] });
    assert_eq!(counts(&table), vec![(AgentKind::Codex, 1)], "one missing sample is not a close");
    close(&mut table, AgentKind::Codex, "desk", 1);
    assert!(counts(&table).is_empty());
}

#[test]
fn observer_failure_drops_icons_after_the_grace_and_does_not_add_new_ones() {
    let mut table = PresenceTable::default();
    open(&mut table, AgentKind::Codex, "codex", "cli", 1);
    table.apply(PresenceEvent::ObserverFailed { at_ms: 1_000 });
    let during = super::presence::publish(&table, &HudConfig::default());
    assert_eq!(during.len(), 1);
    assert!(!during[0].confirmed);
    table.apply(PresenceEvent::Tick { at_ms: 1_000 + 8_000 });
    assert!(counts(&table).is_empty());
    table.apply(PresenceEvent::ObserverFailed { at_ms: 20_000 });
    table.apply(PresenceEvent::Poll { seen: vec![sight(AgentKind::ClaudeCode, "claude", "new", 1)] });
    assert_eq!(counts(&table), vec![(AgentKind::ClaudeCode, 1)]);
}

#[test]
fn a_disabled_client_is_not_an_icon() {
    let mut table = PresenceTable::default();
    open(&mut table, AgentKind::Codex, "codex", "cli", 1);
    let mut config = HudConfig::default();
    config.client_prefs.entry("codex".into()).or_default().enabled = false;
    assert!(super::presence::publish(&table, &config).is_empty());
}
