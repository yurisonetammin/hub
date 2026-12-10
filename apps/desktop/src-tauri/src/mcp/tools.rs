use super::preferences::{Preferences, Replies};
use serde_json::{json, Value};

pub fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": input_schema})
}

pub(super) fn is_messaging_tool(name: &str) -> bool {
    matches!(name, "list_sessions" | "list_models" | "send_message" | "start_session" | "list_sent_messages" | "get_replies")
}

const ALWAYS_ASKS: &str = "Unless the user chose to send as themselves, the recipient sees a first line naming you, a message id and, when your project folder is in a git repository, the commit it is at and whether files had uncommitted changes, and a last line asking it to reply with send_message and reply_to that id.";
const ASKS_WHEN_REQUIRED: &str = "Unless the user chose to send as themselves, the recipient sees a first line naming you, a message id and, when your project folder is in a git repository, the commit it is at and whether files had uncommitted changes. A message ends with a line asking it to reply with send_message and reply_to that id only when you pass require_reply true, and then it carries the first line even when the user sends as themselves. Ask for a reply only when you need the answer.";
const NEVER_ASKS: &str = "Unless the user chose to send as themselves, the recipient sees a first line naming you, a message id and, when your project folder is in a git repository, the commit it is at and whether files had uncommitted changes. It is not asked to reply: the user chose that no message asks, so its answer stays in its own session unless it sends one with send_message and reply_to that id.";
const ALWAYS_ASKS_BUT_REPLIES: &str = "Unless the user chose to send as themselves, the recipient sees a first line naming you, a message id and, when your project folder is in a git repository, the commit it is at and whether files had uncommitted changes, and a last line asking it to reply with send_message and reply_to that id. A reply (reply_to) carries no such line, so two agents do not answer each other back and forth, unless you pass require_reply true because you need an answer to it too.";

const STEER_WHEN_ASKED: [&str; 3] = [
    "Use delivery steer only when the user has explicitly asked you to put these words into that session's current turn. Never choose it on your own, even when a turn looks wrong: tell the user and let them decide. Keep a steer short and about what the user asked. Handoffs, new tasks, review requests and replies are queued; Agent HUD itself puts a reply into a waiting turn (see reply_to).",
    "A steer always carries Agent HUD's label.",
    "steer: into the recipient's turn in progress; Codex and DeepSeek Harness only, and only when the user explicitly asked for it.",
];
const STEER_ON_OWN: [&str; 3] = [
    "Use delivery steer when your words correct or change the work that session's turn is doing now: a wrong assumption, a changed requirement, or a check that failed on that work. The user lets you decide this, and a steer interrupts the turn with no one asked, so keep it to a few sentences and to that correction. Handoffs, new tasks, review requests, replies and anything that can wait for the turn to end are queued; Agent HUD itself puts a reply into a waiting turn (see reply_to).",
    "A steer always carries Agent HUD's label, and its last line tells the recipient to take it into the work at hand with no reply of its own.",
    "steer: into the recipient's turn in progress, only for a short correction of the work it is doing now; Codex and DeepSeek Harness only.",
];

pub(super) fn messaging_tools(preferences: &Preferences) -> Vec<Value> {
    let mut tools = json!({"tools": listed()});
    match preferences.replies {
        Replies::Never => describe(&mut tools, NEVER_ASKS),
        Replies::WhenNeeded => reply_choice(&mut tools),
        Replies::Always => reply_choice_for_replies(&mut tools),
    }
    if preferences.steer_on_own {
        steer_choice(&mut tools);
    }
    tools["tools"].as_array().cloned().unwrap_or_default()
}

