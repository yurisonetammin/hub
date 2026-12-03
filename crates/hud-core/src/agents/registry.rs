use crate::protocol::AgentKind;

#[derive(Debug, Clone, Copy)]
pub struct AgentDescriptor {
    pub kind: AgentKind,
    pub id: &'static str,
    pub aliases: &'static [&'static str],
    pub label: &'static str,
    pub family: &'static str,
    pub process_names: &'static [&'static str],
    pub title_keywords: &'static [&'static str],
    pub terminal_hosted: bool,
    pub data_dirs: &'static [&'static str],
    pub hook_supported: bool,
    pub default_model: &'static str,
}

macro_rules! desc {
    ($kind:ident, $id:expr, $aliases:expr, $label:expr, $family:expr, $procs:expr, $titles:expr, $term:expr, $dirs:expr, $hook:expr, $model:expr) => {
        AgentDescriptor {
            kind: AgentKind::$kind,
            id: $id,
            aliases: $aliases,
            label: $label,
            family: $family,
            process_names: $procs,
            title_keywords: $titles,
            terminal_hosted: $term,
            data_dirs: $dirs,
            hook_supported: $hook,
            default_model: $model,
        }
    };
}

pub static ALL_KINDS: [AgentKind; 48] = [
    AgentKind::Codex,
    AgentKind::Antigravity,
    AgentKind::WorkBuddy,
    AgentKind::ClaudeCode,
    AgentKind::Cursor,
    AgentKind::GeminiCli,
    AgentKind::OpenCode,
    AgentKind::CodeBuddy,
    AgentKind::CodeBuddyCn,
    AgentKind::DeepSeek,
    AgentKind::GrokCli,
    AgentKind::GrokBot,
    AgentKind::Copilot,
    AgentKind::OpenClaw,
    AgentKind::Hermes,
    AgentKind::ZCode,
    AgentKind::Qwen,
    AgentKind::Kimi,
    AgentKind::Pi,
    AgentKind::OhMyPi,
    AgentKind::Qoder,
    AgentKind::QoderCn,
    AgentKind::QoderWork,
    AgentKind::Trae,
    AgentKind::TraeCn,
    AgentKind::Devin,
    AgentKind::Glm,
    AgentKind::MiniMax,
    AgentKind::MiniMaxCode,
    AgentKind::Ark,
    AgentKind::Kilo,
    AgentKind::MimoCode,
    AgentKind::TeleAgent,
    AgentKind::Droid,
    AgentKind::Cline,
    AgentKind::RooCode,
    AgentKind::Goose,
    AgentKind::KimiWork,
    AgentKind::QwenWork,
    AgentKind::CommandCode,
    AgentKind::PrimeAgent,
    AgentKind::MuseCode,
    AgentKind::Manus,
    AgentKind::StepCode,
    AgentKind::Perplexity,
    AgentKind::GeminiDesktop,
    AgentKind::QwenDesktop,
    AgentKind::DoubaoDesktop,
];

