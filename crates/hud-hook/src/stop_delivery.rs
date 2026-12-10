use hud_core::AgentKind;
use hud_platform_win::stop_delivery::{continuation_written, request_continuation, stop_limit, stop_output, StopEvent};
use serde_json::Value;
use std::io::Write;

pub(super) fn event(agent: AgentKind, hook: &str, session: &str, raw: &Value) -> Option<StopEvent> {
    if !matches!(hook, "Stop" | "stop" | "AfterAgent" | "agentStop") || stop_limit(agent).is_none() || session.ends_with("-default")
        || (agent == AgentKind::Cursor && raw["status"].as_str().is_some_and(|status| status != "completed"))
    {
        return None;
    }
    Some(StopEvent {
        agent,
        session: session.to_owned(),
        loop_count: raw["loop_count"].as_u64().or_else(|| raw["loopCount"].as_u64()),
        stop_hook_active: raw["stop_hook_active"].as_bool().or_else(|| raw["stopHookActive"].as_bool()),
    })
}

pub(super) async fn write_continuation(event: &StopEvent) -> bool {
    let Some(prompt) = request_continuation(event).await else { return false; };
    let Some(output) = stop_output(event.agent, &prompt.text) else { return false; };
    let written = {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{output}").and_then(|()| stdout.flush()).is_ok()
    };
    if written {
        continuation_written(event, &prompt.id).await;
    }
    true
}
