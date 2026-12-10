use super::Outcome;
use hud_core::agents::antigravity::acp::{
    probe::{probe as probe_agy, read_version, Env as ProbeEnv},
    route as agy_route, AcpError, AgentCommand, Driver, Notes, Sent,
};
use hud_core::agents::types::ScanContext;
use hud_core::{AgentKind, SessionSource, SessionStatus, SessionView};
use once_cell_or_std::Pool;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

mod once_cell_or_std {
    use super::{AgentKind, Driver, HashMap, Mutex};
    use std::sync::OnceLock;

    pub(super) struct Pool(OnceLock<Mutex<HashMap<AgentKind, Driver>>>);

    impl Pool {
        pub(super) const fn new() -> Self {
            Self(OnceLock::new())
        }
        pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<AgentKind, Driver>> {
            self.0.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner())
        }
    }
}

static DRIVERS: Pool = Pool::new();

pub(crate) const CLIENTS: &[AgentKind] = &[
    AgentKind::Antigravity,
    AgentKind::GeminiCli,
    AgentKind::Qwen,
    AgentKind::MuseCode,
    AgentKind::PrimeAgent,
];

const QUIET: Duration = Duration::from_secs(2);
const BUDGET: Duration = Duration::from_secs(25);

pub fn supports(agent: AgentKind) -> bool {
    CLIENTS.contains(&agent)
}

fn notes(data: &Path, agent: AgentKind) -> Notes {
    Notes::at_prefix(data.join("acp-sessions"), agent.cli_arg())
}

fn raw_id(agent: AgentKind, session: &str) -> &str {
    let prefix = format!("{}:", agent.cli_arg());
    session.strip_prefix(&prefix).unwrap_or(session)
}

pub fn owns(data: &Path, agent: AgentKind, session: &str) -> bool {
    supports(agent) && notes(data, agent).is_own(raw_id(agent, session))
}

fn resolve_command(agent: AgentKind) -> Result<(AgentCommand, Option<&'static str>), Outcome> {
    let home = super::user_home();
    match agent {
        AgentKind::Antigravity => {
            let ctx = ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis());
            let mut env = ProbeEnv::from_scan(&ctx);
            env.manual = super::saved("antigravity-cli").map(PathBuf::from);
            let report = probe_agy(&env, &read_version);
            let Some(entry) = report.command_line else {
                return Err(Outcome::failed(
                    "Antigravity CLI (agy.exe) was not found. The IDE launcher (agy.cmd) cannot run ACP.",
                ));
            };
            if let Some(words) = agy_route::too_old(entry.version.as_deref()) {
                return Err(Outcome::failed(words));
            }
            let lock = home.as_deref().map(agy_route::lock_path);
            let mut environment = BTreeMap::new();
            for (k, v) in agy_route::ENVIRONMENT {
                environment.insert((*k).to_owned(), (*v).to_owned());
            }
            Ok((
                AgentCommand {
                    client: "Antigravity CLI".into(),
                    executable: entry.path,
                    arguments: agy_route::ARGUMENTS.iter().map(|s| (*s).to_owned()).collect(),
                    environment,
                    lock,
                },
                Some(agy_route::OLDEST),
            ))
        }
        AgentKind::GeminiCli | AgentKind::Qwen | AgentKind::MuseCode | AgentKind::PrimeAgent => {
            let exe = find_acp_executable(agent).ok_or_else(|| {
                Outcome::failed(format!("{} executable was not found for ACP.", agent.label()))
            })?;
            let arguments = match agent {
                AgentKind::GeminiCli => vec!["--experimental-acp".into()],
                AgentKind::Qwen => vec!["--acp".into()],
                AgentKind::MuseCode => vec!["acp".into()],
                AgentKind::PrimeAgent => vec!["--mode".into(), "acp".into()],
                _ => Vec::new(),
            };
            Ok((
                AgentCommand {
                    client: agent.label().to_owned(),
                    executable: exe,
                    arguments,
                    environment: BTreeMap::new(),
                    lock: None,
                },
                None,
            ))
        }
        _ => Err(Outcome::failed("This client does not support ACP.")),
    }
}

fn find_acp_executable(agent: AgentKind) -> Option<PathBuf> {
    if let Some(path) = super::start_program(agent.cli_arg()) {
        return Some(path);
    }
    let names: &[&str] = match agent {
        AgentKind::GeminiCli => &["gemini.exe", "gemini.cmd", "gemini"],
        AgentKind::Qwen => &["qwen.exe", "qwen.cmd", "qwen"],
        AgentKind::MuseCode => &["muse.exe", "muse.cmd", "muse-code.exe"],
        AgentKind::PrimeAgent => &["prime-agent.exe", "prime-agent.cmd"],
        _ => return None,
    };
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_env) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn can_start(agent: AgentKind) -> bool {
    supports(agent) && resolve_command(agent).is_ok()
}

fn map_error(error: AcpError) -> Outcome {
    match error {
        AcpError::Uncertain(words) => Outcome::uncertain(words),
        AcpError::SignedOut(words) if words.contains("antigravity") || words.contains("Antigravity") => {
            Outcome::failed(agy_route::sign_in_words())
        }
        other => Outcome::failed(other.words()),
    }
}