fn listed() -> Vec<Value> {
    vec![
        tool("get_replies", "Read replies addressed to your current session when it has no native receiving route. Replies remain available for one hour and can be read again after a connection loss. Deduplicate by receipt.id and optionally filter on since (Unix milliseconds).", json!({"type":"object","properties":{"since":{"type":"integer"}},"additionalProperties":false})),
        tool("list_sessions", "List the sessions Agent HUD sees on this computer (main sessions only): id, client, title, cwd, status, model (the model it last ran, when known), reachable (true, false or null) and reason, steerable and steerReason, and me (your own session). Each row also carries program (the program path Agent HUD uses for that session's client, when found), programSource (custom, path, folder, app, store, extension, process or shortcut) and programInstalled. startFolders says where start_session can open a session: folders, withoutFolder (an empty folder starts an isolated task folder), app (whether that client's desktop app is what receives it), and program, programSource and programVersion (the program Agent HUD runs, where it came from and its version, null when unknown). passLimit is how many passes in a row are allowed before the user steps in, or null for no limit. sendsAs is user or labelled.", json!({"type":"object","properties":{},"additionalProperties":false})),
        tool("list_models", "List the models a client offers. id is what model takes, name is the picker label. aliases true means short names resolve in the client. atStart says whether start_session can name a model (false for Codex while its desktop app is installed). perMessage says whether send_message can name one (DeepSeek Harness). supportedReasoningEfforts and defaultReasoningEffort are included when the client reports them. reasoningEffortAtStart says whether start_session can set one. Leave model and reasoningEffort out unless the user asked.", json!({
            "type":"object","properties":{"client":{"type":"string","enum":["codex","claude","antigravity","deepseek"]}},"additionalProperties":false
        })),
        tool("send_message", &format!("Send one complete message into another session. By default (delivery queue) it waits and does not interrupt a turn in progress. With delivery steer it goes into a Codex or DeepSeek Harness turn in progress. {steer} A steer is refused when no turn is in progress, the recipient waits on an approval, it is a reply, or the client takes none. Returns delivered true, false, or null when the client may have taken it without confirming: then check list_sent_messages before trying again. When a message that asks for a reply gets none, Agent HUD follows up on your behalf and that follow-up does not count as a pass. {asks} Pass reply_to to answer a message you received. When that sender is a Codex or DeepSeek Harness session still in the turn that sent it, Agent HUD puts the reply into that turn; if that turn just ended, the reply is queued instead. After passLimit passes with no word from the user, further messages are refused. Only a main session sends.", steer = STEER_WHEN_ASKED[0], asks = ALWAYS_ASKS), json!({
            "type":"object","properties":{
                "to":{"type":"string","description":"Recipient session id from list_sessions. Optional only for a reply."},
                "text":{"type":"string","minLength":1,"maxLength":40000},
                "delivery":{"type":"string","enum":["queue","steer"],"description":"Default queue: a new turn once the recipient is idle. steer: into the recipient's turn in progress; Codex and DeepSeek Harness only, and only when the user explicitly asked for it."},
                "reply_to":{"type":"string","description":"An incoming Agent HUD message id."},
                "model":{"type":"string","description":"Only when the user asked for a model, and only for a client whose perMessage is true (DeepSeek Harness)."},
                "request_id":{"type":"string","description":"Stable attempt id. Reuse it after an uncertain result."}
            },"required":["text"],"additionalProperties":false
        })),
        tool("start_session", "Start a separate native session with one prompt. Use a folder from startFolders, the sender's folder by default, or an empty folder when withoutFolder is true. Where app is true the session lands in the desktop app. Counts as one pass. Returns delivered true with sessionId, or false or null with the reason. Codex Desktop ignores an explicit model and reasoningEffort: leave them out while atStart or reasoningEffortAtStart is false.", json!({
            "type":"object","properties":{
                "client":{"type":"string","enum":["codex","claude","deepseek","kimi-desktop","antigravity-cli","gemini_cli","qwen","muse_code","prime_agent"]},
                "text":{"type":"string","minLength":1,"maxLength":40000},
                "folder":{"type":"string"},
                "model":{"type":"string","description":"Only when the user asked, and only when atStart is true."},
                "reasoningEffort":{"type":"string","description":"Only when the user asked: one of supportedReasoningEfforts, and only when reasoningEffortAtStart is true."},
                "request_id":{"type":"string","description":"Stable attempt id. Reuse it after an uncertain result."}
            },"required":["client","text"],"additionalProperties":false
        })),
        tool("list_sent_messages", "List this session's recent Agent HUD deliveries, newest first: id, to, state, atMs, replyTo, depth and reason. Queued means the client accepted a prompt for later delivery. Awaiting_pickup means the sender can retrieve the reply with get_replies. Use after a send that did not return and keep the request_id when resolving uncertainty.", json!({
            "type":"object","properties":{
                "limit":{"type":"integer","minimum":1,"maximum":50,"default":20},
                "since":{"type":"integer","description":"Optional Unix timestamp in milliseconds."}
            },"additionalProperties":false
        })),
    ]
}

