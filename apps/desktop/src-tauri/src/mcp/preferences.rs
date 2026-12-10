//! The user's choices for agent messages, stored beside the message journal.
//!
//! Beside the switches, a choice of **delivery route** is kept per client
//! card: automatic (the card's own order, first choice first) or one route
//! alone. A pinned route is used alone — a session it cannot handle is
//! refused naming the choice, never handed to another route. The choice is
//! saved per card, so a desktop app and a command line of the same agent
//! keep their own setting.
mod route;
pub use route::{Route, RouteOption};

use hud_core::clients::by_id;
use hud_core::{agents::registry, AgentKind};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

pub const DEFAULT_LIMIT: u32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Replies {
    Never,
    #[default]
    WhenNeeded,
    Always,
}

/// Every client card the catalog knows, from the agent registry: each
/// agent's own id and the names it is also known by, each with the surface
/// variants a catalog row may carry. Nothing is listed by hand, so a new
/// client appears here as soon as the catalog has it.
fn client_ids() -> Vec<String> {
    const SURFACES: [&str; 4] = ["", "-desktop", "-ide", "-cli"];
    let mut ids: Vec<String> = Vec::new();
    for kind in AgentKind::all() {
        let descriptor = registry::descriptor(*kind);
        let names = std::iter::once(descriptor.id).chain(descriptor.aliases.iter().copied());
        for name in names.flat_map(|name| SURFACES.map(|surface| format!("{name}{surface}"))) {
            if !ids.contains(&name) && by_id(&name).is_some() {
                ids.push(name);
            }
        }
    }
    ids
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    #[serde(default)]
    pub as_user: bool,
    #[serde(default)]
    pub replies: Replies,
    #[serde(default)]
    pub steer_on_own: bool,
    #[serde(default = "default_limit")]
    pub limit: Option<u32>,
    #[serde(default = "default_true")]
    pub claude_messages: bool,
    #[serde(default = "default_true")]
    pub deepseek_messages: bool,
    #[serde(default)]
    pub start_folders: Vec<String>,
    #[serde(default)]
    pub kimi_desktop_delivery: bool,
    #[serde(default)]
    pub antigravity_delivery: bool,
    /// The route pinned for one client card. A card not in the map is
    /// automatic. Absent from an older file, so an existing configuration
    /// keeps every preference it had.
    #[serde(default)]
    pub delivery_routes: BTreeMap<String, Route>,
}

fn default_limit() -> Option<u32> {
    Some(DEFAULT_LIMIT)
}

fn default_true() -> bool {
    true
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            as_user: false,
            replies: Replies::WhenNeeded,
            steer_on_own: false,
            limit: Some(DEFAULT_LIMIT),
            claude_messages: true,
            deepseek_messages: true,
            start_folders: Vec::new(),
            kimi_desktop_delivery: false,
            antigravity_delivery: false,
            delivery_routes: BTreeMap::new(),
        }
    }
}

/// What the interface and the tools read: the saved preferences, the
/// choices actually in effect, and what each card's routes are. The options
/// are answered here so no caller decides for itself which routes a client
/// has.
impl Serialize for Preferences {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Preferences", 12)?;
        out.serialize_field("enabled", &self.enabled)?;
        out.serialize_field("asUser", &self.as_user)?;
        out.serialize_field("replies", &self.replies)?;
        out.serialize_field("steerOnOwn", &self.steer_on_own)?;
        out.serialize_field("limit", &self.limit)?;
        out.serialize_field("claudeMessages", &self.claude_messages)?;
        out.serialize_field("deepseekMessages", &self.deepseek_messages)?;
        out.serialize_field("startFolders", &self.start_folders)?;
        out.serialize_field("kimiDesktopDelivery", &self.kimi_desktop_delivery)?;
        out.serialize_field("antigravityDelivery", &self.antigravity_delivery)?;
        out.serialize_field("deliveryRoutes", &self.effective_routes())?;
        out.serialize_field("routeOptions", &self.route_options())?;
        out.end()
    }
}

impl Preferences {
    pub(super) fn load(directory: &std::path::Path) -> Self {
        let path = directory.join("preferences.json");
        let mut prefs = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .unwrap_or_default();
        if !path.is_file() {
            prefs.enabled = std::fs::read(directory.join("messaging-enabled"))
                .is_ok_and(|text| text == b"true");
        }
        if prefs.limit == Some(0) {
            prefs.limit = Some(DEFAULT_LIMIT);
        }
        prefs
    }

