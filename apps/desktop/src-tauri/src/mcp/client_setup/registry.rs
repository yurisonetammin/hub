//! Catalog of local stdio MCP clients, config file resolution, skill roots,
//! and catalog-card mapping for one-click setup.
use super::Places;
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format { Json, Toml, Yaml }

#[derive(Clone, Copy)]
pub(crate) struct Client {
    pub id: &'static str,
    pub name: &'static str,
    pub format: Format,
}

const fn c(id: &'static str, name: &'static str, format: Format) -> Client {
    Client { id, name, format }
}

pub(crate) const CLIENTS: &[Client] = &[
    c("claude", "Claude Code", Format::Json),
    c("codex", "Codex", Format::Toml),
    c("cursor", "Cursor", Format::Json),
    c("trae", "TRAE", Format::Json),
    c("workbuddy", "WorkBuddy", Format::Json),
    c("opencode", "OpenCode", Format::Json),
    c("pi", "Pi", Format::Json),
    c("kimi", "Kimi Code", Format::Json),
    c("zcode", "ZCode", Format::Json),
    c("qoder", "Qoder", Format::Json),
    c("claude-desktop", "Claude Desktop", Format::Json),
    c("antigravity", "Antigravity", Format::Json),
    c("trae-cn", "TRAE CN", Format::Json),
    c("codebuddy", "CodeBuddy", Format::Json),
    c("codebuddy-cn", "CodeBuddy CN", Format::Json),
    c("qoder-cn", "Qoder CN", Format::Json),
    c("qoder-work", "QoderWork", Format::Json),
    c("deepseek", "DeepSeek Harness", Format::Json),
    c("gemini-cli", "Gemini CLI", Format::Json),
    c("qwen", "Qwen Code", Format::Json),
    c("copilot", "GitHub Copilot", Format::Json),
    c("droid", "Factory Droid", Format::Json),
    c("command-code", "Command Code", Format::Json),
    c("prime-agent", "Prime Agent CLI", Format::Json),
    c("muse-code", "Muse Code CLI", Format::Json),
    c("step-code", "Step Code Desktop", Format::Toml),
    c("hermes", "Hermes", Format::Yaml),
    c("openclaw", "OpenClaw", Format::Json),
    c("goose", "Goose", Format::Yaml),
    c("cline", "Cline", Format::Json),
    c("roo-code", "Roo Code", Format::Json),
    c("kilo", "Kilo Code", Format::Json),
    c("oh-my-pi", "Oh My Pi", Format::Json),
    c("mimo-code", "MiMo Code", Format::Json),
    c("teleagent", "TeleAgent", Format::Json),
    c("devin", "Devin", Format::Json),
    c("grok-cli", "Grok CLI", Format::Toml),
    c("minimax-code", "MiniMax Code", Format::Json),
];

pub(crate) fn mcp_id_for_card(card_id: &str) -> Option<&'static str> {
    match card_id {
        "claude_code" => Some("claude"),
        "claude-desktop" => Some("claude-desktop"),
        "codex" | "codex-desktop" => Some("codex"),
        "antigravity" | "antigravity-ide" | "antigravity-cli" => Some("antigravity"),
        "cursor" => Some("cursor"),
        "trae" => Some("trae"),
        "trae_cn" => Some("trae-cn"),
        "workbuddy" => Some("workbuddy"),
        "codebuddy" => Some("codebuddy"),
        "codebuddy_cn" => Some("codebuddy-cn"),
        "opencode" => Some("opencode"),
        "kilo" => Some("kilo"),
        "mimo_code" => Some("mimo-code"),
        "teleagent" => Some("teleagent"),
        "pi" => Some("pi"),
        "oh_my_pi" => Some("oh-my-pi"),
        "kimi" | "kimi-desktop" => Some("kimi"),
        "zcode" => Some("zcode"),
        "openclaw" => Some("openclaw"),
        "qoder" => Some("qoder"),
        "qoder_cn" => Some("qoder-cn"),
        "qoder_work" => Some("qoder-work"),
        "deepseek" => Some("deepseek"),
        "gemini_cli" => Some("gemini-cli"),
        "qwen" => Some("qwen"),
        "copilot" => Some("copilot"),
        "droid" => Some("droid"),
        "command_code" => Some("command-code"),
        "prime_agent" => Some("prime-agent"),
        "muse_code" => Some("muse-code"),
        "step_code" => Some("step-code"),
        "hermes" => Some("hermes"),
        "goose" => Some("goose"),
        "cline" => Some("cline"),
        "roo_code" => Some("roo-code"),
        "devin" => Some("devin"),
        "grok_cli" => Some("grok-cli"),
        "minimax_code" => Some("minimax-code"),
        _ => None,
    }
}

