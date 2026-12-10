//! What the recipient reads around a message, in the app's language.
use super::commit::Commit;
use hud_core::SessionView;
use super::sender::client_id;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language { Zh, En, Ja }

impl Language {
    pub(super) fn from_pref(pref: &str) -> Self {
        match pref {
            "en" => Self::En,
            "ja" => Self::Ja,
            _ => Self::Zh,
        }
    }
}

pub(super) struct Composed<'a> {
    pub language: Language,
    pub sender: &'a SessionView,
    pub to_client: &'a str,
    pub id: &'a str,
    pub reply_to: Option<&'a str>,
    pub text: &'a str,
    pub ask: bool,
    pub steer: bool,
    pub steer_on_own: bool,
    pub commit: Option<&'a Commit>,
    pub plain: bool,
}

pub(super) fn compose(message: Composed<'_>) -> String {
    if message.plain {
        return message.text.to_owned();
    }
    let title = sanitize_title(&message.sender.title);
    let title = if title.is_empty() { String::new() } else { format!(" · {title}") };
    let sender = display_name(client_id(message.sender.agent));
    let mut label = match message.reply_to {
        Some(parent) => format!("[Agent HUD · from {sender}{title} · {} · sender {} · re {parent}", message.id, message.sender.id),
        None => format!("[Agent HUD · from {sender}{title} · {} · sender {}", message.id, message.sender.id),
    };
    if message.steer && message.steer_on_own {
        label.push_str(" · ");
        label.push_str(phrase(message.language, "into your current turn"));
    }
    if let Some(commit) = message.commit {
        label.push_str(" · ");
        label.push_str(&if commit.dirty {
            fill(message.language, "at commit {{commit}}, with uncommitted changes", &[("commit", &commit.head)])
        } else {
            fill(message.language, "at commit {{commit}}", &[("commit", &commit.head)])
        });
    }
    label.push(']');
    if message.steer && message.steer_on_own {
        let tool = reply_tool(message.language, message.to_client);
        let footer = fill(
            message.language,
            "This goes into your current turn: take it into the work at hand, with no reply of its own. What it changes belongs in this turn's result. Only if it asks you something, answer with {{tool}}, reply_to: {{id}}.",
            &[("tool", &tool), ("id", message.id)],
        );
        return format!("{label}\n\n{}\n\n{footer}", message.text);
    }
    if !message.ask {
        return format!("{label}\n\n{}", message.text);
    }
    let tool = reply_tool(message.language, message.to_client);
    let footer = fill(
        message.language,
        "When you finish, reply with {{tool}}, reply_to: {{id}}, even if only to say done: your reply reaches the sender as a message.",
        &[("tool", &tool), ("id", message.id)],
    );
    format!("{label}\n\n{}\n\n{footer}", message.text)
}

pub(super) fn follow_up(language: Language, to_client: &str, id: &str, parent: &str, steer: bool) -> String {
    let tool = reply_tool(language, to_client);
    let mut label = format!("[Agent HUD · follow-up · {id} · re {parent}");
    if steer {
        label.push_str(" · ");
        label.push_str(phrase(language, "into your current turn"));
    }
    label.push(']');
    let body = if steer {
        fill(language, "The sender of {{parent}} is waiting for your reply. Go on with the work; when you finish, reply with {{tool}}, reply_to: {{parent}}, even if only to say done. Send no reply to this check itself.", &[("parent", parent), ("tool", &tool)])
    } else {
        fill(language, "Your turn on {{parent}} ended without a reply, and its sender is waiting for one. Reply now with {{tool}}, reply_to: {{parent}}: what you did, even if only that it is done, or what is left and why.", &[("parent", parent), ("tool", &tool)])
    };
    format!("{label}\n\n{body}")
}

fn reply_tool(language: Language, client: &str) -> String {
    let name = match client {
        "claude" | "deepseek" | "kimi" | "qoder" | "qoder-cn" | "qoder-work" | "workbuddy" | "codebuddy" | "zcode" => "mcp__agent-hud__send_message",
        "codex" => "mcp__agent_hud__send_message",
        _ => return phrase(language, "agent-hud's send_message tool").to_owned(),
    };
    fill(language, "agent-hud's MCP tool {{name}}", &[("name", name)])
}

