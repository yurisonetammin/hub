use super::{
    panel::{Node, Panel, LEDGER_SLOTS, LIVE_SLOTS, MAX_DEPTH, MAX_NODES},
    TABS, WIDGETS,
};
use serde_json::{json, Value};

const COLOR: &str = "^#[0-9a-fA-F]{6}$";

pub(super) fn proposal_schema() -> Value {
    let color = json!({"type":"string","pattern":COLOR});
    json!({
        "type":"object",
        "additionalProperties":false,
        "required":["revision"],
        "oneOf":[{"required":["layout"]},{"required":["edit"]}],
        "properties":{
            "revision":{"type":"integer","minimum":0},
            "edit":{
                "type":"array","minItems":1,"maxItems":32,
                "items":{
                    "type":"object","required":["op","panel"],"additionalProperties":false,
                    "properties":{
                        "op":{"enum":["insert","move","replace","remove","reset"]},
                        "panel":{"enum":["live","ledger"]},
                        "id":{"type":"string"},
                        "parent":{"type":"string"},
                        "index":{"type":"integer","minimum":0},
                        "node":{"$ref":"#/$defs/node"}
                    },
                    "allOf":[
                        {"if":{"properties":{"op":{"const":"insert"}}},"then":{"required":["parent","node"]}},
                        {"if":{"properties":{"op":{"const":"move"}}},"then":{"required":["id","parent"]}},
                        {"if":{"properties":{"op":{"const":"replace"}}},"then":{"required":["id","node"]}},
                        {"if":{"properties":{"op":{"const":"remove"}}},"then":{"required":["id"]}}
                    ]
                }
            },
            "layout":{
                "type":"object","additionalProperties":false,
                "properties":{
                    "accent":{"type":["string","null"],"pattern":COLOR},
                    "surfaceOpacity":{"type":["number","null"],"minimum":0.65,"maximum":0.98},
                    "compact":{"type":"boolean"},
                    "tabOrder":{"type":"array","items":{"enum":TABS},"uniqueItems":true},
                    "hiddenWidgets":{"type":"array","items":{"enum":WIDGETS},"uniqueItems":true},
                    "caption":{"type":["string","null"],"maxLength":80},
                    "panels":{
                        "type":"object","additionalProperties":false,
                        "properties":{
                            "live":{"anyOf":[{"$ref":"#/$defs/node"},{"type":"null"}]},
                            "ledger":{"anyOf":[{"$ref":"#/$defs/node"},{"type":"null"}]}
                        }
                    }
                }
            }
        },
        "$defs":{
            "node":{
                "type":"object","required":["id","type"],"additionalProperties":false,
                "properties":{
                    "id":{"type":"string","pattern":"^[a-zA-Z0-9_-]{1,50}$"},
                    "type":{"enum":["row","column","grid","slot","text","divider","clock","metric","quota","balance","chart","repeat","field"]},
                    "children":{"type":"array","maxItems":MAX_NODES,"items":{"$ref":"#/$defs/node"}},
                    "style":{
                        "type":"object","additionalProperties":false,
                        "properties":{
                            "color":color,"background":color,"borderColor":color,
                            "radius":bounded(0,24),"padding":bounded(0,24),"gap":bounded(0,24),
                            "width":{"type":"integer","minimum":24,"maximum":400},
                            "fontSize":bounded(9,32),"bold":{"type":"boolean"},
                            "align":{"enum":["start","center","end","stretch"]},
                            "colSpan":bounded(1,4),"rowSpan":bounded(1,4)
                        }
                    },
                    "columns":bounded(1,4),
                    "slot":{"enum":LIVE_SLOTS.iter().chain(LEDGER_SLOTS.iter()).collect::<Vec<_>>()},
                    "label":{"type":"string","maxLength":80},
                    "text":{"type":"string","maxLength":160},
                    "measure":{"enum":["sessions","running","today_tokens","today_cost","total_tokens","total_cost","daily_tokens","daily_cost"]},
                    "variant":{"enum":["bar","ring","number"]},
                    "agent":{"type":"string","description":"Agent identifier such as codex or claude_code."},
                    "window":{"type":"string","maxLength":100,"description":"Exact quota window label, case insensitive."},
                    "remaining":{"type":"boolean"},
                    "collection":{"enum":["sessions","windows","balances"],"description":"Source for repeat nodes"},
                    "limit":bounded(1,12),
                    "field":{
                        "enum":["agent","title","status","model","provider","window","used","remaining","balance","currency"],
                        "description":"Data field from the containing repeat"
                    }
                }
            }
        }
    })
}

fn bounded(min: u8, max: u8) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}

pub(super) fn catalog(tools: Vec<Value>) -> Value {
    json!({
        "tabs": TABS,
        "widgets": WIDGETS,
        "slots": {"live":LIVE_SLOTS,"ledger":LEDGER_SLOTS},
        "defaultPanels": {"live":Node::default_panel(Panel::Live),"ledger":Node::default_panel(Panel::Ledger)},
        "limits": {"nodesPerPanel":MAX_NODES,"depthPerPanel":MAX_DEPTH},
        "collections":{
            "sessions":["agent","title","status","model"],
            "windows":["agent","provider","window","used","remaining"],
            "balances":["agent","provider","balance","currency"]
        },
        "tools": tools,
        "exampleEdit": [
            {"op":"insert","panel":"live","parent":"panel","index":0,"node":{
                "id":"status","type":"row","style":{"gap":8},"children":[
                    {"id":"clock","type":"clock"},
                    {"id":"running","type":"metric","measure":"running"}
                ]
            }},
            {"op":"move","panel":"live","id":"sessions","parent":"panel","index":1}
        ]
    })
}