const EDITORS: &[&str] = &["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf", "Positron", "Antigravity"];

fn env_dir(places: &Places, key: &str) -> Option<PathBuf> {
    places.use_env.then(|| std::env::var_os(key).filter(|val| !val.is_empty()).map(PathBuf::from)).flatten()
}

fn env_or_home(places: &Places, key: &str, rel: &str) -> PathBuf {
    env_dir(places, key).unwrap_or_else(|| places.home.join(rel))
}

fn first_file(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| path.is_file()).cloned()
}

fn first_existing_dir_join(candidates: &[(PathBuf, &str)]) -> Option<PathBuf> {
    candidates.iter().find(|(dir, _)| dir.is_dir()).map(|(dir, file)| dir.join(file))
}

fn on_path(places: &Places, exes: &[&str]) -> bool {
    if !places.use_env { return false; }
    let Some(path) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&path).any(|dir| exes.iter().any(|exe| dir.join(exe).is_file()))
}

fn codebuddy_home(places: &Places) -> PathBuf {
    env_dir(places, "CODEBUDDY_CONFIG_DIR")
        .filter(|path| !path.to_string_lossy().to_ascii_lowercase().contains(".workbuddy"))
        .unwrap_or_else(|| places.home.join(".codebuddy"))
}

fn claude_desktop_msix_dir(places: &Places) -> Option<PathBuf> {
    let packages = places.local_app_data.join("Packages");
    fs::read_dir(packages).ok()?.flatten().find_map(|entry| {
        if !entry.file_name().to_str()?.starts_with("Claude_") { return None; }
        let dir = entry.path().join("LocalCache").join("Roaming").join("Claude");
        dir.is_dir().then_some(dir)
    })
}

fn find_vscode_ext(places: &Places, ext: &str, file: &str) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = EDITORS.iter()
        .map(|ed| places.app_data.join(ed).join("User").join("globalStorage").join(ext))
        .collect();
    dirs.iter().map(|dir| dir.join("settings").join(file)).find(|p| p.is_file())
        .or_else(|| dirs.into_iter().find(|dir| dir.is_dir()).map(|dir| dir.join("settings").join(file)))
}

fn goose_config(places: &Places) -> PathBuf {
    if let Some(root) = env_dir(places, "GOOSE_PATH_ROOT") {
        return root.join("config").join("config.yaml");
    }
    let win = places.app_data.join("Block").join("goose").join("config").join("config.yaml");
    let xdg = places.home.join(".config").join("goose").join("config.yaml");
    if win.is_file() { win }
    else if xdg.is_file() && !places.app_data.join("Block").join("goose").is_dir() { xdg }
    else { win }
}

