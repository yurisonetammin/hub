//! Engine registry. Missing CLIs stay visible as unavailable instead of
//! removing the rest of the list.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct EngineCaps {
    pub steer: bool,
    pub session_load: bool,
    pub questions: bool,
    pub plans: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct EngineSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub capabilities: EngineCaps,
}

pub fn engines() -> &'static [EngineSpec] {
    ENGINES
}

pub fn safe_token(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| {
        !value.is_empty()
            && value.len() <= 80
            && value.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ':'))
    })
}

pub fn supports_load(id: &str) -> bool {
    engines().iter().find(|engine| engine.id == id).is_some_and(|engine| engine.capabilities.session_load)
}

const ENGINES: &[EngineSpec] = &[
    EngineSpec { id: "codex", label: "Codex", capabilities: EngineCaps { steer: true, session_load: true, questions: true, plans: false } },
    EngineSpec { id: "claude-code", label: "Claude Code", capabilities: EngineCaps { steer: false, session_load: true, questions: true, plans: true } },
    EngineSpec { id: "gemini-cli", label: "Gemini CLI", capabilities: EngineCaps { steer: false, session_load: true, questions: true, plans: false } },
    EngineSpec { id: "qwen-code", label: "Qwen Code", capabilities: EngineCaps { steer: false, session_load: false, questions: true, plans: false } },
    EngineSpec { id: "opencode", label: "OpenCode", capabilities: EngineCaps { steer: false, session_load: true, questions: true, plans: false } },
    EngineSpec { id: "antigravity", label: "Antigravity", capabilities: EngineCaps { steer: false, session_load: true, questions: true, plans: false } },
    EngineSpec { id: "pi", label: "Pi", capabilities: EngineCaps { steer: false, session_load: false, questions: false, plans: false } },
    EngineSpec { id: "kimi-cli", label: "Kimi CLI", capabilities: EngineCaps { steer: false, session_load: true, questions: true, plans: false } },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_without_session_load_are_explicit() {
        assert!(supports_load("codex"));
        assert!(!supports_load("pi"));
        assert!(!supports_load("qwen-code"));
        assert!(engines().len() >= 6);
    }
}
