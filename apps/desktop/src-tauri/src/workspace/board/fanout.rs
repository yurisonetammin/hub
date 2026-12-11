use std::{collections::HashSet, path::Path};

use rusqlite::{params, TransactionBehavior};
use serde_json::{json, Value};

use crate::workspace::{
    git::{self, git, Worktree},
    managed::Service,
    store::{error, id, time, values},
    terminal, Store,
};

pub(super) fn start(store: &Store, room: &str, prompt: &str, members: &[String]) -> Result<Value, String> {
    if !(2..=8).contains(&members.len()) || members.iter().collect::<HashSet<_>>().len() != members.len() {
        return Err("Choose two to eight distinct managed members.".into());
    }
    let checkout = store.root(room)?;
    let root = Path::new(&checkout);
    let branch = git(root, &["symbolic-ref", "--short", "HEAD"])?;
    let base = git(root, &["rev-parse", "HEAD"])?;
    if !git(root, &["status", "--porcelain"])?.trim().is_empty() {
        return Err("Commit or stash changes in the target checkout before starting a competition.".into());
    }
    let group = id();
    let mut db = store.connect()?;
    let mut trees = Vec::new();
    let result = (|| {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        tx.execute("INSERT INTO fanout_group(id,room,prompt,created_at,base_ref,target_branch) VALUES(?1,?2,?3,?4,?5,?6)",
            params![group,room,prompt,time(),base.trim(),branch.trim()]).map_err(error)?;
        let mut items = Vec::new();
        for member in members {
            let (name, source): (String, String) = tx
                .query_row(
                    "SELECT b.name,c.id FROM bot b JOIN managed_chat c
                ON b.session='managed:' || c.id WHERE b.room=?1 AND b.id=?2 AND b.archived=0",
                    [room, member],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(error)?;
            trees.push(git::create_at(root, &store.0, base.trim())?);
            let tree = trees.last().ok_or("Missing candidate worktree.")?;
            let path = tree.path.to_str().ok_or("Invalid candidate path.")?;
            let chat = id();
            let bot = id();
            let task = id();
            let name = format!("{name} · {}", &group[..8]);
            tx.execute("INSERT INTO managed_chat(id,room,name,cwd,engine,model,reasoning_effort,sandbox_mode,approval_policy,system_prompt)
                SELECT ?1,room,?2,?3,engine,model,reasoning_effort,sandbox_mode,approval_policy,system_prompt FROM managed_chat WHERE id=?4",
                params![chat,name,path,source]).map_err(error)?;
            let session = format!("managed:{chat}");
            tx.execute("INSERT INTO bot(id,room,session,name,role_id) SELECT ?1,room,?2,?3,role_id FROM bot WHERE id=?4",
                params![bot,session,name,member]).map_err(error)?;
            let text = format!("{prompt}\n\nWork only in this candidate checkout: {path}\nCommit your solution to its branch. Include the commands and test results in your summary.");
            tx.execute(
                "INSERT INTO task(id,room,bot,session,prompt,status,at) VALUES(?1,?2,?3,?4,?5,'queued',?6)",
                params![task, room, bot, session, text, time()],
            )
            .map_err(error)?;
            tx.execute(
                "INSERT INTO fanout_item(group_id,task_id,worktree_path,branch) VALUES(?1,?2,?3,?4)",
                params![group, task, path, tree.branch],
            )
            .map_err(error)?;
            items.push(json!({"task":task,"worktree":path}));
        }
        tx.commit().map_err(error)?;
        Ok(json!({"group":group,"items":items}))
    })();
    if result.is_err() {
        for tree in &trees {
            rollback_tree(root, tree);
        }
    } else {
        store.touch_room(room);
        store.poke();
    }
    result
}

fn rollback_tree(root: &Path, tree: &Worktree) {
    if git(root, &["worktree", "remove", "--", &tree.path.to_string_lossy()]).is_ok() {
        if let Some(branch) = &tree.branch {
            let _ = git(root, &["branch", "-D", "--", branch]);
        }
    }
}

pub(super) fn compare(store: &Store, room: &str) -> Result<Value, String> {
    let db = store.connect()?;
    let root = store.root(room)?;
    let mut groups = values(
        &db,
        "SELECT json_object('id',id,'prompt',prompt,'winner',winner_task,'base',base_ref,
        'branch',target_branch) FROM fanout_group WHERE room=?1 ORDER BY created_at DESC LIMIT 20",
        [room],
    )?;
    for group in &mut groups {
        let mut rows = candidates(&db, room, group["id"].as_str().unwrap_or(""))?;
        for row in &mut rows {
            let (Some(path), Some(base)) = (row["worktree"].as_str(), group["base"].as_str()) else {
                continue;
            };
            if git::contains(path, &root) {
                let checkout = Path::new(path);
                let stat = git(checkout, &["diff", "--stat", base, "--"]).unwrap_or_default();
                let diff = git(checkout, &["diff", "--no-ext-diff", base, "--"]).unwrap_or_default();
                row["stat"] = json!(stat);
                row["diff"] = json!(crate::workspace::memory::truncate_utf8(&diff, 16000));
            }
        }
        group["items"] = json!(rows);
    }
    Ok(json!({"room":room,"groups":groups}))
}