fn display_name(client: &str) -> &'static str {
    match client {
        "claude" | "claude_code" => "Claude Code",
        "deepseek" => "DeepSeek Harness",
        "cursor" => "Cursor",
        "trae" | "trae-cn" | "trae_cn" => "TRAE",
        "workbuddy" => "WorkBuddy",
        "codebuddy" => "CodeBuddy",
        "codebuddy_cn" | "codebuddy-cn" => "CodeBuddy CN",
        "kimi" => "Kimi Code",
        "qoder" | "qoder-cn" | "qoder_cn" | "qoder-work" | "qoder_work" => "Qoder",
        "zcode" => "ZCode",
        "pi" => "Pi",
        "oh_my_pi" | "oh-my-pi" => "Oh My Pi",
        "opencode" => "OpenCode",
        "kilo" => "Kilo Code",
        "mimo_code" | "mimo-code" => "MiMo Code",
        "teleagent" => "TeleAgent",
        "gemini_cli" | "gemini-cli" => "Gemini CLI",
        "qwen" => "Qwen Code",
        "copilot" => "GitHub Copilot",
        "droid" => "Factory Droid",
        "devin" => "Devin",
        "goose" => "Goose",
        "command_code" | "command-code" => "Command Code",
        "prime_agent" | "prime-agent" => "Prime Agent",
        "muse_code" | "muse-code" => "Muse Code",
        "step_code" | "step-code" => "Step Code",
        "hermes" => "Hermes",
        "grok_cli" | "grok-cli" => "Grok CLI",
        "openclaw" => "OpenClaw",
        "minimax_code" | "minimax-code" => "MiniMax Code",
        "cline" => "Cline",
        "roo_code" | "roo-code" => "Roo Code",
        "antigravity" => "Antigravity",
        _ => "Codex",
    }
}

fn sanitize_title(title: &str) -> String {
    title.chars().map(|c| match c {
        '\n' | '\r' => ' ',
        ']' => ')',
        '[' => '(',
        c => c,
    }).take(60).collect::<String>().trim().to_owned()
}

fn phrase(language: Language, english: &str) -> &'static str {
    match (language, english) {
        (Language::Zh, "into your current turn") => "进入你当前这一轮",
        (Language::Ja, "into your current turn") => "いまのターンへ",
        (_, "into your current turn") => "into your current turn",
        (Language::Zh, "agent-hud's send_message tool") => "agent-hud 的 send_message 工具",
        (Language::Ja, "agent-hud's send_message tool") => "agent-hud の send_message ツール",
        _ => "agent-hud's send_message tool",
    }
}

