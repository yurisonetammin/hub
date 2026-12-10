use super::catalog::{catalog, ClientDef};
use super::resolve::client_id;
use crate::protocol::SessionView;

#[cfg(windows)]
use super::facts_windows as facts_impl;
#[cfg(not(windows))]
use super::facts_stub as facts_impl;

#[derive(Clone, Debug, Default)]
pub struct HostFacts {
    pub probed: bool,
    pub config_dirs: Vec<String>,
    pub session_dirs: Vec<String>,
    pub exes: Vec<String>,
    pub apps: Vec<String>,
    pub running: Vec<String>,
    pub exe_paths: Vec<(String, String)>,
    pub shortcut_targets: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct Presence {
    pub state: &'static str,
    pub evidence: Vec<&'static str>,
}

pub fn current_facts() -> HostFacts {
    facts_impl::collect()
}

/// The last facts this process kept, asking a worker to look again instead
/// of waiting: the settings page shows its cards at once and the probes
/// finish behind them.
pub fn cached_facts() -> HostFacts {
    facts_impl::cached()
}

/// Drops the cached host facts, so an explicit re-probe looks again.
pub fn forget_facts() {
    facts_impl::forget();
}

pub fn presence_for(client: &ClientDef, facts: &HostFacts, sessions: &[SessionView]) -> Presence {
    let mut evidence = Vec::new();
    if dir_hit(client.find.dirs, &facts.config_dirs) {
        evidence.push("config");
    }
    if dir_hit(client.find.sessions, &facts.session_dirs) || dir_hit(client.find.dirs, &facts.session_dirs)
    {
        evidence.push("sessions");
    }
    if exe_hit(client, facts) {
        evidence.push("executable");
    }
    if app_hit(client, facts) {
        evidence.push("installed-app");
    }
    let running = running_hit(client, facts);
    if running {
        evidence.push("process");
    }
    let live = sessions.iter().any(|session| owns(client, session));
    if live {
        evidence.push("live-session");
    }
    let installed = evidence.iter().any(|item| {
        matches!(*item, "config" | "executable" | "installed-app" | "process" | "sessions")
    });
    let state = if !facts.probed && evidence.is_empty() {
        "unknown"
    } else if running || live {
        "open"
    } else if installed {
        "installed"
    } else {
        "not_installed"
    };
    Presence { state, evidence }
}

pub fn owns(client: &ClientDef, session: &SessionView) -> bool {
    client_id(session.agent, session.client_surface.as_deref()) == client.id
}

pub fn launch_path(client: &ClientDef, facts: &HostFacts) -> Option<String> {
    facts
        .shortcut_targets
        .iter()
        .find(|(id, _)| id == client.id)
        .or_else(|| facts.exe_paths.iter().find(|(name, _)| {
            client.find.exes.iter().any(|exe| exe.eq_ignore_ascii_case(name))
        }))
        .map(|(_, path)| path.clone())
}

fn dir_hit(needles: &[&str], have: &[String]) -> bool {
    needles.iter().any(|needle| {
        let needle = normalize_rel(needle);
        have.iter().any(|dir| normalize_rel(dir) == needle)
    })
}

fn normalize_rel(path: &str) -> String {
    path.trim().trim_start_matches(['.', '/', '\\']).replace('\\', "/").to_ascii_lowercase()
}

fn exe_hit(client: &ClientDef, facts: &HostFacts) -> bool {
    client.find.exes.iter().any(|exe| {
        facts.exes.iter().any(|found| found.eq_ignore_ascii_case(exe))
    })
}

fn running_hit(client: &ClientDef, facts: &HostFacts) -> bool {
    client.find.exes.iter().any(|exe| {
        facts.running.iter().any(|found| found.eq_ignore_ascii_case(exe))
    })
}

fn app_hit(client: &ClientDef, facts: &HostFacts) -> bool {
    facts.apps.iter().any(|app| best_app_owner(app).is_some_and(|id| id == client.id))
}

/// Which client an installed-app name belongs to. The catalog is fixed for
/// the life of the process, so the answer for a name never changes — and a
/// card build asks the same question for every name against every client,
/// twice per card. Keeping the answers turns that scan into lookups; a host
/// with a few thousand installed programs otherwise spends most of a warm
/// build re-matching names it already matched.
static APP_OWNERS: std::sync::Mutex<Option<std::collections::HashMap<String, Option<&'static str>>>> = std::sync::Mutex::new(None);
/// The names a host can report are bounded by what is installed, but a cap
/// keeps a hostile or runaway list from growing the map without end.
const APP_OWNER_MAX: usize = 16_384;

fn best_app_owner(app: &str) -> Option<&'static str> {
    let Ok(mut owners) = APP_OWNERS.lock() else { return match_app_owner(app) };
    let owners = owners.get_or_insert_with(Default::default);
    // The names the scan reports are already trimmed and lower-cased, so the
    // raw text hits without building a key; the normalised key is what gets
    // stored, so two spellings of one name still share one answer.
    if let Some(found) = owners.get(app) {
        return *found;
    }
    let key = app.trim().to_ascii_lowercase();
    if let Some(found) = owners.get(&key) {
        return *found;
    }
    let found = match_app_owner(&key);
    if owners.len() < APP_OWNER_MAX {
        owners.insert(key, found);
    }
    found
}

fn match_app_owner(app: &str) -> Option<&'static str> {
    let mut best: Option<(&str, usize)> = None;
    for client in catalog() {
        for needle in client.find.apps {
            if !needle_hit(app, needle) {
                continue;
            }
            let len = needle.chars().count();
            let replace = match best {
                None => true,
                Some((_, have)) => len > have,
            };
            if replace {
                best = Some((client.id, len));
            }
        }
    }
    best.map(|(id, _)| id)
}

fn needle_hit(app: &str, needle: &str) -> bool {
    let app = app.trim().to_ascii_lowercase();
    let needle = needle.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return false;
    }
    if needle.chars().count() <= 6 {
        app == needle
    } else {
        app.contains(&needle)
    }
}

pub fn client_sessions<'a>(client: &ClientDef, sessions: &'a [SessionView]) -> Vec<&'a SessionView> {
    sessions.iter().filter(|session| owns(client, session)).collect()
}

pub fn stale_live(sessions: &[&SessionView], now_ms: i64) -> bool {
    const STALE_MS: i64 = 15 * 60 * 1000;
    sessions.iter().any(|session| {
        matches!(
            session.status,
            crate::protocol::SessionStatus::Running
                | crate::protocol::SessionStatus::WaitingApproval
                | crate::protocol::SessionStatus::WaitingInput
        ) && now_ms.saturating_sub(session.updated_at_ms) > STALE_MS
    })
}