fn describe(tools: &mut Value, words: &str) {
    for tool in tools["tools"].as_array_mut().into_iter().flatten() {
        if tool["name"] == "send_message" {
            if let Some(description) = tool["description"].as_str() {
                tool["description"] = json!(description.replace(ALWAYS_ASKS, words));
            }
        }
    }
}

fn reply_choice(tools: &mut Value) {
    describe(tools, ASKS_WHEN_REQUIRED);
    for tool in tools["tools"].as_array_mut().into_iter().flatten() {
        let name = tool["name"].as_str().unwrap_or("");
        if name == "send_message" || name == "start_session" {
            tool["inputSchema"]["properties"]["require_reply"] = json!({"type":"boolean","description":"true when you need an answer back. The message then carries Agent HUD's label and a last line asking for a reply, even when the user sends as themselves."});
        }
    }
}

fn reply_choice_for_replies(tools: &mut Value) {
    describe(tools, ALWAYS_ASKS_BUT_REPLIES);
    for tool in tools["tools"].as_array_mut().into_iter().flatten() {
        if tool["name"] == "send_message" {
            tool["inputSchema"]["properties"]["require_reply"] = json!({"type":"boolean","description":"Only with reply_to: true when this reply itself needs an answer. A message that is not a reply asks already."});
        }
    }
}

fn steer_choice(tools: &mut Value) {
    for tool in tools["tools"].as_array_mut().into_iter().flatten() {
        if tool["name"] != "send_message" { continue; }
        let words = |text: &str| STEER_WHEN_ASKED.iter().zip(STEER_ON_OWN).fold(text.to_owned(), |text, (off, on)| text.replace(off, on));
        if let Some(description) = tool["description"].as_str() {
            tool["description"] = json!(words(description));
        }
        let delivery = &mut tool["inputSchema"]["properties"]["delivery"]["description"];
        if let Some(text) = delivery.as_str() {
            *delivery = json!(words(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_and_steer_change_the_tool_the_agent_reads() {
        let when_needed = Preferences { enabled: true, ..Preferences::default() };
        let tools = messaging_tools(&when_needed);
        let send = tools.iter().find(|tool| tool["name"] == "send_message").unwrap();
        assert!(send["description"].as_str().unwrap().contains("require_reply true"));
        assert!(send["inputSchema"]["properties"]["require_reply"].is_object());
        let mut own = when_needed.clone();
        own.steer_on_own = true;
        let steered = messaging_tools(&own);
        let send = steered.iter().find(|tool| tool["name"] == "send_message").unwrap();
        assert!(send["description"].as_str().unwrap().contains("The user lets you decide this"));
        assert!(!send["description"].as_str().unwrap().contains("Never choose it on your own"));
        let mut never = when_needed.clone();
        never.replies = Replies::Never;
        let quiet = messaging_tools(&never);
        let send = quiet.iter().find(|tool| tool["name"] == "send_message").unwrap();
        assert!(send["description"].as_str().unwrap().contains("no message asks"));
        assert!(send["inputSchema"]["properties"].get("require_reply").is_none());
    }
}
