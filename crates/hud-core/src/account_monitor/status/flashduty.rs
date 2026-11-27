use super::ServiceIncident;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Summary {
    active_changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    status: String,
    title: Option<String>,
    #[serde(default)]
    updates: Vec<Update>,
    #[serde(default)]
    affected_components: Vec<Component>,
}

#[derive(Deserialize)]
struct Update {
    at_seconds: i64,
    #[serde(default)]
    component_changes: Vec<Component>,
}

#[derive(Deserialize)]
struct Component {
    #[serde(alias = "component_name")]
    name: String,
    status: String,
}

fn normalize(value: &str) -> (&'static str, u8) {
    match value {
        "maintenance" => ("under_maintenance", 1),
        "degraded" => ("degraded_performance", 2),
        "partial_outage" => ("partial_outage", 3),
        "full_outage" => ("major_outage", 4),
        _ => ("operational", 0),
    }
}

fn load_summary(page: &str) -> Option<Summary> {
    // Flashduty publishes this data in the server-rendered page. Decode the JSON
    // string inside each React Flight frame without evaluating page JavaScript.
    for fragment in page.split("self.__next_f.push([1,").skip(1) {
        let Some((encoded, _)) = fragment.split_once("</script>") else { continue };
        let mut frames = serde_json::Deserializer::from_str(encoded).into_iter::<String>();
        let Some(Ok(frame)) = frames.next() else { continue };
        for row in frame.lines().filter(|row| row.contains("\"active_changes\":")) {
            let Some((_, payload)) = row.split_once(':') else { continue };
            let Ok(payload) = serde_json::from_str::<Value>(payload) else { continue };
            let Some(data) = payload.get(3).and_then(|props| props.get("initialData")) else { continue };
            if let Ok(summary) = serde_json::from_value(data.clone()) {
                return Some(summary);
            }
        }
    }
    None
}

pub(super) fn summarize(url: &str, page: &str, now: i64) -> Result<Option<ServiceIncident>, ()> {
    let summary = load_summary(page).ok_or(())?;
    let mut worst = 0;
    let mut result = None::<ServiceIncident>;
    for change in summary.active_changes {
        if !matches!(
            change.status.as_str(),
            "investigating" | "identified" | "monitoring" | "ongoing" | "in_progress"
        ) {
            continue;
        }
        let mut components = BTreeMap::new();
        for component in &change.affected_components {
            components.insert(component.name.as_str(), (i64::MIN, component));
        }
        for update in &change.updates {
            for component in &update.component_changes {
                let candidate = components.entry(&component.name).or_insert((i64::MIN, component));
                if update.at_seconds >= candidate.0 {
                    *candidate = (update.at_seconds, component);
                }
            }
        }
        let fallback = change.status == "ongoing" || change.status == "in_progress";
        for (_, component) in components.into_values() {
            let (status, severity) = normalize(&component.status);
            let (status, severity) = if severity == 0 && fallback {
                ("under_maintenance", 1)
            } else {
                (status, severity)
            };
            if severity == 0 || severity < worst {
                continue;
            }
            if severity > worst {
                worst = severity;
                result = Some(ServiceIncident {
                    status: status.to_owned(),
                    components: Vec::new(),
                    incident: change.title.as_ref().map(|title| title.chars().take(180).collect()),
                    page: url.to_owned(),
                    checked_at_ms: now,
                });
            }
            if let Some(incident) = result.as_mut() {
                if !incident.components.contains(&component.name) {
                    incident.components.push(component.name.clone());
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_history_and_uses_latest_component_severity() {
        let payload = json!(["$","$L41",null,{"initialData":{"active_changes":[
            {"status":"resolved","affected_components":[{"name":"Historical","status":"full_outage"}]},
            {"status":"investigating","title":"API errors","updates":[
                {"at_seconds":1,"component_changes":[{"component_name":"API","status":"full_outage"}]},
                {"at_seconds":2,"component_changes":[{"component_name":"API","status":"degraded"}]}
            ]}
        ]}}]);
        let frame = serde_json::to_string(&format!("3b:{payload}\n")).unwrap();
        let page = format!("<script>self.__next_f.push([1,{frame}])</script>");
        let report = summarize("https://status.deepseek.com/", &page, 500).unwrap().unwrap();
        assert_eq!(report.status, "degraded_performance");
        assert_eq!(report.components, ["API"]);
        assert_eq!(report.incident.as_deref(), Some("API errors"));
        assert!(summarize(report.page.as_str(), "<html>unavailable</html>", 500).is_err());
    }
}