fn ensure_driver<'a>(
    pool: &'a mut HashMap<AgentKind, Driver>,
    data: &Path,
    agent: AgentKind,
) -> Result<&'a mut Driver, Outcome> {
    if let Some(driver) = pool.get_mut(&agent) {
        if driver.pump(Duration::from_millis(20)).is_err() {
            if let Some(dead) = pool.remove(&agent) {
                let _ = dead.stop();
            }
        }
    }
    if let std::collections::hash_map::Entry::Vacant(e) = pool.entry(agent) {
        let (command, min_ver) = resolve_command(agent)?;
        let driver = Driver::start_with_policy(&command, notes(data, agent), QUIET, BUDGET, min_ver)
            .map_err(map_error)?;
        e.insert(driver);
    }
    Ok(pool.get_mut(&agent).expect("inserted driver"))
}

pub fn start(data: &Path, agent: AgentKind, folder: &Path, text: &str) -> Outcome {
    if !supports(agent) {
        return Outcome::failed("This client does not support ACP start.");
    }
    let mut pool = DRIVERS.lock();
    let driver = match ensure_driver(&mut pool, data, agent) {
        Ok(driver) => driver,
        Err(outcome) => return outcome,
    };
    match driver.new_session(folder, text, &[]) {
        Ok(id) => Outcome::success("started").in_session(format!("{}:{id}", agent.cli_arg())),
        Err(error) => map_error(error),
    }
}

pub fn send(data: &Path, agent: AgentKind, session: &str, text: &str) -> Outcome {
    if !supports(agent) {
        return Outcome::failed("This client does not support ACP delivery.");
    }
    let raw = raw_id(agent, session);
    if !notes(data, agent).is_own(raw) {
        return Outcome::failed(format!(
            "Agent HUD only delivers over ACP to {} sessions it started.",
            agent.label()
        ));
    }
    let mut pool = DRIVERS.lock();
    let driver = match ensure_driver(&mut pool, data, agent) {
        Ok(driver) => driver,
        Err(outcome) => return outcome,
    };
    match driver.send(raw, text, &[]) {
        Ok(Sent::Sent) => Outcome::success("started"),
        Ok(Sent::Queued) => Outcome::success("queued"),
        Err(error) => map_error(error),
    }
}

pub fn turn_running(agent: AgentKind, session: &str) -> bool {
    let mut pool = DRIVERS.lock();
    let Some(driver) = pool.get_mut(&agent) else {
        return false;
    };
    let _ = driver.pump(Duration::from_millis(10));
    driver.turn_running(raw_id(agent, session))
}

pub fn stop_turn(agent: AgentKind, session: &str) -> Outcome {
    let mut pool = DRIVERS.lock();
    let Some(driver) = pool.get_mut(&agent) else {
        return Outcome::failed("No active ACP session process is running for this turn.");
    };
    let _ = driver.pump(Duration::from_millis(10));
    if driver.cancel(raw_id(agent, session)) {
        Outcome::success("interrupted")
    } else {
        Outcome::failed("No running ACP turn matches this session.")
    }
}

pub fn observed(data: &Path) -> Vec<SessionView> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut pool = DRIVERS.lock();
    let mut out = Vec::new();
    for &agent in CLIENTS {
        if let Some(driver) = pool.get_mut(&agent) {
            let _ = driver.pump(Duration::from_millis(5));
        }
        for (raw, folder) in notes(data, agent).list_with_folders() {
            let running = pool.get(&agent).is_some_and(|driver| driver.turn_running(&raw));
            let status = if running { SessionStatus::Running } else { SessionStatus::Idle };
            let mut row = SessionView::new_base(
                format!("{}:{raw}", agent.cli_arg()),
                agent,
                format!("{} (ACP)", agent.label()),
                Some(folder.to_string_lossy().into_owned()),
                None,
                status,
                String::new(),
                SessionSource::Hook,
                now,
            );
            row.client_surface = Some("cli".into());
            out.push(row);
        }
    }
    out
}

pub(in crate::mcp) fn antigravity_probe_summary() -> Value {
    let ctx = ScanContext::from_env(Vec::new(), chrono::Utc::now().timestamp_millis());
    let mut env = ProbeEnv::from_scan(&ctx);
    env.manual = super::saved("antigravity-cli").map(PathBuf::from);
    let report = probe_agy(&env, &read_version);
    let version = report.command_line.as_ref().and_then(|entry| entry.version.clone());
    let meets = version.as_deref().is_some_and(|v| agy_route::version_at_least(v, agy_route::OLDEST));
    json!({
        "commandLine": report.command_line.as_ref().map(|entry| entry.path.to_string_lossy().into_owned()),
        "version": version,
        "oldestRequired": agy_route::OLDEST,
        "meetsMinimum": meets,
        "hasIdeLauncherOnly": report.command_line.is_none() && report.ide_launcher.is_some(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_ownership_is_isolated_per_acp_client() {
        let temp = crate::test_support::TempDir::new().unwrap();
        let data = temp.path().join("mcp");
        notes(&data, AgentKind::Antigravity).started("s1", Path::new(r"C:\repo")).unwrap();
        notes(&data, AgentKind::GeminiCli).started("g1", Path::new(r"C:\repo2")).unwrap();
        assert!(owns(&data, AgentKind::Antigravity, "antigravity:s1"));
        assert!(!owns(&data, AgentKind::Antigravity, "antigravity:other"));
        assert!(owns(&data, AgentKind::GeminiCli, "gemini_cli:g1"));
        assert!(!owns(&data, AgentKind::GeminiCli, "s1"));
        assert_eq!(send(&data, AgentKind::Antigravity, "antigravity:other", "hi").state, "failed");
    }
}
