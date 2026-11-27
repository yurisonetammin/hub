//! Codex model provider configuration (`config.toml`), multi-`CODEX_HOME`
//! discovery, and client surface naming.
use crate::agents::common::is_local_provider_url;
use crate::agents::types::ScanContext;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const CONFIG_LIMIT_BYTES: usize = 1024 * 1024;

/// One `[model_providers.<id>]` entry parsed from Codex's `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodexProvider {
    pub id: String,
    pub base_url: String,
    pub env_key: Option<String>,
    pub bearer: Option<String>,
}

impl CodexProvider {
    /// Returns the configured bearer token or resolves `env_key` via `env`.
    pub fn key(&self, env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        self.bearer
            .clone()
            .or_else(|| self.env_key.as_deref().and_then(env))
    }
}

/// Parses `[model_providers.<id>]` tables from a Codex `config.toml`.
pub fn parse_config_providers(toml: &str) -> Vec<CodexProvider> {
    let mut providers = Vec::new();
    let mut current: Option<CodexProvider> = None;
    let mut flush = |cur: &mut Option<CodexProvider>| {
        if let Some(p) = cur.take().filter(|p| !p.base_url.is_empty()) {
            providers.push(p);
        }
    };
    for raw_line in toml.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            flush(&mut current);
            let table = line.trim_start_matches('[').trim_end_matches(']').trim();
            if let Some(id) = table.strip_prefix("model_providers.") {
                let id = id.trim().trim_matches('"');
                if !id.is_empty() && !id.contains('.') {
                    current = Some(CodexProvider {
                        id: id.to_owned(),
                        ..CodexProvider::default()
                    });
                }
            }
            continue;
        }
        let Some(provider) = current.as_mut() else {
            continue;
        };
        let Some((name, val)) = line.split_once('=') else {
            continue;
        };
        let Some(text) = extract_quoted(val.trim()) else {
            continue;
        };
        match name.trim() {
            "base_url" => provider.base_url = text,
            "env_key" => provider.env_key = Some(text),
            "experimental_bearer_token" => provider.bearer = Some(text),
            _ => {}
        }
    }
    flush(&mut current);
    providers
}

/// Parses top-level `model_provider = "..."` from `config.toml`.
pub fn parse_default_provider(toml: &str) -> Option<String> {
    for raw_line in toml.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            break;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "model_provider" {
                return extract_quoted(v.trim()).filter(|s| !s.is_empty());
            }
        }
    }
    None
}

fn extract_quoted(val: &str) -> Option<String> {
    if let Some(rest) = val.strip_prefix('"') {
        return rest.split_once('"').map(|(s, _)| s.to_owned());
    }
    if let Some(rest) = val.strip_prefix('\'') {
        return rest.split_once('\'').map(|(s, _)| s.to_owned());
    }
    None
}

/// Loads `config.toml` from `codex_home` (bounded to 1 MiB) and returns
/// `(default_provider, providers)`.
pub fn load_home_config(codex_home: &Path) -> (Option<String>, Vec<CodexProvider>) {
    let path = codex_home.join("config.toml");
    let Ok(meta) = fs::metadata(&path) else {
        return (None, Vec::new());
    };
    if meta.len() as usize > CONFIG_LIMIT_BYTES {
        return (None, Vec::new());
    }
    let Ok(text) = fs::read_to_string(&path) else {
        return (None, Vec::new());
    };
    (parse_default_provider(&text), parse_config_providers(&text))
}

