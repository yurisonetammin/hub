//! Import a reference image and copy a finished asset into the project.
//! Video bytes stay on disk; this module never returns them as base64.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{fs, io::Read};

use super::local_ref;
use super::super::store::Store;

pub fn import(store: &Store, data_base64: Option<&str>, file_path: Option<&str>) -> Result<Value, String> {
    let bytes = if let Some(data) = data_base64.filter(|value| !value.trim().is_empty()) {
        if data.len() > 12 * 1024 * 1024 {
            return Err("Reference images must be a PNG, JPEG, or WEBP under 8 MB.".into());
        }
        STANDARD.decode(data.trim()).map_err(|_| "The reference image encoding is invalid.".to_owned())?
    } else if let Some(path) = file_path.filter(|value| !value.trim().is_empty()) {
        let mut bytes = Vec::new();
        fs::File::open(path).and_then(|file| file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes))
            .map_err(|error| error.to_string())?;
        bytes
    } else {
        return Err("Choose a PNG, JPEG, or WEBP image.".into());
    };
    let mime = local_ref::sniff(&bytes)?;
    let (path, _) = local_ref::store_reference(&store.media_directory()?, &bytes)?;
    Ok(json!({ "path": path, "mime": mime }))
}

pub(in crate::workspace) fn export_job(store: &Store, room: &str, job: &str, relative: &str, target_bot: Option<&str>) -> Result<Value, String> {
    use crate::workspace::{store::{error,id,time}, memory::checked_path};
    use rusqlite::{params, TransactionBehavior};

    let root = std::path::PathBuf::from(store.root(room)?).canonicalize().map_err(|error| error.to_string())?;
    let target = local_ref::export_target(&root,relative)?;
    let target = checked_path(&root,&target)?;
    let (source,mime) = store.media_asset(job)?;
    if source.extension().zip(target.extension()).is_none_or(|(left,right)| !left.eq_ignore_ascii_case(right)) {
        return Err("Use the same file extension as the generated asset.".into());
    }
    let relative = target.strip_prefix(&root).map_err(|_| "Invalid export location.")?.to_string_lossy().replace('\\',"/");
    let (width,height) = super::dimensions::read(&source,&mime)?;
    let mut db = store.connect()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
    let owns_asset: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM media_job j JOIN room r ON r.id=j.room
        WHERE j.id=?1 AND j.state='completed' AND r.project=(SELECT project FROM room WHERE id=?2))",
        [job,room], |row| row.get(0)).map_err(error)?;
    if !owns_asset { return Err("The media asset belongs to another project.".into()); }
    let notified = if let Some(bot) = target_bot {
        let task = id();
        let text = format!("An approved asset is ready at {relative} ({width} × {height}, {mime}). It was exported to the project root {}. Use it in the project as appropriate.",root.display());
        let created = tx.execute("INSERT INTO task(id,room,bot,session,prompt,status,at) SELECT ?1,room,id,session,?2,'queued',?3
            FROM bot WHERE id=?4 AND room=?5 AND archived=0 AND session NOT LIKE 'media:%'",
            params![task,text,time(),bot,room]).map_err(error)?;
        if created == 0 { return Err("Choose an active coding member in this room.".into()); }
        Some(task)
    } else { None };
    let parent = target.parent().ok_or("Invalid export directory.")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    let mut input = fs::File::open(source).map_err(|error| error.to_string())?;
    std::io::copy(&mut input,&mut temp).map_err(|error| error.to_string())?;
    tx.execute("UPDATE media_job SET exported_path=?2 WHERE id=?1", params![job,relative]).map_err(error)?;
    temp.persist_noclobber(&target).map_err(|error| error.to_string())?;
    tx.commit().map_err(error)?;
    store.touch_room(room);
    store.poke();
    Ok(json!({"path":relative,"copied":true,"width":width,"height":height,"mime":mime,"task":notified}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn export_reports_dimensions_and_queues_one_notice_without_overwriting() {
        let dir = TempDir::new().unwrap();
        let project = dir.path().join("project");
        fs::create_dir(&project).unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(&project,"Main").unwrap();
        store.invite(&room,"coding-session","Coder").unwrap();
        let snapshot = store.snapshot(Some(&room)).unwrap();
        let bot = snapshot["members"][0]["id"].as_str().unwrap();
        let job = store.media_add(&room,"image","Graphic","1:1",None,None).unwrap();
        store.media_approve(&job).unwrap();
        store.media_claim(true,false).unwrap();
        let name = format!("{job}.png");
        let media = store.media_directory().unwrap();
        fs::create_dir(&media).unwrap();
        let image = image::RgbImage::new(23,42);
        image.save(media.join(&name)).unwrap();
        store.media_state(&job,"completed",None,Some((&name,"image/png")),None).unwrap();
        let result = export_job(&store,&room,&job,"public/assets/hero.png",Some(bot)).unwrap();
        assert_eq!(result["width"],23);
        assert_eq!(result["height"],42);
        assert_eq!(result["path"],"public/assets/hero.png");
        assert!(export_job(&store,&room,&job,"public/assets/hero.png",Some(bot)).is_err());
        let notice = store.claim().unwrap().unwrap();
        assert_eq!(notice.session,"coding-session");
        assert!(notice.prompt.contains("23 × 42"));
        store.report(&notice.id,"coding-session","completed","Received").unwrap();
        assert!(store.claim().unwrap().is_none());
        assert!(export_job(&store,&room,&job,".Git/file.png",None).is_err());
    }
}