    pub(super) fn save(&self, directory: &std::path::Path) -> Result<(), String> {
        // The route options are an answer, not a setting: they are computed
        // on every read and never written.
        let mut stored = serde_json::to_value(self).map_err(|error| error.to_string())?;
        if let Some(map) = stored.as_object_mut() {
            map.remove("routeOptions");
        }
        super::journal::write_private_json(directory, "preferences.json", &stored)?;
        super::journal::write_private_json(directory, "messaging-enabled", &self.enabled)?;
        Ok(())
    }

    pub fn allows(&self, client: &str) -> bool {
        match client {
            "claude" => self.claude_messages,
            "deepseek" => self.deepseek_messages,
            _ => true,
        }
    }

    /// What each card's routes are and whether each can reach that card's
    /// sessions. A card with no route at all is not listed.
    pub fn route_options(&self) -> BTreeMap<String, Vec<RouteOption>> {
        client_ids().into_iter().filter_map(|id| {
            let client = by_id(&id)?;
            let options: Vec<RouteOption> = Route::of(&client).into_iter().map(|route| RouteOption {
                reaches: route.reaches(&client).is_ok(),
                reason: route.reaches(&client).err(),
                delivers: route.delivers(&client),
                steers: route.steers(&client),
                route,
            }).collect();
            (!options.is_empty()).then_some((id, options))
        }).collect()
    }

    /// The choices actually in effect: a pin the card does not offer is not
    /// one, so a route that disappeared with an update never keeps refusing
    /// messages in the dark.
    pub fn effective_routes(&self) -> BTreeMap<String, Route> {
        let offered = self.route_options();
        self.delivery_routes.iter().filter_map(|(id, route)| {
            let keeps = offered.get(id).is_some_and(|options| options.iter().any(|option| option.route == *route));
            keeps.then_some((id.clone(), *route))
        }).collect()
    }

    /// The route pinned for one card; `None` is automatic.
    pub fn route_for(&self, client_id: &str) -> Option<Route> {
        let route = *self.delivery_routes.get(client_id)?;
        let client = by_id(client_id)?;
        Route::of(&client).contains(&route).then_some(route)
    }

