//! Pull one task into the recent window when a jump target is older than the page.

use super::Store;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

impl Store {
    pub fn pin_task(&self, value: &mut Value, task: &str) -> Result<(), String> {
        let items = value.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        if items.iter().any(|item| item.get("id").and_then(Value::as_str) == Some(task)) {
            value["anchored"] = json!(false);
            return Ok(());
        }
        let row: Option<String> = self.connect()?.query_row(
            "SELECT json_object('kind','task','id',id,'text',prompt,'at',at,'status',status,'detail',detail,'result',result) FROM task WHERE id=?1",
            [task],
            |record| record.get(0),
        ).optional().map_err(|err| err.to_string())?;
        match row {
            Some(text) => {
                let mut next = items;
                next.insert(0, serde_json::from_str(&text).unwrap_or_else(|_| json!({ "id": task, "kind": "task" })));
                value["items"] = json!(next);
                value["anchored"] = json!(true);
                Ok(())
            }
            None => {
                value["missingTarget"] = json!(task);
                Err(format!("That task is no longer available: {task}"))
            }
        }
    }
}