pub static DESCRIPTORS: [AgentDescriptor; 48] = [
    desc!(Codex, "codex", &["openai-codex"], "Codex", "openai", &["codex.exe", "chatgpt.exe"], &["codex"], true, &[".codex"], true, "gpt-5-codex"),
    desc!(Antigravity, "antigravity", &["agy"], "Antigravity", "google", &["antigravity.exe", "agy.exe"], &["antigravity"], false, &[".gemini/antigravity"], true, "gemini-2.5-pro"),
    desc!(WorkBuddy, "workbuddy", &["work-buddy"], "WorkBuddy", "tencent", &["workbuddy.exe"], &["workbuddy"], false, &[".workbuddy", "WorkBuddy"], true, "hunyuan-coder"),
    desc!(ClaudeCode, "claude_code", &["claude", "claude-code", "claudecode"], "Claude Code", "anthropic", &["claude.exe"], &["claude"], true, &[".claude"], true, "claude-sonnet-4"),
    desc!(Cursor, "cursor", &[], "Cursor", "cursor", &["cursor.exe"], &["cursor"], false, &[".cursor"], true, "claude-sonnet-4"),
    desc!(GeminiCli, "gemini_cli", &["gemini", "gemini-cli", "geminicli"], "Gemini CLI", "google", &["gemini.exe"], &["gemini"], true, &[".gemini"], true, "gemini-2.5-flash"),
    desc!(OpenCode, "opencode", &["open-code", "open_code"], "OpenCode", "opencode", &["opencode.exe"], &["opencode"], true, &[".local/share/opencode", ".config/opencode"], true, "deepseek-v3"),
    desc!(CodeBuddy, "codebuddy", &["code-buddy"], "CodeBuddy", "tencent", &["codebuddy.exe"], &["codebuddy"], false, &[".codebuddy"], true, "hunyuan-coder"),
    desc!(CodeBuddyCn, "codebuddy_cn", &["codebuddy-cn", "codebuddycn"], "CodeBuddy CN", "tencent", &["codebuddycn.exe", "codebuddy-cn.exe"], &["codebuddy cn"], false, &[".codebuddy-cn"], false, "hunyuan-coder"),
    desc!(DeepSeek, "deepseek", &["deep-seek"], "DeepSeek", "deepseek", &["deepseek.exe"], &["deepseek"], true, &[".deepseek"], false, "deepseek-reasoner"),
    desc!(GrokCli, "grok_cli", &["grok-cli", "grokcli", "grok"], "Grok CLI", "xai", &["grok.exe"], &["grok"], true, &[".grok"], false, "grok-3"),
    desc!(GrokBot, "grok_bot", &["grok-bot", "grokbot"], "Grok Bot", "xai", &["grok-bot.exe"], &["grok bot"], false, &[".grok"], false, "grok-3"),
    desc!(Copilot, "copilot", &["github-copilot", "github_copilot"], "GitHub Copilot", "github", &["copilot.exe"], &["copilot"], true, &[".copilot"], true, "gpt-5"),
    desc!(OpenClaw, "openclaw", &["open-claw"], "OpenClaw", "openclaw", &["openclaw.exe"], &["openclaw"], true, &[".openclaw"], false, "claude-sonnet-4"),
    desc!(Hermes, "hermes", &[], "Hermes", "nous", &["hermes.exe"], &["hermes"], true, &[".hermes"], true, "hermes-4-405b"),
    desc!(ZCode, "zcode", &["z-code"], "ZCode", "zhipu", &["zcode.exe"], &["zcode"], true, &[".zcode"], true, "glm-4.5"),
    desc!(Qwen, "qwen", &["qwen-code", "qwen_code"], "Qwen Code", "alibaba", &["qwen.exe"], &["qwen"], true, &[".qwen"], true, "qwen3-coder"),
    desc!(Kimi, "kimi", &["kimi-code", "kimi_code"], "Kimi", "moonshot", &["kimi.exe"], &["kimi"], true, &[".kimi-code", ".kimi"], true, "kimi-k2"),
    desc!(Pi, "pi", &[], "Pi", "pi", &["pi.exe"], &["pi"], true, &[".pi"], false, "claude-sonnet-4"),
    desc!(OhMyPi, "oh_my_pi", &["omp", "oh-my-pi", "ohmypi"], "Oh My Pi", "pi", &["omp.exe"], &["oh my pi"], true, &[".omp"], false, "claude-sonnet-4"),
    desc!(Qoder, "qoder", &[], "Qoder", "alibaba", &["qoder.exe", "qodercli.exe"], &["qoder"], false, &[".qoder"], true, "qwen3-coder"),
    desc!(QoderCn, "qoder_cn", &["qoder-cn", "qodercn"], "Qoder CN", "alibaba", &["qodercn.exe", "qoder-cn.exe"], &["qoder cn"], false, &[".qoder-cn"], true, "qwen3-coder"),
    desc!(QoderWork, "qoder_work", &["qoder-work", "qoderwork"], "QoderWork", "alibaba", &["qoderwork.exe"], &["qoderwork"], false, &[".qoderwork"], true, "qwen3-coder"),
    desc!(Trae, "trae", &[], "TRAE", "bytedance", &["trae.exe"], &["trae"], false, &[".trae"], true, "doubao-seed"),
    desc!(TraeCn, "trae_cn", &["trae-cn", "traecn"], "TRAE CN", "bytedance", &["trae cn.exe", "trae-cn.exe", "traecn.exe"], &["trae cn"], false, &[".trae-cn"], true, "doubao-seed"),
    desc!(Devin, "devin", &[], "Devin", "cognition", &["devin.exe"], &["devin"], true, &[".config/devin", ".devin"], true, "claude-sonnet-4"),
    desc!(Glm, "glm", &["zhipu"], "GLM", "zhipu", &[], &["glm"], true, &[".glm"], false, "glm-4.5"),
    desc!(MiniMax, "minimax", &[], "MiniMax", "minimax", &[], &["minimax"], true, &[".minimax"], false, "minimax-m2"),
    desc!(MiniMaxCode, "minimax_code", &["minimax-code", "minimaxcode"], "MiniMax Code", "minimax", &["minimax-code.exe"], &["minimax code"], true, &[".minimax-code"], false, "minimax-m2"),
    desc!(Ark, "ark", &["volcengine-ark", "doubao"], "Volcengine Ark", "bytedance", &[], &["ark", "doubao"], true, &[".ark"], false, "doubao-seed"),
    desc!(Kilo, "kilo", &["kilo-code", "kilo_code", "kilocode"], "Kilo Code", "opencode", &["kilo.exe"], &["kilo"], true, &[".local/share/kilo", ".config/kilo"], false, "claude-sonnet-4"),
    desc!(MimoCode, "mimo_code", &["mimocode", "mimo-code"], "MiMo Code", "opencode", &["mimocode.exe"], &["mimo"], true, &[".local/share/mimocode", ".config/mimocode"], false, "mimo-v2"),
    desc!(TeleAgent, "teleagent", &["tele-agent"], "TeleAgent", "opencode", &["teleagent.exe"], &["teleagent"], true, &[".local/share/teleagent"], false, "deepseek-v3"),
    desc!(Droid, "droid", &["factory-droid", "factory_droid"], "Factory Droid", "factory", &["droid.exe"], &["droid"], true, &[".factory"], true, "claude-sonnet-4"),
    desc!(Cline, "cline", &[], "Cline", "cline", &[], &["cline"], false, &[".cline"], false, "claude-sonnet-4"),
    desc!(RooCode, "roo_code", &["roo-code", "roocode", "roo"], "Roo Code", "cline", &[], &["roo code"], false, &[".roo"], false, "claude-sonnet-4"),
    desc!(Goose, "goose", &[], "Goose", "block", &["goose.exe", "goose-desktop.exe"], &["goose"], true, &[".config/goose", ".local/share/goose"], true, "claude-sonnet-4"),
    desc!(KimiWork, "kimi_work", &["kimi-work"], "Kimi Work", "moonshot", &[], &["kimi work"], false, &[".kimi"], false, "kimi-k2"),
    desc!(QwenWork, "qwen_work", &["qwen-work"], "千问办公", "alibaba", &[], &["qwen work", "千问办公"], false, &[".qwen-work"], false, "qwen3-coder"),
    desc!(CommandCode, "command_code", &["cmdc", "command-code"], "Command Code", "commandcode", &["cmdc.exe", "command-code.exe"], &["command code"], true, &[".command-code", ".cmdc"], false, "command-code"),
    desc!(PrimeAgent, "prime_agent", &["prime-agent"], "Prime Agent CLI", "prime", &["prime-agent.exe"], &["prime agent"], true, &[".prime-agent"], false, "prime-agent"),
    desc!(MuseCode, "muse_code", &["muse-code"], "Muse Code CLI", "meta", &["muse-code.exe"], &["muse code"], true, &[".muse"], false, "muse"),
    desc!(Manus, "manus", &["manus-studio"], "Manus Studio", "manus", &["manus.exe"], &["manus"], false, &[".manus"], false, "manus"),
    desc!(StepCode, "step_code", &["step-code"], "Step Code Desktop", "stepfun", &["step-code.exe"], &["step code"], false, &[".step-code"], false, "step"),
    desc!(Perplexity, "perplexity", &[], "Perplexity", "perplexity", &["perplexity.exe"], &["perplexity"], false, &[], false, "sonar"),
    desc!(GeminiDesktop, "gemini_desktop", &["gemini-desktop"], "Gemini Desktop", "google", &[], &["gemini"], false, &[], false, "gemini-2.5-flash"),
    desc!(QwenDesktop, "qwen_desktop", &["qwen-desktop", "qianwen"], "千问桌面版", "alibaba", &[], &["千问", "qianwen"], false, &[], false, "qwen3"),
    desc!(DoubaoDesktop, "doubao_desktop", &["doubao-desktop"], "豆包桌面版", "bytedance", &["doubao.exe"], &["豆包"], false, &[], false, "doubao"),
];