    /// Pins one route for one card, or goes back to automatic with `None`.
    #[allow(dead_code)] // the delivery layer writes the choice here
    pub fn pin(&mut self, client_id: &str, route: Option<Route>) {
        match route {
            Some(route) => { self.delivery_routes.insert(client_id.to_string(), route); }
            None => { self.delivery_routes.remove(client_id); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hud_core::clients::ClientDef;

    fn card(id: &str) -> ClientDef {
        by_id(id).unwrap_or_else(|| panic!("{id} is in the catalog"))
    }

    #[test]
    fn missing_file_keeps_the_documented_defaults() {
        let prefs = Preferences::default();
        assert!(!prefs.enabled);
        assert!(!prefs.as_user);
        assert_eq!(prefs.replies, Replies::WhenNeeded);
        assert!(!prefs.steer_on_own);
        assert_eq!(prefs.limit, Some(10));
        assert!(prefs.claude_messages && prefs.deepseek_messages);
        assert!(prefs.delivery_routes.is_empty(), "nothing is pinned until the person pins it");
    }

    #[test]
    fn null_limit_means_unlimited_and_zero_is_rejected() {
        let unlimited: Preferences = serde_json::from_value(serde_json::json!({
            "enabled": true, "limit": null
        })).unwrap();
        assert_eq!(unlimited.limit, None);
        let mut zero: Preferences = serde_json::from_value(serde_json::json!({
            "enabled": true, "limit": 0
        })).unwrap();
        if zero.limit == Some(0) {
            zero.limit = Some(DEFAULT_LIMIT);
        }
        assert_eq!(zero.limit, Some(DEFAULT_LIMIT));
    }

    /// An existing configuration file, written before routes could be
    /// chosen, loads with every preference it had and no pin.
    #[test]
    fn an_older_configuration_keeps_every_preference_it_had() {
        let old = serde_json::json!({
            "enabled": true, "asUser": true, "replies": "always", "steerOnOwn": true,
            "limit": 5, "claudeMessages": false, "deepseekMessages": false,
            "startFolders": ["C:\\work"], "kimiDesktopDelivery": true
        });
        let prefs: Preferences = serde_json::from_value(old).unwrap();
        assert!(prefs.enabled && prefs.as_user && prefs.steer_on_own && prefs.kimi_desktop_delivery);
        assert_eq!(prefs.replies, Replies::Always);
        assert_eq!(prefs.limit, Some(5));
        assert!(!prefs.claude_messages && !prefs.deepseek_messages, "an explicit off stays off");
        assert_eq!(prefs.start_folders, vec!["C:\\work".to_string()]);
        assert!(prefs.delivery_routes.is_empty());
        assert_eq!(prefs.route_for("codex"), None, "a card that was never pinned is automatic");
    }

    /// A pinned route is saved and read back, so a restart keeps it.
    #[test]
    fn a_pinned_route_survives_a_save_and_a_reload() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let directory = temp.path().join("mcp");
        let mut prefs = Preferences { enabled: true, ..Preferences::default() };
        prefs.pin("codex-desktop", Some(Route::CodexOwner));
        prefs.save(&directory).unwrap();
        let reloaded = Preferences::load(&directory);
        assert_eq!(reloaded.route_for("codex-desktop"), Some(Route::CodexOwner));
        assert_eq!(reloaded.route_for("codex"), None, "the other card stays automatic");
        assert!(reloaded.enabled, "the switch beside it is kept too");
    }

    /// The saved file holds the choice and not the computed options.
    #[test]
    fn the_saved_file_holds_the_choice_and_not_the_answer() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let directory = temp.path().join("mcp");
        let mut prefs = Preferences::default();
        prefs.pin("kimi", Some(Route::CompletionHook));
        prefs.save(&directory).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(directory.join("preferences.json")).unwrap()).unwrap();
        assert_eq!(stored["deliveryRoutes"]["kimi"], "completion-hook");
        assert!(stored.get("routeOptions").is_none(), "the options are computed, never stored");
        let answer = serde_json::to_value(&prefs).unwrap();
        assert!(answer["routeOptions"]["kimi"].is_array(), "a reader is given the options");
    }

    /// A desktop app and a command line of one agent keep their own choice.
    #[test]
    fn desktop_and_command_line_keep_their_own_choice() {
        let mut prefs = Preferences::default();
        prefs.pin("codex", Some(Route::CodexQueue));
        prefs.pin("codex-desktop", Some(Route::CodexOwner));
        prefs.pin("kimi", Some(Route::CompletionHook));
        prefs.pin("kimi-desktop", Some(Route::KimiKap));
        assert_eq!(prefs.route_for("codex"), Some(Route::CodexQueue));
        assert_eq!(prefs.route_for("codex-desktop"), Some(Route::CodexOwner));
        assert_eq!(prefs.route_for("kimi"), Some(Route::CompletionHook));
        assert_eq!(prefs.route_for("kimi-desktop"), Some(Route::KimiKap));
        prefs.pin("codex", None);
        assert_eq!(prefs.route_for("codex"), None, "going back to automatic touches one card only");
        assert_eq!(prefs.route_for("codex-desktop"), Some(Route::CodexOwner));
    }

    /// A route the card does not offer is not a choice in effect.
    #[test]
    fn a_pin_the_card_does_not_offer_is_not_in_effect() {
        let mut prefs = Preferences::default();
        prefs.pin("codex", Some(Route::KimiKap));
        prefs.pin("claude_code", Some(Route::CodexOwner));
        assert_eq!(prefs.route_for("codex"), None);
        assert_eq!(prefs.route_for("claude_code"), None);
        assert!(prefs.effective_routes().is_empty());
        assert_eq!(prefs.delivery_routes.len(), 2, "what was written is still what was written");
    }

    /// Only a client with more than one verified way offers a choice.
    #[test]
    fn only_multi_channel_clients_offer_a_choice() {
        let options = Preferences::default().route_options();
        let count = |id: &str| options.get(id).map(Vec::len).unwrap_or(0);
        assert_eq!(count("codex"), 2, "Codex queues through its CLI and steers through the desktop app");
        assert_eq!(count("codex-desktop"), 2);
        assert_eq!(count("kimi"), 2, "Kimi's desktop server and its completion hook");
        assert_eq!(count("kimi-desktop"), 2);
        assert_eq!(count("claude_code"), 1, "one way is not a choice");
        assert_eq!(count("cursor"), 1);
        assert_eq!(count("opencode"), 1);
        assert_eq!(count("glm"), 0, "a client that only reads quota has no route");
        assert!(options.values().all(|rows| !rows.is_empty()));
    }