pub(crate) fn available(client: &Client, places: &Places) -> bool {
    let home = &places.home;
    match client.id {
        "claude" => home.join(".claude").is_dir() || (places.use_env && super::super::clients::claude::executable().is_some()),
        "codex" => home.join(".codex").is_dir() || (places.use_env && super::super::clients::codex::executable().is_some()),
        "cursor" => home.join(".cursor").is_dir(),
        "trae" => home.join(".trae").is_dir() || places.app_data.join("Trae").is_dir(),
        "workbuddy" => home.join(".workbuddy").is_dir(),
        "opencode" => home.join(".config").join("opencode").is_dir(),
        "pi" => home.join(".pi").is_dir(),
        "kimi" => env_or_home(places, "KIMI_CODE_HOME", ".kimi-code").is_dir(),
        "zcode" => home.join(".zcode").is_dir(),
        "qoder" => env_or_home(places, "QODER_CONFIG_DIR", ".qoder").is_dir(),
        "claude-desktop" => places.app_data.join("Claude").is_dir() || claude_desktop_msix_dir(places).is_some()
            || places.local_app_data.join("AnthropicClaude").join("claude.exe").is_file(),
        "antigravity" => home.join(".gemini").join("config").is_dir() || home.join(".gemini").join("antigravity").is_dir()
            || places.local_app_data.join("Programs").join("Antigravity").join("Antigravity.exe").is_file() || on_path(places, &["agy.exe"]),
        "trae-cn" => home.join(".trae-cn").is_dir() || places.app_data.join("Trae CN").is_dir(),
        "codebuddy" => codebuddy_home(places).is_dir() || places.app_data.join("CodeBuddy").is_dir(),
        "codebuddy-cn" => home.join(".codebuddy-cn").is_dir() || places.app_data.join("CodeBuddy CN").is_dir(),
        "qoder-cn" => env_or_home(places, "QODERCN_CONFIG_DIR", ".qoder-cn").is_dir() || places.app_data.join("Qoder CN").is_dir(),
        "qoder-work" => home.join(".qoderwork").is_dir(),
        "deepseek" => env_or_home(places, "DSH_HOME", ".dsh").is_dir() || on_path(places, &["deepseek.exe"]),
        "gemini-cli" => home.join(".gemini").join("settings.json").is_file()
            || home.join(".gemini").join("oauth_creds.json").is_file() || on_path(places, &["gemini.exe"]),
        "qwen" => env_or_home(places, "QWEN_HOME", ".qwen").is_dir() || on_path(places, &["qwen.exe"]),
        "copilot" => env_or_home(places, "COPILOT_HOME", ".copilot").is_dir() || on_path(places, &["copilot.exe"]),
        "droid" => home.join(".factory").is_dir() || on_path(places, &["droid.exe"]),
        "command-code" => home.join(".commandcode").is_dir() || home.join(".command-code").is_dir()
            || home.join(".cmdc").is_dir() || on_path(places, &["cmdc.exe", "command-code.exe"]),
        "prime-agent" => env_or_home(places, "PRIME_AGENT_CODING_AGENT_DIR", ".prime/agent").is_dir()
            || home.join(".prime-agent").is_dir() || on_path(places, &["prime-agent.exe"]),
        "muse-code" => home.join(".config").join("muse").is_dir() || home.join(".muse").is_dir()
            || on_path(places, &["muse.exe", "muse-code.exe"]),
        "step-code" => home.join(".stepcode").is_dir() || home.join(".step-code").is_dir() || on_path(places, &["step-code.exe"]),
        "hermes" => env_or_home(places, "HERMES_HOME", ".hermes").is_dir() || on_path(places, &["hermes.exe"]),
        "openclaw" => env_or_home(places, "OPENCLAW_STATE_DIR", ".openclaw").is_dir() || on_path(places, &["openclaw.exe"]),
        "goose" => goose_config(places).is_file() || places.app_data.join("Block").join("goose").is_dir()
            || home.join(".config").join("goose").is_dir() || on_path(places, &["goose.exe", "goose-desktop.exe"]),
        "cline" => env_dir(places, "CLINE_DATA_DIR").is_some_and(|dir| dir.is_dir()) || home.join(".cline").is_dir()
            || find_vscode_ext(places, "saoudrizwan.claude-dev", "cline_mcp_settings.json").is_some(),
        "roo-code" => find_vscode_ext(places, "rooveterinaryinc.roo-cline", "mcp_settings.json").is_some(),
        "kilo" => home.join(".config").join("kilo").is_dir() || places.app_data.join("kilo").is_dir()
            || places.local_app_data.join("kilo").is_dir() || on_path(places, &["kilo.exe"]),
        "oh-my-pi" => home.join(".omp").is_dir() || on_path(places, &["omp.exe"]),
        "mimo-code" => env_dir(places, "MIMOCODE_CONFIG").is_some()
            || env_or_home(places, "MIMOCODE_HOME", ".config/mimocode").is_dir()
            || places.local_app_data.join("mimocode").is_dir() || on_path(places, &["mimocode.exe"]),
        "teleagent" => home.join(".config").join("teleagent").is_dir()
            || places.local_app_data.join("TeleAgent").is_dir() || on_path(places, &["teleagent.exe"]),
        "devin" => places.app_data.join("devin").is_dir() || home.join(".config").join("devin").is_dir()
            || home.join(".devin").is_dir() || on_path(places, &["devin.exe"]),
        "grok-cli" => env_or_home(places, "GROK_HOME", ".grok").is_dir() || on_path(places, &["grok.exe"]),
        "minimax-code" => home.join(".minimax").is_dir() || home.join(".minimax-code").is_dir() || on_path(places, &["minimax-code.exe"]),
        _ => false,
    }
}

