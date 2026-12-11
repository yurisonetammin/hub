use rusqlite::{params, TransactionBehavior};

use super::{error, id, Store};

pub(in crate::workspace) struct DraftBatch<'a> {
    pub room: &'a str,
    pub kind: &'a str,
    pub prompt: &'a str,
    pub aspect: &'a str,
    pub source: Option<&'a str>,
    pub source_path: Option<&'a str>,
    pub provider: &'a str,
    pub model: Option<&'a str>,
    pub parameters: &'a str,
    pub count: u32,
}

pub(in crate::workspace) fn insert(store: &Store, draft: DraftBatch<'_>) -> Result<String, String> {
    let mut db = store.connect()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    if let Some(source) = draft.source {
        let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM media_job j JOIN room r ON r.id=j.room WHERE
            j.id=?1 AND j.kind='image' AND j.state='completed' AND r.project=(SELECT project FROM room WHERE id=?2))",
            [source,draft.room], |row| row.get(0)).map_err(error)?;
        if !valid {
            return Err("Select a completed image from this project.".into());
        }
    }
    let batch = (draft.count > 1).then(id);
    let ids = (0..draft.count).map(|_| id()).collect::<Vec<_>>();
    for job in &ids {
        tx.execute("INSERT INTO media_job(id,room,kind,prompt,aspect,source,source_path,provider,model,params_json,batch_id)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![job,draft.room,draft.kind,draft.prompt,draft.aspect,draft.source,draft.source_path,draft.provider,
                draft.model,draft.parameters,batch]).map_err(error)?;
    }
    tx.commit().map_err(error)?;
    for job in &ids {
        store.media_event(job);
    }
    ids.into_iter()
        .next()
        .ok_or_else(|| "No media draft was created.".into())
}