/// Classifies a Codex `model_provider` into `(normalized_provider, is_local_free)`.
///
/// - Official OpenAI (`None`, `""`, `"openai"`) -> `(Some("openai"), false)`
/// - Built-in local runtimes (`"ollama"`, `"lmstudio"`, `"oss"`) -> `(Some(id), true)`
/// - Custom `[model_providers.<id>]` -> checks `base_url` with `is_local_provider_url`
/// - Other relays / third-party proxies -> `(Some(id), false)`
pub fn classify_provider(
    provider_id: Option<&str>,
    default_provider: Option<&str>,
    configured: &[CodexProvider],
) -> (Option<String>, bool) {
    let raw = provider_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default_provider.map(str::trim).filter(|s| !s.is_empty()));
    let Some(id) = raw else {
        return (Some("openai".to_string()), false);
    };
    let lower = id.to_ascii_lowercase();
    if lower == "openai" {
        return (Some("openai".to_string()), false);
    }
    if matches!(lower.as_str(), "ollama" | "lmstudio" | "lm-studio" | "oss")
        || is_local_provider_url(&lower)
    {
        return (Some(id.to_string()), true);
    }
    if let Some(entry) = configured.iter().find(|p| p.id.eq_ignore_ascii_case(id)) {
        return (Some(entry.id.clone()), is_local_provider_url(&entry.base_url));
    }
    (Some(id.to_string()), false)
}

/// Discovers all active Codex home directories across `CODEX_HOME`, `CODEX_HOMES`,
/// primary/WSL homes (`<home>/.codex`), and sibling multi-account homes
/// (`<home>/.codex-*` / `<home>/codex-*` that look like Codex homes).
pub fn discover_codex_homes(ctx: &ScanContext) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_home) = std::env::var("CODEX_HOME") {
        push_env_paths(&mut candidates, &env_home);
    }
    if let Ok(extra) = std::env::var("CODEX_HOMES") {
        push_env_paths(&mut candidates, &extra);
    }
    for home in &ctx.homes {
        candidates.push(home.join(".codex"));
        if let Ok(entries) = fs::read_dir(home) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(s) = name.to_str() else {
                    continue;
                };
                if s.starts_with(".codex-") || s.starts_with("codex-") {
                    let path = entry.path();
                    if is_codex_home_dir(&path) {
                        candidates.push(path);
                    }
                }
            }
        }
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in candidates {
        if !path.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(canon) {
            out.push(path);
        }
    }
    out
}

fn push_env_paths(out: &mut Vec<PathBuf>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    for part in std::env::split_paths(trimmed) {
        if !part.as_os_str().is_empty() {
            out.push(part);
        }
    }
}

fn is_codex_home_dir(path: &Path) -> bool {
    path.is_dir()
        && (path.join("sessions").is_dir()
            || path.join("archived_sessions").is_dir()
            || path.join("auth.json").is_file()
            || path.join("config.toml").is_file())
}

/// Maps Codex `session_meta` `source` and `originator` into a normalized client
/// surface label (`"Desktop"`, `"IDE"`, `"CLI"`, `"CLI · exec"`, or custom).
pub fn codex_client_surface(source: Option<&str>, originator: Option<&str>) -> Option<String> {
    match source {
        Some("cli") => return Some("CLI".into()),
        Some("exec") => return Some("CLI · exec".into()),
        _ => {}
    }
    if let Some(origin) = originator.map(str::trim).filter(|s| !s.is_empty()) {
        let named = match origin {
            "Codex Desktop" | "codex_work_desktop" | "codex_desktop" => "Desktop",
            "codex_vscode" => "IDE",
            "codex-tui" | "codex_cli_rs" | "codex-cli" => "CLI",
            "codex_exec" => "CLI · exec",
            other => other,
        };
        return Some(named.into());
    }
    (source == Some("vscode")).then(|| "IDE".into())
}

/// Human-friendly client display name used as fallback label for session-log accounts.
pub fn codex_client_display(surface: Option<&str>) -> String {
    match surface {
        Some("Desktop") => "Codex Desktop".into(),
        Some("CLI") | Some("CLI · exec") => "Codex CLI".into(),
        Some("IDE") => "Codex IDE extension".into(),
        None | Some("Codex") => "Codex".into(),
        Some(other) => other.into(),
    }
}