pub(crate) fn config_file(client: &Client, places: &Places) -> PathBuf {
    let home = &places.home;
    match client.id {
        "claude" => home.join(".claude.json"),
        "codex" => home.join(".codex").join("config.toml"),
        "cursor" => home.join(".cursor").join("mcp.json"),
        "trae" => places.app_data.join("Trae").join("User").join("mcp.json"),
        "workbuddy" => home.join(".workbuddy").join("mcp.json"),
        "opencode" => home.join(".config").join("opencode").join("opencode.json"),
        "pi" => home.join(".pi").join("agent").join("mcp.json"),
        "kimi" => env_or_home(places, "KIMI_CODE_HOME", ".kimi-code").join("mcp.json"),
        "zcode" => home.join(".zcode").join("cli").join("config.json"),
        "qoder" => env_or_home(places, "QODER_CONFIG_DIR", ".qoder").join("settings.json"),
        "claude-desktop" => {
            let std_path = places.app_data.join("Claude").join("claude_desktop_config.json");
            if std_path.is_file() { std_path }
            else { claude_desktop_msix_dir(places).map(|dir| dir.join("claude_desktop_config.json")).unwrap_or(std_path) }
        }
        "antigravity" => home.join(".gemini").join("config").join("mcp_config.json"),
        "trae-cn" => places.app_data.join("Trae CN").join("User").join("mcp.json"),
        "codebuddy" => {
            let base = codebuddy_home(places);
            first_file(&[base.join(".mcp.json"), base.join("mcp.json")]).unwrap_or_else(|| base.join(".mcp.json"))
        }
        "codebuddy-cn" => {
            let base = home.join(".codebuddy-cn");
            first_file(&[base.join(".mcp.json"), base.join("mcp.json")]).unwrap_or_else(|| base.join(".mcp.json"))
        }
        "qoder-cn" => env_or_home(places, "QODERCN_CONFIG_DIR", ".qoder-cn").join("settings.json"),
        "qoder-work" => home.join(".qoderwork").join("settings.json"),
        "deepseek" => env_or_home(places, "DSH_HOME", ".dsh").join("mcp.json"),
        "gemini-cli" => home.join(".gemini").join("settings.json"),
        "qwen" => env_or_home(places, "QWEN_HOME", ".qwen").join("settings.json"),
        "copilot" => env_or_home(places, "COPILOT_HOME", ".copilot").join("mcp-config.json"),
        "droid" => home.join(".factory").join("mcp.json"),
        "command-code" => {
            let dirs = [(home.join(".commandcode"), "mcp.json"), (home.join(".command-code"), "mcp.json"), (home.join(".cmdc"), "mcp.json")];
            let files: Vec<PathBuf> = dirs.iter().map(|(dir, file)| dir.join(file)).collect();
            first_file(&files).or_else(|| first_existing_dir_join(&dirs)).unwrap_or_else(|| home.join(".commandcode").join("mcp.json"))
        }
        "prime-agent" => env_or_home(places, "PRIME_AGENT_CODING_AGENT_DIR", ".prime/agent").join("settings.json"),
        "muse-code" => home.join(".config").join("muse").join("settings.json"),
        "step-code" => {
            let dirs = [(home.join(".stepcode"), "config.toml"), (home.join(".step-code"), "config.toml")];
            let files: Vec<PathBuf> = dirs.iter().map(|(dir, file)| dir.join(file)).collect();
            first_file(&files).or_else(|| first_existing_dir_join(&dirs)).unwrap_or_else(|| home.join(".stepcode").join("config.toml"))
        }
        "hermes" => env_or_home(places, "HERMES_HOME", ".hermes").join("config.yaml"),
        "openclaw" => env_or_home(places, "OPENCLAW_STATE_DIR", ".openclaw").join("openclaw.json"),
        "goose" => goose_config(places),
        "cline" => env_dir(places, "CLINE_DATA_DIR").map(|dir| dir.join("settings").join("cline_mcp_settings.json"))
            .or_else(|| find_vscode_ext(places, "saoudrizwan.claude-dev", "cline_mcp_settings.json"))
            .unwrap_or_else(|| if home.join(".cline").join("data").is_dir() {
                home.join(".cline").join("data").join("settings").join("cline_mcp_settings.json")
            } else {
                places.app_data.join("Code").join("User").join("globalStorage").join("saoudrizwan.claude-dev").join("settings").join("cline_mcp_settings.json")
            }),
        "roo-code" => find_vscode_ext(places, "rooveterinaryinc.roo-cline", "mcp_settings.json")
            .unwrap_or_else(|| places.app_data.join("Code").join("User").join("globalStorage").join("rooveterinaryinc.roo-cline").join("settings").join("mcp_settings.json")),
        "kilo" => {
            let candidates = [home.join(".config").join("kilo").join("kilo.json"), places.app_data.join("kilo").join("kilo.json"), home.join(".config").join("kilo").join("opencode.json")];
            first_file(&candidates).unwrap_or_else(|| {
                if places.app_data.join("kilo").is_dir() && !home.join(".config").join("kilo").is_dir() {
                    places.app_data.join("kilo").join("kilo.json")
                } else {
                    home.join(".config").join("kilo").join("kilo.json")
                }
            })
        }
        "oh-my-pi" => home.join(".omp").join("agent").join("mcp.json"),
        "mimo-code" => env_dir(places, "MIMOCODE_CONFIG").unwrap_or_else(|| {
            let base = env_or_home(places, "MIMOCODE_HOME", ".config/mimocode");
            first_file(&[base.join("mimocode.json"), base.join("opencode.json")]).unwrap_or_else(|| base.join("mimocode.json"))
        }),
        "teleagent" => {
            let base = home.join(".config").join("teleagent");
            first_file(&[base.join("teleagent.json"), base.join("opencode.json")]).unwrap_or_else(|| base.join("opencode.json"))
        }
        "devin" => first_file(&[places.app_data.join("devin").join("mcp_config.json"), home.join(".config").join("devin").join("mcp_config.json")])
            .unwrap_or_else(|| places.app_data.join("devin").join("mcp_config.json")),
        "grok-cli" => env_or_home(places, "GROK_HOME", ".grok").join("config.toml"),
        "minimax-code" => home.join(".minimax").join("mcp.json"),
        _ => home.join("mcp.json"),
    }
}