fn fill(language: Language, english: &str, pairs: &[(&str, &str)]) -> String {
    let template = match (language, english) {
        (Language::Zh, "at commit {{commit}}, with uncommitted changes") => "位于提交 {{commit}}，有未提交的改动",
        (Language::Ja, "at commit {{commit}}, with uncommitted changes") => "コミット {{commit}}、未コミットの変更あり",
        (Language::Zh, "at commit {{commit}}") => "位于提交 {{commit}}",
        (Language::Ja, "at commit {{commit}}") => "コミット {{commit}}",
        (Language::Zh, "agent-hud's MCP tool {{name}}") => "agent-hud 的 MCP 工具 {{name}}",
        (Language::Ja, "agent-hud's MCP tool {{name}}") => "agent-hud の MCP ツール {{name}}",
        (Language::Zh, "When you finish, reply with {{tool}}, reply_to: {{id}}, even if only to say done: your reply reaches the sender as a message.") =>
            "做完后用 {{tool}} 回复，reply_to: {{id}}，只说一句“完成”也行；回复会作为一条消息送到发件方。",
        (Language::Ja, "When you finish, reply with {{tool}}, reply_to: {{id}}, even if only to say done: your reply reaches the sender as a message.") =>
            "終わったら {{tool}} で返信してください。reply_to: {{id}}。完了とだけでも構いません。返信はメッセージとして送信元に届きます。",
        (Language::Zh, "This goes into your current turn: take it into the work at hand, with no reply of its own. What it changes belongs in this turn's result. Only if it asks you something, answer with {{tool}}, reply_to: {{id}}.") =>
            "这会进入你当前这一轮：把它纳入手头的工作，它本身不需要回复。它改变的内容写进这一轮的结果。只有它向你提问时，才用 {{tool}} 回答，reply_to: {{id}}。",
        (Language::Ja, "This goes into your current turn: take it into the work at hand, with no reply of its own. What it changes belongs in this turn's result. Only if it asks you something, answer with {{tool}}, reply_to: {{id}}.") =>
            "これは今のターンに入ります。手元の作業に取り込み、この文言自体への返信は不要です。変更点はこのターンの結果に含めてください。質問されているときだけ {{tool}} で答え、reply_to: {{id}}。",
        (Language::Zh, "The sender of {{parent}} is waiting for your reply. Go on with the work; when you finish, reply with {{tool}}, reply_to: {{parent}}, even if only to say done. Send no reply to this check itself.") =>
            "{{parent}} 的发送方还在等你的回复。继续手头的工作；做完后用 {{tool}} 回复，reply_to: {{parent}}，只说一句完成也行。不要回复这次检查本身。",
        (Language::Ja, "The sender of {{parent}} is waiting for your reply. Go on with the work; when you finish, reply with {{tool}}, reply_to: {{parent}}, even if only to say done. Send no reply to this check itself.") =>
            "{{parent}} の送信元が返信を待っています。作業を続け、終わったら {{tool}} で reply_to: {{parent}} と返信してください。完了だけでも構いません。この確認自体には返信しないでください。",
        (Language::Zh, "Your turn on {{parent}} ended without a reply, and its sender is waiting for one. Reply now with {{tool}}, reply_to: {{parent}}: what you did, even if only that it is done, or what is left and why.") =>
            "你在 {{parent}} 上的这一轮结束了，但还没有回复，发送方还在等。现在用 {{tool}} 回复，reply_to: {{parent}}：说明你做了什么，哪怕只说已完成，或还剩什么以及原因。",
        (Language::Ja, "Your turn on {{parent}} ended without a reply, and its sender is waiting for one. Reply now with {{tool}}, reply_to: {{parent}}: what you did, even if only that it is done, or what is left and why.") =>
            "{{parent}} のターンは返信がないまま終わり、送信元が待っています。今 {{tool}} で reply_to: {{parent}} と返信してください。何をしたか、完了しただけでも、残っていることとその理由でも構いません。",
        _ => english,
    };
    let mut text = template.to_owned();
    for (key, value) in pairs {
        text = text.replace(&format!("{{{{{key}}}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use hud_core::{AgentKind, SessionSource, SessionStatus};

    fn sender() -> SessionView {
        SessionView::new_base(
            "sender".into(), AgentKind::Codex, "Fix the login".into(), None, None,
            SessionStatus::Idle, String::new(), SessionSource::Hook, 0,
        )
    }

    #[test]
    fn codex_and_claude_name_their_own_tool_and_as_user_stays_plain() {
        let sender = sender();
        let labelled = compose(Composed {
            language: Language::En, sender: &sender, to_client: "codex", id: "m-1", reply_to: Some("m-0"),
            text: "Done", ask: true, steer: false, steer_on_own: false, commit: None, plain: false,
        });
        assert!(labelled.contains("mcp__agent_hud__send_message"), "{labelled}");
        assert!(labelled.contains("· re m-0"), "{labelled}");
        assert!(labelled.contains("even if only to say done"), "{labelled}");
        let claude = compose(Composed {
            language: Language::Zh, sender: &sender, to_client: "claude", id: "m-1", reply_to: None,
            text: "看一下", ask: true, steer: true, steer_on_own: true,
            commit: Some(&Commit { head: "882cfc85".into(), dirty: true }), plain: false,
        });
        assert!(claude.contains("mcp__agent-hud__send_message"), "{claude}");
        assert!(claude.contains("882cfc85"), "{claude}");
        assert!(claude.contains("进入你当前这一轮"), "{claude}");
        assert!(!claude.contains("只说一句“完成”也行"));
        assert_eq!(compose(Composed {
            language: Language::En, sender: &sender, to_client: "codex", id: "m-1", reply_to: None,
            text: "plain", ask: false, steer: false, steer_on_own: false, commit: None, plain: true,
        }), "plain");
    }
}
