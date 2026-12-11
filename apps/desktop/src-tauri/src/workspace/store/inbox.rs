use serde_json::{json, Value};

use super::{budget_gate, values, Store};

impl Store {
    pub fn inbox_extra(&self) -> Result<Vec<Value>, String> {
        let db = self.connect()?;
        let mut rows = values(&db, "SELECT json_object('kind','managed_approval','id',c.id,'room',c.room,'roomName',r.name,'project',p.name,
            'session','managed:' || c.id,'botId',b.id,'bot',COALESCE(b.name,c.name),'text',c.name,'status','approval','detail',c.detail,
            'approval',json(c.approval))
            FROM managed_chat c JOIN room r ON r.id=c.room JOIN project p ON p.id=r.project
            LEFT JOIN bot b ON b.session='managed:' || c.id WHERE c.status='approval' LIMIT 40", [])?;
        rows.extend(values(&db, "SELECT json_object('kind','media_draft','id',j.id,'room',j.room,'roomName',r.name,'project',p.name,
            'text',j.prompt,'status','draft','bot','media')
            FROM media_job j JOIN room r ON r.id=j.room JOIN project p ON p.id=r.project WHERE j.state='draft' LIMIT 40", [])?);
        rows.extend(values(&db, "SELECT json_object('kind','workflow_gate','id',w.id,'gate',s.key,'room',w.room,
            'roomName',r.name,'project',p.name,'text',COALESCE(json_extract(s.value,'$.prompt'),s.key),'status','waiting_gate')
            FROM workflow_run w JOIN room r ON r.id=w.room JOIN project p ON p.id=r.project,
            json_each(w.state_json,'$.nodes') s WHERE w.status='waiting_gate' AND json_extract(s.value,'$.status')='waiting_gate' LIMIT 40", [])?);
        Ok(rows)
    }

    pub fn tag_quota(&self, result: &mut Value) {
        let Some(used) = result.get("usedPct").and_then(Value::as_f64) else { return };
        let warn = result.get("warnPct").and_then(Value::as_u64).unwrap_or(85).min(100) as u8;
        result["quotaStatus"] = json!(budget_gate::quota_status(used, warn));
    }
}