pub(crate) fn skill_dir(client: &Client, places: &Places) -> PathBuf {
    let root = match client.id {
        "claude" => places.home.join(".claude").join("skills"),
        "cursor" => places.home.join(".cursor").join("skills"),
        "trae" => places.home.join(".trae").join("skills"),
        "trae-cn" => places.home.join(".trae-cn").join("skills"),
        "workbuddy" => places.home.join(".workbuddy").join("skills"),
        "codebuddy" => codebuddy_home(places).join("skills"),
        "codebuddy-cn" => places.home.join(".codebuddy-cn").join("skills"),
        "kimi" => env_or_home(places, "KIMI_CODE_HOME", ".kimi-code").join("skills"),
        "zcode" => places.home.join(".zcode").join("skills"),
        "qoder" => env_or_home(places, "QODER_CONFIG_DIR", ".qoder").join("skills"),
        "qoder-cn" => env_or_home(places, "QODERCN_CONFIG_DIR", ".qoder-cn").join("skills"),
        "qoder-work" => places.home.join(".qoderwork").join("skills"),
        "qwen" => env_or_home(places, "QWEN_HOME", ".qwen").join("skills"),
        "gemini-cli" => places.home.join(".gemini").join("skills"),
        "droid" => places.home.join(".factory").join("skills"),
        _ => places.home.join(".agents").join("skills"),
    };
    root.join("agent-hud-messaging")
}
