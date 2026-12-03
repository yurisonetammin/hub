use super::catalog::{ClientDef, Find, F_AUTO, F_LAUNCH, F_LOG, F_QUOTA, F_UNVERIFIED, F_VENDOR_OFF, HOOK};
use crate::protocol::AgentKind;

pub(super) fn explicit_clients() -> Vec<ClientDef> {
    vec![
        row("codex", AgentKind::Codex, "Codex CLI", "openai", "", HOOK | F_LAUNCH, 10, &["codex.exe"], &[], &[".codex"], &[".codex/sessions"]),
        row("codex-desktop", AgentKind::Codex, "Codex Desktop", "openai", "desktop", (HOOK & !F_AUTO) | F_LAUNCH, 11, &["ChatGPT.exe"], &["codex desktop", "chatgpt"], &[], &[]),
        row("codex-ide", AgentKind::Codex, "Codex IDE", "openai", "ide", F_QUOTA | F_UNVERIFIED, 12, &[], &[], &[], &[]),
        row("claude_code", AgentKind::ClaudeCode, "Claude Code CLI", "anthropic", "", HOOK | F_LAUNCH, 20, &["claude.exe"], &[], &[".claude"], &[".claude/projects"]),
        row("claude-desktop", AgentKind::ClaudeCode, "Claude Desktop", "anthropic", "desktop", F_QUOTA | F_LAUNCH | F_UNVERIFIED, 21, &[], &["claude"], &[], &[]),
        row("antigravity", AgentKind::Antigravity, "Antigravity Desktop", "google", "", F_LIVE_NOTIFY_QUOTA | F_VENDOR_OFF, 30, &["antigravity.exe"], &["antigravity"], &[".gemini/antigravity"], &[]),
        row("antigravity-ide", AgentKind::Antigravity, "Antigravity IDE", "google", "ide", F_LIVE_NOTIFY_QUOTA | F_VENDOR_OFF, 31, &[], &["antigravity ide"], &[".gemini/antigravity-ide"], &[]),
        row("antigravity-cli", AgentKind::Antigravity, "Antigravity CLI", "google", "cli", F_LIVE_NOTIFY_QUOTA | F_VENDOR_OFF, 32, &["agy.exe"], &[], &[".gemini/antigravity-cli"], &[]),
        row("kimi", AgentKind::Kimi, "Kimi Code CLI", "moonshot", "", HOOK | F_LAUNCH, 40, &["kimi.exe"], &[], &[".kimi-code"], &[".kimi-code"]),
        row("kimi-desktop", AgentKind::Kimi, "Kimi Code Desktop", "moonshot", "desktop", F_LAUNCH | F_UNVERIFIED | F_QUOTA, 41, &[], &["kimi code"], &[], &[]),
        row("kimi_work", AgentKind::KimiWork, "Kimi Work", "moonshot", "", F_LAUNCH | F_UNVERIFIED, 42, &[], &["kimi", "kimi work"], &[".kimi"], &[]),
        row("qwen_work", AgentKind::QwenWork, "千问办公", "alibaba", "", F_LAUNCH | F_UNVERIFIED, 51, &[], &["qwen work", "千问办公", "qwenwork"], &[".qwen-work"], &[]),
        row("qwen_desktop", AgentKind::QwenDesktop, "千问桌面版", "alibaba", "", F_LAUNCH | F_UNVERIFIED, 52, &[], &["千问", "qianwen", "通义千问"], &[], &[]),
        row("command_code", AgentKind::CommandCode, "Command Code", "commandcode", "", F_LOG | F_LAUNCH | F_UNVERIFIED, 60, &["cmdc.exe", "command-code.exe"], &["command code"], &[".command-code", ".cmdc"], &[".command-code/sessions", ".cmdc/sessions"]),
        row("prime_agent", AgentKind::PrimeAgent, "Prime Agent CLI", "prime", "", F_LOG | F_LAUNCH | F_UNVERIFIED, 61, &["prime-agent.exe"], &["prime agent"], &[".prime-agent"], &[".prime-agent/sessions"]),
        row("muse_code", AgentKind::MuseCode, "Muse Code CLI", "meta", "", F_LOG | F_LAUNCH | F_UNVERIFIED, 62, &["muse-code.exe"], &["muse code"], &[".muse"], &[".muse/logs"]),
        row("manus", AgentKind::Manus, "Manus Studio", "manus", "", F_LAUNCH | F_UNVERIFIED, 63, &["manus.exe"], &["manus"], &[".manus"], &[]),
        row("step_code", AgentKind::StepCode, "Step Code Desktop", "stepfun", "", F_LAUNCH | F_UNVERIFIED, 70, &["step-code.exe"], &["step code", "阶跃"], &[".step-code"], &[]),
        row("perplexity", AgentKind::Perplexity, "Perplexity", "perplexity", "", F_LAUNCH | F_UNVERIFIED, 71, &["perplexity.exe"], &["perplexity"], &[], &[]),
        row("gemini_desktop", AgentKind::GeminiDesktop, "Gemini Desktop", "google", "", F_LAUNCH | F_UNVERIFIED, 72, &[], &["gemini"], &[], &[]),
        row("doubao_desktop", AgentKind::DoubaoDesktop, "豆包桌面版", "bytedance", "", F_LAUNCH | F_UNVERIFIED, 73, &["doubao.exe"], &["豆包"], &[], &[]),
    ]
}

const F_LIVE_NOTIFY_QUOTA: u32 = super::catalog::F_LIVE | super::catalog::F_NOTIFY | F_QUOTA | F_LAUNCH;

fn row(
    id: &'static str,
    agent: AgentKind,
    label: &'static str,
    vendor: &'static str,
    surface: &'static str,
    flags: u32,
    rank: u16,
    exes: &'static [&'static str],
    apps: &'static [&'static str],
    dirs: &'static [&'static str],
    sessions: &'static [&'static str],
) -> ClientDef {
    ClientDef {
        id,
        agent,
        label,
        vendor,
        surface,
        flags,
        rank,
        find: Find { exes, apps, dirs, sessions },
    }
}