fn candidates(db: &rusqlite::Connection, room: &str, group: &str) -> Result<Vec<Value>, String> {
    values(db, "SELECT json_object('id',t.id,'name',b.name,'bot',b.id,'session',b.session,'status',t.status,
        'summary',COALESCE(t.result,t.detail),'worktree',i.worktree_path,'cost',t.cost_usd,'tokens',
        CASE WHEN t.tokens_in IS NULL AND t.tokens_out IS NULL THEN NULL ELSE COALESCE(t.tokens_in,0)+COALESCE(t.tokens_out,0) END,
        'active',EXISTS(SELECT 1 FROM managed_chat c WHERE t.session='managed:' || c.id AND c.status IN ('running','approval','stopping')))
        FROM fanout_item i JOIN fanout_group g ON g.id=i.group_id JOIN task t ON t.id=i.task_id JOIN bot b ON b.id=t.bot
        WHERE g.room=?1 AND g.id=?2 ORDER BY t.rowid", [room,group])
}

fn finished(rows: &[Value]) -> bool {
    !rows.is_empty()
        && rows.iter().all(|row| {
            row["active"] == 0
                && matches!(
                    row["status"].as_str(),
                    Some("completed" | "failed" | "cancelled" | "closed")
                )
        })
}

pub(super) fn adopt(store: &Store, room: &str, group: &str, task: &str) -> Result<Value, String> {
    let root_path = store.root(room)?;
    let root = Path::new(&root_path);
    let mut db = store.connect()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let (target, base, winner): (String, String, Option<String>) = tx
        .query_row(
            "SELECT target_branch,base_ref,winner_task FROM fanout_group WHERE room=?1 AND id=?2",
            [room, group],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(error)?;
    if winner.as_deref() == Some(task) {
        return Ok(json!(true));
    }
    let rows = candidates(&tx, room, group)?;
    if winner.is_some() || !finished(&rows) {
        return Err("Wait for all candidates before adopting a solution.".into());
    }
    let path = rows
        .iter()
        .find(|row| row["id"] == task && row["status"] == "completed")
        .and_then(|row| row["worktree"].as_str())
        .ok_or("Choose a completed candidate.")?;
    if !git::contains(path, &root_path) {
        return Err("The candidate checkout is unavailable.".into());
    }
    let candidate = Path::new(path);
    if !git(candidate, &["status", "--porcelain"])?.trim().is_empty()
        || !git(root, &["status", "--porcelain"])?.trim().is_empty()
        || git(root, &["symbolic-ref", "--short", "HEAD"])?.trim() != target
    {
        return Err("Both checkouts must be clean and the target branch checked out.".into());
    }
    let commit = git(candidate, &["rev-parse", "HEAD"])?;
    git(root, &["merge-base", "--is-ancestor", &base, commit.trim()])?;
    if let Err(detail) = git(
        root,
        &[
            "-c",
            "core.hooksPath=NUL",
            "merge",
            "--no-edit",
            "--",
            commit.trim(),
        ],
    ) {
        if git(root, &["rev-parse", "--verify", "MERGE_HEAD"]).is_ok() {
            return match git(root, &["merge", "--abort"]) {
                Ok(_) => Err(detail),
                Err(abort) => Err(format!("{detail}\n{abort}")),
            };
        }
        return Err(detail);
    }
    tx.execute(
        "UPDATE fanout_group SET winner_task=?2 WHERE id=?1",
        [group, task],
    )
    .map_err(error)?;
    tx.commit().map_err(error)?;
    store.touch_room(room);
    Ok(json!(true))
}

pub(super) fn cleanup(store: &Store, service: &Service, room: &str, group: &str) -> Result<Value, String> {
    let db = store.connect()?;
    let winner: String = db
        .query_row(
            "SELECT winner_task FROM fanout_group WHERE room=?1 AND id=?2 AND winner_task IS NOT NULL",
            [room, group],
            |row| row.get(0),
        )
        .map_err(error)?;
    let rows = candidates(&db, room, group)?;
    if !finished(&rows) {
        return Err("Wait for all candidate sessions to end.".into());
    }
    let root = store.root(room)?;
    for row in rows.iter().filter(|row| row["id"] != winner) {
        let (Some(path), Some(task), Some(bot)) =
            (row["worktree"].as_str(), row["id"].as_str(), row["bot"].as_str())
        else {
            continue;
        };
        if Path::new(path).exists() {
            if !git::contains(path, &root) {
                return Err("The candidate checkout moved outside the repository.".into());
            }
            if let Some(chat) = row["session"]
                .as_str()
                .and_then(|session| session.strip_prefix("managed:"))
            {
                service.evict(chat);
            }
            terminal::close_under(path);
            git(Path::new(&root), &["worktree", "remove", "--", path])?;
        }
        db.execute(
            "UPDATE fanout_item SET worktree_path=NULL WHERE group_id=?1 AND task_id=?2",
            [group, task],
        )
        .map_err(error)?;
        db.execute("UPDATE bot SET archived=1 WHERE id=?1", [bot])
            .map_err(error)?;
    }
    store.touch_room(room);
    Ok(json!(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    #[test]
    fn candidates_have_distinct_checkouts_and_adoption_merges_only_the_winner() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("repo");
        fs::create_dir(&root).unwrap();
        git(&root,&["init","-b","main"]).unwrap();
        git(&root,&["-c","user.name=Test","-c","user.email=test@example.test","commit","--allow-empty","-m","Base"]).unwrap();
        let store = Store::initialize(dir.path().join("workspace.sqlite")).unwrap();
        let room = store.open_project(&root,"Main").unwrap();
        for name in ["First","Second"] {
            store.create_chat(&room,name,root.to_str().unwrap(),"codex").unwrap();
        }
        let members = store.snapshot(Some(&room)).unwrap()["members"].as_array().unwrap()
            .iter().map(|member| member["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let result = start(&store,&room,"Implement",&members).unwrap();
        let group = result["group"].as_str().unwrap();
        let mut assets = Vec::new();
        for name in ["winner.txt","other.txt"] {
            let task = store.claim().unwrap().unwrap();
            let chat = store.chat(task.session.strip_prefix("managed:").unwrap()).unwrap();
            let tree = Path::new(&chat.cwd);
            fs::write(tree.join(name),"solution").unwrap();
            git(tree,&["add",name]).unwrap();
            git(tree,&["-c","user.name=Test","-c","user.email=test@example.test","commit","-m","Solution"]).unwrap();
            store.report(&task.id,&task.session,"completed","Tests passed.").unwrap();
            assets.push((task.id,chat.cwd));
        }
        assert_ne!(assets[0].1,assets[1].1);
        let comparison = compare(&store,&room).unwrap();
        assert!(comparison["groups"][0]["items"][0]["diff"].as_str().unwrap().contains("winner.txt"));
        adopt(&store,&room,group,&assets[0].0).unwrap();
        assert!(root.join("winner.txt").is_file());
        assert!(!root.join("other.txt").exists());
        cleanup(&store,&Service::default(),&room,group).unwrap();
        assert!(!Path::new(&assets[1].1).exists());
        assert!(Path::new(&assets[0].1).is_dir());
    }
}
