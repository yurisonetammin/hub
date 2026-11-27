mod fields;

use super::style::Style;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub(super) const MAX_NODES: usize = 48;
pub(super) const MAX_DEPTH: usize = 6;
pub(super) const LIVE_SLOTS: [&str; 2] = ["filters", "sessions"];
pub(super) const LEDGER_SLOTS: [&str; 6] = [
    "summary",
    "accounts",
    "relays",
    "budget",
    "trend",
    "breakdown",
];

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Panel {
    Live,
    Ledger,
}

impl Panel {
    pub(super) fn slots(self) -> &'static [&'static str] {
        match self {
            Self::Live => &LIVE_SLOTS,
            Self::Ledger => &LEDGER_SLOTS,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Panels {
    live: Option<Node>,
    ledger: Option<Node>,
}

impl Panels {
    pub(super) fn reset(&mut self, panel: Panel) {
        match panel {
            Panel::Live => self.live = None,
            Panel::Ledger => self.ledger = None,
        }
    }

    pub(super) fn node_mut(&mut self, panel: Panel) -> &mut Node {
        let node = match panel {
            Panel::Live => &mut self.live,
            Panel::Ledger => &mut self.ledger,
        };
        node.get_or_insert_with(|| Node::default_panel(panel))
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        for (panel, node) in [(Panel::Live, &self.live), (Panel::Ledger, &self.ledger)] {
            if let Some(node) = node {
                node.validate(panel)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Row,
    Column,
    Grid,
    Slot,
    Text,
    Divider,
    Clock,
    Metric,
    Quota,
    Balance,
    Chart,
    Repeat,
    Field,
}

impl Kind {
    pub(super) fn is_container(self) -> bool {
        matches!(self, Self::Row | Self::Column | Self::Grid | Self::Repeat)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Measure {
    Sessions,
    Running,
    TodayTokens,
    TodayCost,
    TotalTokens,
    TotalCost,
    DailyTokens,
    DailyCost,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Gauge {
    Bar,
    Ring,
    Number,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Collection {
    Sessions,
    Windows,
    Balances,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    Agent,
    Title,
    Status,
    Model,
    Provider,
    Window,
    Used,
    Remaining,
    Balance,
    Currency,
}

impl Collection {
    fn supports(self, field: Field) -> bool {
        match field {
            Field::Agent => true,
            Field::Title | Field::Status | Field::Model => matches!(self, Self::Sessions),
            Field::Provider => matches!(self, Self::Windows | Self::Balances),
            Field::Window | Field::Used | Field::Remaining => matches!(self, Self::Windows),
            Field::Balance | Field::Currency => matches!(self, Self::Balances),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Node {
    pub(super) id: String,
    #[serde(rename = "type")]
    pub(super) kind: Kind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<Style>,
    #[serde(skip_serializing_if = "Option::is_none")]
    columns: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    measure: Option<Measure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<Gauge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent: Option<hud_core::AgentKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remaining: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection: Option<Collection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<Field>,
}

impl Node {
    pub(super) fn default_panel(panel: Panel) -> Self {
        let empty = || Self {
            id: String::new(),
            kind: Kind::Column,
            children: Vec::new(),
            style: None,
            columns: None,
            slot: None,
            text: None,
            label: None,
            measure: None,
            variant: None,
            agent: None,
            window: None,
            remaining: None,
            collection: None,
            limit: None,
            field: None,
        };
        Self {
            id: "panel".into(),
            children: panel
                .slots()
                .iter()
                .map(|slot| Self {
                    id: (*slot).to_owned(),
                    kind: Kind::Slot,
                    slot: Some((*slot).to_owned()),
                    ..empty()
                })
                .collect(),
            ..empty()
        }
    }

    pub(super) fn validate(&self, panel: Panel) -> Result<(), String> {
        if !matches!(self.kind, Kind::Row | Kind::Column | Kind::Grid) {
            return Err("A panel must start with a row, column or grid.".into());
        }
        let mut ids = HashSet::new();
        let mut slots = HashSet::new();
        self.visit(panel, 1, &mut ids, &mut slots, None)
    }

    fn visit<'a>(
        &'a self,
        panel: Panel,
        depth: usize,
        ids: &mut HashSet<&'a str>,
        slots: &mut HashSet<&'a str>,
        collection: Option<Collection>,
    ) -> Result<(), String> {
        let id = self.id.as_str();
        if depth > MAX_DEPTH || ids.len() >= MAX_NODES {
            return Err(format!(
                "A panel supports up to {MAX_NODES} nodes at depth {MAX_DEPTH}."
            ));
        }
        if id.is_empty()
            || id.len() > 50
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            || !ids.insert(id)
        {
            return Err(format!("Node ID {id:?} is invalid or used more than once."));
        }
        if let Some(style) = &self.style {
            style.validate(id)?;
        }
        if !self.children.is_empty() && !self.kind.is_container() {
            return Err(format!("Node {id} cannot contain children."));
        }
        self.validate_fields(panel, slots, collection)?;
        for child in &self.children {
            if let Some(columns) = self.columns {
                if child
                    .style
                    .as_ref()
                    .and_then(|s| s.col_span)
                    .is_some_and(|span| span > columns)
                {
                    return Err(format!(
                        "Node {} spans more columns than its parent grid.",
                        child.id
                    ));
                }
            }
            child.visit(panel, depth + 1, ids, slots, self.collection.or(collection))?;
        }
        Ok(())
    }
}
