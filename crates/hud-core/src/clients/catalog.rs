use super::catalog_explicit::explicit_clients;
use crate::agents::registry;
use crate::protocol::AgentKind;

pub const F_LIVE: u32 = 1 << 0;
pub const F_NOTIFY: u32 = 1 << 1;
pub const F_ANSWER: u32 = 1 << 2;
pub const F_AUTO: u32 = 1 << 3;
pub const F_TOOLS: u32 = 1 << 4;
pub const F_QUOTA: u32 = 1 << 5;
pub const F_LAUNCH: u32 = 1 << 6;
pub const F_UNVERIFIED: u32 = 1 << 7;
pub const F_PLAN: u32 = 1 << 8;
pub const F_LEGACY: u32 = 1 << 9;
pub const F_LOG: u32 = 1 << 10;
/// Upstream product policy keeps approvals, plans and debug control off.
pub const F_VENDOR_OFF: u32 = 1 << 11;

pub const HOOK: u32 = F_LIVE | F_NOTIFY | F_ANSWER | F_AUTO | F_TOOLS | F_QUOTA;

#[derive(Clone, Copy, Debug)]
pub struct Find {
    pub exes: &'static [&'static str],
    pub apps: &'static [&'static str],
    pub dirs: &'static [&'static str],
    pub sessions: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub struct ClientDef {
    pub id: &'static str,
    pub agent: AgentKind,
    pub label: &'static str,
    pub vendor: &'static str,
    pub surface: &'static str,
    pub flags: u32,
    pub rank: u16,
    pub find: Find,
}

pub fn catalog() -> Vec<ClientDef> {
    let mut out = explicit_clients();
    let mut rank = 800u16;
    for kind in AgentKind::all() {
        let id = registry::descriptor(*kind).id;
        if out.iter().any(|client| client.id == id) {
            continue;
        }
        out.push(default_client(*kind, rank));
        rank = rank.saturating_add(1);
    }
    apply_roles(&mut out);
    out.sort_by_key(|client| client.rank);
    out
}

pub fn by_id(id: &str) -> Option<ClientDef> {
    catalog().into_iter().find(|client| client.id == id)
}

pub fn vendor_of(id: &str) -> Option<&'static str> {
    by_id(id).map(|client| client.vendor)
}

pub fn share_group(id: &str) -> Option<&'static str> {
    match id {
        "codex" | "codex-desktop" => Some("codex-login"),
        "claude_code" | "claude-desktop" => Some("anthropic"),
        "glm" | "zcode" => Some("zhipu-coding"),
        _ => None,
    }
}

fn default_client(kind: AgentKind, rank: u16) -> ClientDef {
    let descriptor = registry::descriptor(kind);
    let mut flags = F_QUOTA;
    if descriptor.hook_supported {
        flags |= HOOK;
    } else if !descriptor.process_names.is_empty() {
        flags |= F_LAUNCH;
    } else {
        flags |= F_UNVERIFIED;
    }
    ClientDef {
        id: descriptor.id,
        agent: kind,
        label: descriptor.label,
        vendor: descriptor.family,
        surface: "",
        flags,
        rank,
        find: Find {
            exes: descriptor.process_names,
            apps: &[],
            dirs: descriptor.data_dirs,
            sessions: &[],
        },
    }
}

fn apply_roles(list: &mut [ClientDef]) {
    set_flags(list, "glm", F_PLAN | F_QUOTA);
    set_flags(list, "minimax", F_PLAN | F_QUOTA);
    set_flags(list, "minimax_code", F_QUOTA | F_LAUNCH | F_UNVERIFIED);
    if let Some(client) = list.iter_mut().find(|client| client.id == "qoder_work") {
        client.flags |= F_LEGACY;
        client.label = registry::descriptor(AgentKind::QwenWork).label;
    }
}

fn set_flags(list: &mut [ClientDef], id: &str, flags: u32) {
    if let Some(client) = list.iter_mut().find(|client| client.id == id) {
        client.flags = flags;
    }
}

pub(crate) fn watched_dirs() -> Vec<&'static str> {
    let mut dirs = Vec::new();
    for client in catalog() {
        dirs.extend(client.find.dirs.iter().copied());
        dirs.extend(client.find.sessions.iter().copied());
    }
    dirs.sort_unstable();
    dirs.dedup();
    dirs
}