pub fn descriptor(kind: AgentKind) -> &'static AgentDescriptor {
    DESCRIPTORS
        .iter()
        .find(|d| d.kind == kind)
        .expect("every AgentKind must have a descriptor in DESCRIPTORS")
}

pub fn parse_kind(raw: &str) -> Option<AgentKind> {
    let norm = raw.trim().to_ascii_lowercase();
    DESCRIPTORS
        .iter()
        .find(|d| d.id == norm || d.aliases.contains(&norm.as_str()))
        .map(|d| d.kind)
}

pub fn by_process_name(exe_name_lower: &str) -> Option<AgentKind> {
    DESCRIPTORS
        .iter()
        .find(|d| d.process_names.contains(&exe_name_lower))
        .map(|d| d.kind)
}

/// USD price per 1M tokens: `(input, output)`.
pub fn model_rate_per_1m(model: &str) -> (f64, f64) {
    let m = model.to_ascii_lowercase();
    if m.contains("opus-4-5") || m.contains("opus-4.5") || m.contains("opus-4-6") || m.contains("opus-4.6") {
        (5.0, 25.0)
    } else if m.contains("opus") { (15.0, 75.0) }
    else if m.contains("sonnet") || m.contains("claude") { (3.0, 15.0) }
    else if m.contains("haiku-4") { (1.0, 5.0) }
    else if m.contains("haiku") { (0.80, 4.0) }
    else if m.contains("gpt-5-nano") { (0.05, 0.40) }
    else if m.contains("gpt-5-mini") { (0.25, 2.0) }
    else if m.contains("gpt-5") || m.contains("codex") { (1.25, 10.0) }
    else if m.contains("o3-mini") || m.contains("o4-mini") { (1.10, 4.40) }
    else if m.contains("o3") { (2.0, 8.0) }
    else if m.contains("o1") { (15.0, 60.0) }
    else if m.contains("gpt-4.1-mini") || m.contains("gpt-4o-mini") { (0.40, 1.60) }
    else if m.contains("gpt-4.1") { (2.0, 8.0) }
    else if m.contains("gpt-4") { (2.50, 10.0) }
    else if m.contains("gemini") && m.contains("flash-lite") { (0.075, 0.30) }
    else if m.contains("gemini") && m.contains("flash") { (0.15, 0.60) }
    else if m.contains("gemini") { (1.25, 10.0) }
    else if m.contains("deepseek") && (m.contains("r1") || m.contains("reasoner")) { (0.55, 2.19) }
    else if m.contains("deepseek") { (0.27, 1.10) }
    else if m.contains("grok") && (m.contains("mini") || m.contains("fast")) { (0.30, 0.50) }
    else if m.contains("grok") { (3.0, 15.0) }
    else if m.contains("kimi") || m.contains("moonshot") { (0.60, 2.50) }
    else if m.contains("qwen") { (0.40, 1.60) }
    else if m.contains("glm") || m.contains("hunyuan") { (0.50, 2.00) }
    else if m.contains("minimax") || m.contains("doubao") || m.contains("ark") || m.contains("seed") { (0.30, 1.20) }
    else { (1.50, 6.00) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_covers_all_48_unique_kinds() {
        assert_eq!(ALL_KINDS.len(), 48);
        assert_eq!(DESCRIPTORS.len(), 48);
        let mut ids = HashSet::new();
        for kind in ALL_KINDS {
            let d = descriptor(kind);
            assert!(ids.insert(d.id), "duplicate id {}", d.id);
            assert_eq!(parse_kind(d.id), Some(kind));
            for alias in d.aliases {
                assert_eq!(parse_kind(alias), Some(kind), "alias {alias}");
            }
        }
        assert_eq!(by_process_name("codex.exe"), Some(AgentKind::Codex));
        assert_eq!(by_process_name("trae.exe"), Some(AgentKind::Trae));
        assert_eq!(by_process_name("goose.exe"), Some(AgentKind::Goose));
    }
}
