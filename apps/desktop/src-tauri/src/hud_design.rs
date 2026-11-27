mod catalog;
mod editing;
mod panel;
mod screenshot;
mod style;

use panel::Panels;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use style::valid_color;
use tauri::{AppHandle, Emitter, Manager, State};

const CHANGED: &str = "hud://design";
const TABS: [&str; 4] = ["live", "ledger", "hooks", "rules"];
const WIDGETS: [&str; 3] = ["counts", "filters", "quota"];

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Layout {
    accent: Option<String>,
    surface_opacity: Option<f64>,
    compact: bool,
    tab_order: Vec<String>,
    hidden_widgets: Vec<String>,
    caption: Option<String>,
    panels: Panels,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Proposal {
    revision: u64,
    layout: Option<Layout>,
    edit: Option<Vec<editing::Edit>>,
}

impl Layout {
    fn validate(&self) -> Result<(), String> {
        if self
            .accent
            .as_deref()
            .is_some_and(|accent| !valid_color(accent))
        {
            return Err("accent must be a six-digit hex color".into());
        }
        if self
            .surface_opacity
            .is_some_and(|value| !(0.65..=0.98).contains(&value))
        {
            return Err("surfaceOpacity must be between 0.65 and 0.98".into());
        }
        if !self.tab_order.is_empty()
            && (self.tab_order.len() != TABS.len()
                || !TABS
                    .iter()
                    .all(|tab| self.tab_order.iter().any(|id| id == tab)))
        {
            return Err("tabOrder must contain each of live, ledger, hooks and rules once".into());
        }
        if self.hidden_widgets.len() > WIDGETS.len()
            || self
                .hidden_widgets
                .iter()
                .any(|id| !WIDGETS.contains(&id.as_str()))
        {
            return Err("hiddenWidgets accepts counts, filters and quota".into());
        }
        if self
            .caption
            .as_ref()
            .is_some_and(|text| text.chars().count() > 80 || text.chars().any(|ch| ch.is_control()))
        {
            return Err("caption must be a single line of at most 80 characters".into());
        }
        self.panels.validate()
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct SavedDesign {
    enabled: bool,
    layout: Layout,
}

#[derive(Default)]
struct DesignState {
    saved: SavedDesign,
    draft: Option<Layout>,
    revision: u64,
}

impl DesignState {
    fn layout(&self) -> &Layout {
        self.draft.as_ref().unwrap_or(&self.saved.layout)
    }

    fn propose(&mut self, proposal: Proposal) -> Result<(), String> {
        if !self.saved.enabled {
            return Err("HUD customization was disabled.".into());
        }
        self.check_revision(proposal.revision)?;
        let candidate = match (proposal.layout, proposal.edit) {
            (Some(layout), None) => layout,
            (None, Some(edits)) => {
                let mut layout = self.layout().clone();
                layout.panels = editing::apply(layout.panels, edits)?;
                layout
            }
            _ => return Err("Provide either layout or edit.".into()),
        };
        candidate.validate()?;
        self.draft = Some(candidate);
        Ok(())
    }

    fn check_revision(&self, expected: u64) -> Result<(), String> {
        if expected == self.revision {
            Ok(())
        } else {
            Err("HUD state changed. Read get_hud again.".into())
        }
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut DesignState) -> Result<(), String>,
    ) -> Result<Value, String> {
        change(self)?;
        self.revision = self.revision.saturating_add(1);
        Ok(self.view())
    }

    fn view(&self) -> Value {
        json!({
            "enabled": self.saved.enabled,
            "revision": self.revision,
            "draft": self.draft.is_some(),
            "layout": self.layout(),
        })
    }
}

pub struct HudDesign {
    path: PathBuf,
    state: Mutex<DesignState>,
    capture: screenshot::Capture,
}

impl HudDesign {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("hud-design.json");
        let saved = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SavedDesign>(&bytes).ok())
            .filter(|saved| saved.layout.validate().is_ok())
            .unwrap_or_default();
        Self {
            path,
            state: Mutex::new(DesignState {
                saved,
                ..DesignState::default()
            }),
            capture: screenshot::Capture::default(),
        }
    }

    fn persist(&self, saved: &SavedDesign) -> Result<(), String> {
        let parent = self.path.parent().ok_or("Missing HUD settings directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temp = self.path.with_extension("tmp");
        fs::write(
            &temp,
            serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?,
        )
        .and_then(|()| fs::rename(temp, &self.path))
        .map_err(|e| format!("Could not save HUD design: {e}"))
    }

    fn update(
        &self,
        app: &AppHandle,
        change: impl FnOnce(&mut DesignState) -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut state = self.state.lock().map_err(|e| e.to_string())?;
        let view = state.update(change)?;
        drop(state);
        let _ = app.emit(CHANGED, ());
        Ok(view)
    }

    pub fn tools() -> Vec<Value> {
        let empty = json!({"type":"object","additionalProperties":false});
        let tool = crate::mcp::tool;
        vec![
            tool("get_hud", "Read the HUD layout, revision, and available components.", empty.clone()),
            tool("draft_hud", "Preview a layout or apply ordered component edits. Use the revision from get_hud. The user saves it from the HUD.", catalog::proposal_schema()),
            tool("get_hud_screenshot", "Capture a PNG of the current layout using redacted sample data.", json!({
                "type":"object","additionalProperties":false,
                "properties":{
                    "surface":{"enum":["rail","drawer"]},
                    "tab":{"enum":TABS,"description":"Drawer preview tab"}
                }
            })),
            tool("discard_hud_draft", "Discard the current unsaved HUD design.", empty.clone()),
            tool("finish_hud_edit", "Mark a preview ready for the user's review.", empty),
        ]
    }

    pub fn call(&self, app: &AppHandle, name: &str, args: Value) -> Result<Value, String> {
        if !self.state.lock().map_err(|e| e.to_string())?.saved.enabled {
            return Err("Enable HUD customization in Agent HUD's Agent Tools panel.".into());
        }
        match name {
            "get_hud" => {
                let mut view = self.state.lock().map_err(|e| e.to_string())?.view();
                view["catalog"] = catalog::catalog(Self::tools());
                Ok(view)
            }
            "draft_hud" => {
                let proposal: Proposal = serde_json::from_value(args).map_err(|e| e.to_string())?;
                let view = self.update(app, |state| state.propose(proposal))?;
                if let Some(shared) = app.try_state::<crate::AppSharedState>() {
                    let config = shared.manager.config();
                    if !config.dnd {
                        let _ = shared.manager.set_rail_collapsed(false);
                        crate::position_windows(app, &config, false);
                        if let Some(drawer) = app.get_webview_window("hud-drawer") {
                            let _ = drawer.show();
                        }
                    }
                }
                Ok(view)
            }
            "discard_hud_draft" => self.update(app, |state| {
                state.draft = None;
                Ok(())
            }),
            "finish_hud_edit" => Ok(json!({
                "draft": self.state.lock().map_err(|e| e.to_string())?.draft.is_some(),
                "note": "The HUD shows the draft. Use Save or Discard in Agent HUD."
            })),
            "get_hud_screenshot" => {
                let surface = args
                    .get("surface")
                    .and_then(Value::as_str)
                    .unwrap_or("drawer");
                if !["rail", "drawer"].contains(&surface) {
                    return Err("surface must be rail or drawer".into());
                }
                let tab = args.get("tab").and_then(Value::as_str).unwrap_or("live");
                if !TABS.contains(&tab) {
                    return Err("Unknown HUD drawer tab.".into());
                }
                self.capture.png(app, surface, tab)
            }
            _ => Err("Unknown HUD design tool".into()),
        }
    }
}

#[tauri::command]
pub fn get_hud_design(state: State<'_, HudDesign>) -> Result<Value, String> {
    Ok(state.state.lock().map_err(|e| e.to_string())?.view())
}

#[tauri::command]
pub fn set_hud_design_enabled(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, HudDesign>,
    enabled: bool,
) -> Result<Value, String> {
    if window.label() != "hud-drawer" {
        return Err("Open the Agent HUD drawer to change design settings.".into());
    }
    state.update(&app, |current| {
        let saved = SavedDesign {
            enabled,
            layout: current.saved.layout.clone(),
        };
        state.persist(&saved)?;
        current.saved = saved;
        if !enabled {
            current.draft = None;
        }
        Ok(())
    })
}

#[tauri::command]
pub fn resolve_hud_design(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, HudDesign>,
    revision: u64,
    save: bool,
) -> Result<Value, String> {
    if window.label() != "hud-drawer" {
        return Err("Open the Agent HUD drawer to review a design.".into());
    }
    state.update(&app, |current| {
        current.check_revision(revision)?;
        if save {
            let layout = current.draft.clone().ok_or("There is no draft")?;
            let saved = SavedDesign {
                enabled: current.saved.enabled,
                layout,
            };
            state.persist(&saved)?;
            current.saved = saved;
        }
        current.draft = None;
        Ok(())
    })
}

#[tauri::command]
pub fn hud_capture_ready(window: tauri::WebviewWindow, key: String) {
    if window.label() == screenshot::LABEL {
        if let Some(state) = window.try_state::<HudDesign>() {
            state.capture.ready(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> DesignState {
        DesignState {
            saved: SavedDesign {
                enabled: true,
                layout: Layout::default(),
            },
            ..DesignState::default()
        }
    }

    fn propose(state: &mut DesignState, payload: Value) -> Result<Value, String> {
        let proposal = serde_json::from_value(payload).map_err(|error| error.to_string())?;
        state.update(|state| state.propose(proposal))
    }

    #[test]
    fn a_stale_revision_cannot_replace_an_existing_draft() {
        let mut state = state();
        let first = propose(
            &mut state,
            json!({"revision":0,"layout":{"caption":"Initial draft"}}),
        )
        .unwrap();
        let stale = propose(
            &mut state,
            json!({"revision":0,"layout":{"caption":"Stale draft"}}),
        );
        assert!(stale.unwrap_err().contains("state changed"));
        assert_eq!(state.view(), first);
        assert_eq!(state.revision, 1);
    }

    #[test]
    fn supports_ordered_edits_and_rolls_back_the_batch_on_invalid_tree() {
        let mut state = state();
        let first = propose(
            &mut state,
            json!({"revision":0,"edit":[
                {"op":"insert","panel":"live","parent":"panel","index":0,"node":{
                    "id":"top","type":"row","children":[{"id":"clock","type":"clock"}]
                }},
                {"op":"move","panel":"live","id":"sessions","parent":"top"}
            ]}),
        )
        .unwrap();
        assert_eq!(
            first["layout"]["panels"]["live"]["children"][0]["children"][1]["slot"],
            "sessions"
        );
        assert!(propose(
            &mut state,
            json!({"revision":1,"edit":[
                {"op":"remove","panel":"live","id":"clock"},
                {"op":"move","panel":"live","id":"top","parent":"sessions"}
            ]})
        )
        .is_err());
        assert_eq!(state.view(), first);
    }

    #[test]
    fn rejects_duplicate_slots_and_non_declarative_styles() {
        let mut state = state();
        for children in [
            json!([
                {"id":"one","type":"slot","slot":"sessions"},
                {"id":"two","type":"slot","slot":"sessions"}
            ]),
            json!([{"id":"node","type":"text","text":"Title","style":{"background":"url(https://test.invalid)"}}]),
            json!([{"id":"node","type":"text","text":"Title","style":{"position":"fixed"}}]),
            json!([{"id":"node","type":"slot","slot":"summmary"}]),
        ] {
            assert!(propose(
                &mut state,
                json!({"revision":0,"layout":{"panels":{"live":{
                    "id":"panel","type":"column","children":children
                }}}})
            )
            .is_err());
        }
        assert_eq!(state.revision, 0);
        assert!(state.draft.is_none());
    }

    #[test]
    fn legacy_layout_and_new_panels_can_be_loaded() {
        let legacy: SavedDesign = serde_json::from_value(json!({"enabled":true,"layout":{
            "accent":"#012abc","compact":true,"tabOrder":["ledger","live","hooks","rules"]
        }}))
        .unwrap();
        legacy.layout.validate().unwrap();
        let mut state = DesignState {
            saved: legacy,
            ..DesignState::default()
        };
        let draft = propose(
            &mut state,
            json!({"revision":0,"edit":[
                {"op":"insert","panel":"ledger","parent":"panel","node":{
                    "id":"summary_chart","type":"chart","measure":"daily_cost"
                }}
            ]}),
        )
        .unwrap();
        assert_eq!(draft["layout"]["accent"], "#012abc");
        let reload: SavedDesign =
            serde_json::from_value(json!({"enabled":true,"layout":draft["layout"]})).unwrap();
        reload.layout.validate().unwrap();
    }

    #[test]
    fn repeat_fields_are_scoped_without_amplifying_native_slots() {
        let mut state = state();
        let layout = |children: Value| json!({"revision":0,"layout":{"panels":{"live":{
            "id":"panel","type":"grid","columns":2,"children":[{
                "id":"repeat","type":"repeat","collection":"sessions","limit":3,
                "style":{"colSpan":2},"children":children
            }]
        }}}});
        for children in [
            json!([{"id":"balance","type":"field","field":"balance"}]),
            json!([{"id":"nested","type":"repeat","collection":"windows"}]),
            json!([{"id":"built-in","type":"slot","slot":"sessions"}]),
        ] {
            assert!(propose(&mut state, layout(children)).is_err());
        }
        let draft = propose(&mut state, layout(json!([
            {"id":"session","type":"field","field":"title","style":{"color":"#eeccff"}}
        ]))).unwrap();
        assert_eq!(draft["layout"]["panels"]["live"]["children"][0]["limit"], 3);
    }
}
