use super::requests::{Dismissed, Requests};
use super::thread_state::{completed_reply, ThreadState};
use super::{
    build_discovery_decline, connect_same_user_pipe, read_frame, write_frame, CODEX_DESKTOP_PIPE,
};
use hud_core::HudStateManager;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io;
use std::time::{Duration, Instant};
use tokio::io::{AsyncWrite, ReadHalf};
use tokio::net::windows::named_pipe::NamedPipeClient;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

const RPC_LIMIT: Duration = Duration::from_secs(5);
const REDISCOVER_AFTER: Duration = Duration::from_secs(30);

pub fn start_codex_desktop_ipc(manager: HudStateManager) {
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(1);
        let mut dismissed = Dismissed::default();
        loop {
            let started = Instant::now();
            if let Ok((pipe, server_pid)) = connect_same_user_pipe(CODEX_DESKTOP_PIPE).await {
                let _ = run_session(pipe, server_pid, &manager, &mut dismissed).await;
            }
            backoff = if started.elapsed() > Duration::from_secs(30) {
                Duration::from_secs(1)
            } else {
                (backoff * 2).min(Duration::from_secs(15))
            };
            tokio::time::sleep(backoff).await;
        }
    });
}

struct Followed {
    owner: String,
    state: Option<ThreadState>,
    observed_turn: Option<String>,
}

#[derive(Default)]
struct Discovery {
    followed: HashMap<String, Followed>,
    searches: HashMap<String, (String, Instant)>,
    next_search: HashMap<String, Instant>,
}