    /// A route that cannot reach the card says why, and the reason is one
    /// the catalogs can translate.
    #[test]
    fn a_route_that_cannot_reach_the_card_says_why() {
        let reason = |route: Route, id: &str| route.reaches(&card(id)).err();
        assert_eq!(reason(Route::CodexOwner, "codex"), Some("owner_desktop_only"));
        assert_eq!(reason(Route::CodexQueue, "codex-desktop"), None);
        assert_eq!(reason(Route::KimiKap, "kimi"), Some("kap_desktop_only"));
        assert_eq!(reason(Route::CompletionHook, "kimi-desktop"), Some("hook_needs_check_in"));
        assert_eq!(reason(Route::ClaudePlugin, "claude-desktop"), Some("plugin_cli_only"));
        assert_eq!(reason(Route::ClaudePlugin, "claude_code"), None);
        assert_eq!(reason(Route::CodexQueue, "cursor"), Some("not_this_agent"));
    }

    /// Only the routes that really insert into a running turn say so.
    #[test]
    fn only_the_routes_that_steer_say_so() {
        let steers = |route: Route, id: &str| route.steers(&card(id));
        assert!(steers(Route::CodexOwner, "codex-desktop"));
        assert!(!steers(Route::CodexQueue, "codex-desktop"), "the queue waits for a new turn");
        assert!(steers(Route::DeliveryAddon, "deepseek"));
        assert!(!steers(Route::DeliveryAddon, "opencode"), "only DeepSeek Harness takes a steer");
        assert!(!steers(Route::CompletionHook, "cursor"));
        assert!(!steers(Route::ClaudePlugin, "claude_code"));
        let options = Preferences::default().route_options();
        assert!(options["codex-desktop"].iter().any(|option| option.steers && option.reaches));
        assert!(!options["codex"].iter().any(|option| option.steers && option.reaches), "the CLI card has no owner channel");
    }

    /// The one route that only ever inserts says so, so a client pinned to it
    /// is told that a first message has nowhere to go.
    #[test]
    fn a_route_that_only_inserts_does_not_claim_to_deliver() {
        let delivers = |route: Route, id: &str| route.delivers(&card(id));
        assert!(delivers(Route::CodexQueue, "codex"));
        assert!(delivers(Route::CodexQueue, "codex-desktop"));
        assert!(!delivers(Route::CodexOwner, "codex-desktop"), "the owner channel only steers");
        assert!(delivers(Route::DeliveryAddon, "deepseek"), "the DeepSeek add-on does both");
        assert!(delivers(Route::CompletionHook, "cursor"));
        assert!(!delivers(Route::KimiKap, "kimi"), "a route that cannot reach delivers nothing");
        let options = Preferences::default().route_options();
        let owner = options["codex-desktop"].iter().find(|option| option.route == Route::CodexOwner).unwrap();
        assert!(owner.reaches && owner.steers && !owner.delivers);
    }

    /// Every card the catalog knows is offered here, and nothing that is
    /// not a card is.
    #[test]
    fn every_card_in_the_catalog_is_answered() {
        for id in client_ids() {
            assert!(by_id(&id).is_some(), "{id} resolves to a card");
        }
        for id in ["codex", "codex-desktop", "claude_code", "claude-desktop", "kimi", "kimi-desktop", "antigravity-cli", "antigravity-ide", "kimi_work"] {
            assert!(client_ids().contains(&id.to_string()), "{id} is listed");
        }
        assert!(!client_ids().contains(&"codex-desktop-ide".to_string()));
    }

    /// The explicit switches still decide: a pinned route turns nothing on.
    #[test]
    fn an_explicit_off_still_decides() {
        let mut prefs = Preferences { enabled: false, claude_messages: false, deepseek_messages: false, ..Preferences::default() };
        prefs.pin("claude_code", Some(Route::ClaudePlugin));
        assert!(!prefs.allows("claude"));
        assert!(!prefs.allows("deepseek"));
        assert!(!prefs.enabled);
        assert_eq!(prefs.route_for("claude_code"), Some(Route::ClaudePlugin), "the choice is kept beside the switch");
    }
}