async fn run_session(
    mut pipe: NamedPipeClient,
    server_pid: u32,
    manager: &HudStateManager,
    dismissed: &mut Dismissed,
) -> io::Result<()> {
    let init_id = Uuid::new_v4().to_string();
    send(
        &mut pipe,
        &json!({
            "type":"request", "requestId":init_id, "sourceClientId":"initializing-client",
            "version":0, "method":"initialize", "timeoutMs":5000,
            "params":{"clientType":"agent-hud"}
        }),
    )
    .await?;
    let client = tokio::time::timeout(RPC_LIMIT, initialize(&mut pipe, &init_id))
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    let (reader, mut writer) = tokio::io::split(pipe);
    let (frame_tx, mut frame_rx) = mpsc::channel(8);
    let mut reader_task = JoinSet::new();
    reader_task.spawn(receive_into(reader, frame_tx));

    let (decision_tx, mut decision_rx) = mpsc::channel(32);
    let mut requests = Requests::new(manager, dismissed, decision_tx);
    let mut discovery = Discovery::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {
                requests.expire();
                let wanted = manager.codex_thread_ids();
                discovery.search_threads(&mut writer, &client, &wanted, &mut requests).await?;
            }
            Some(decision) = decision_rx.recv() => {
                if let Some(id) = requests.prepare_reply(decision) {
                    send(&mut writer, requests.frame(&id)).await?;
                }
            }
            incoming = frame_rx.recv() => {
                let message = incoming.ok_or(io::ErrorKind::UnexpectedEof)??;
                if let Some(decline) = build_discovery_decline(&message) {
                    send(&mut writer, &decline).await?;
                    continue;
                }
                match message["type"].as_str() {
                    Some("response") => {
                        if let Some(id) = message["requestId"].as_str() {
                            if !requests.receive(id, &message) {
                                discovery.discovered(&mut writer, &client, id, &message, &mut requests).await?;
                            }
                        }
                    }
                    Some("broadcast") => {
                        discovery.update(&mut writer, &client, &message, &mut requests, server_pid).await?;
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn initialize(pipe: &mut NamedPipeClient, id: &str) -> io::Result<String> {
    loop {
        let message = read_frame(pipe).await?;
        if let Some(decline) = build_discovery_decline(&message) {
            send(pipe, &decline).await?;
        } else if message["type"] == "response" && message["requestId"] == id {
            return message["result"]["clientId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| io::ErrorKind::InvalidData.into());
        }
    }
}

async fn receive_into(
    mut reader: ReadHalf<NamedPipeClient>,
    sender: mpsc::Sender<io::Result<Value>>,
) {
    loop {
        let frame = read_frame(&mut reader).await;
        let ended = frame.is_err();
        if sender.send(frame).await.is_err() || ended {
            break;
        }
    }
}

async fn send(writer: &mut (impl AsyncWrite + Unpin), value: &Value) -> io::Result<()> {
    tokio::time::timeout(RPC_LIMIT, write_frame(writer, value))
        .await
        .map_err(|_| io::ErrorKind::TimedOut)?
}

async fn follow(
    writer: &mut (impl AsyncWrite + Unpin),
    client: &str,
    thread: &str,
    owner: &str,
    following: bool,
) -> io::Result<()> {
    send(
        writer,
        &json!({
            "type":"broadcast","method":"thread-stream-following-changed",
            "version":1,"sourceClientId":client,"targetClientIds":[owner],
            "params":{"hostId":"local","conversationId":thread,"following":following}
        }),
    )
    .await
}

impl Discovery {
    async fn search_threads(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        client: &str,
        wanted: &[String],
        requests: &mut Requests<'_>,
    ) -> io::Result<()> {
        let now = Instant::now();
        let wanted_set = wanted.iter().collect::<HashSet<_>>();
        self.searches.retain(|_, (thread, sent)| {
            wanted_set.contains(thread) && now.duration_since(*sent) < RPC_LIMIT
        });
        self.next_search
            .retain(|thread, _| wanted_set.contains(thread));
        let expired = self
            .followed
            .keys()
            .filter(|thread| !wanted_set.contains(thread))
            .cloned()
            .collect::<Vec<_>>();
        for thread in expired {
            if let Some(old) = self.followed.remove(&thread) {
                requests.withdraw_thread(&thread);
                follow(writer, client, &thread, &old.owner, false).await?;
            }
        }
        for thread in wanted {
            if self.next_search.get(thread).is_some_and(|time| now < *time) {
                continue;
            }
            let id = Uuid::new_v4().to_string();
            self.next_search
                .insert(thread.clone(), now + REDISCOVER_AFTER);
            self.searches.insert(id.clone(), (thread.clone(), now));
            send(
                writer,
                &json!({
                    "type":"request", "requestId":id, "sourceClientId":client, "version":1,
                    "method":"thread-owner-discovery", "timeoutMs":5000,
                    "params":{"hostId":"local","conversationId":thread}
                }),
            )
            .await?;
        }
        Ok(())
    }

    async fn discovered(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        client: &str,
        request: &str,
        message: &Value,
        requests: &mut Requests<'_>,
    ) -> io::Result<()> {
        let Some((thread, _)) = self.searches.remove(request) else {
            return Ok(());
        };
        let owner = message["handledByClientId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .filter(|_| message["resultType"] == "success");
        if let Some(previous) = self.followed.get(&thread) {
            if owner == Some(&previous.owner) {
                if previous.state.is_none() {
                    follow(writer, client, &thread, &previous.owner, true).await?;
                }
                return Ok(());
            }
            if owner.is_none() && message["error"] != "no-client-found" {
                return Ok(());
            }
            requests.withdraw_thread(&thread);
            follow(writer, client, &thread, &previous.owner, false).await?;
            self.followed.remove(&thread);
        }
        if let Some(owner) = owner {
            follow(writer, client, &thread, owner, true).await?;
            self.followed.insert(
                thread,
                Followed {
                    owner: owner.to_owned(),
                    state: None,
                    observed_turn: None,
                },
            );
        }
        Ok(())
    }

    async fn update(
        &mut self,
        writer: &mut (impl AsyncWrite + Unpin),
        client: &str,
        message: &Value,
        requests: &mut Requests<'_>,
        server_pid: u32,
    ) -> io::Result<()> {
        let params = &message["params"];
        if message["method"] != "thread-stream-state-changed"
            || params["hostId"] != "local"
            || !matches!(message["version"].as_i64(), Some(11 | 13))
        {
            return Ok(());
        }
        let Some(thread) = params["conversationId"].as_str() else {
            return Ok(());
        };
        let Some(entry) = self
            .followed
            .get_mut(thread)
            .filter(|entry| message["sourceClientId"] == entry.owner)
        else {
            return Ok(());
        };
        let had_state = entry.state.is_some();
        entry.state = ThreadState::update(entry.state.take(), &params["change"]);
        if let Some(state) = &entry.state {
            requests.reconcile(thread, &entry.owner, &state.value, client, server_pid);
            if let Some(preview) = completed_reply(&state.value, &mut entry.observed_turn) {
                requests.publish_completion(
                    thread,
                    state.value["cwd"].as_str(),
                    server_pid,
                    preview,
                );
            }
        } else {
            requests.withdraw_thread(thread);
            if had_state {
                follow(writer, client, thread, &entry.owner, true).await?;
            }
        }
        Ok(())
    }
}
