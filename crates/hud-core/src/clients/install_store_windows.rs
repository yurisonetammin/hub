//! The Store (AppX/MSIX) answer and program versions on Windows: each is
//! cached with its own time-to-live, and a probe never blocks the caller —
//! card builds get the last answer while a worker re-asks.
use super::installation::version_in;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const STORE_TTL: Duration = Duration::from_secs(60);
const STORE_WAIT: Duration = Duration::from_secs(6);
const VERSION_WAIT: Duration = Duration::from_secs(4);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static STORE: Mutex<Option<(Instant, Vec<PathBuf>)>> = Mutex::new(None);

/// The `codex.exe` copies inside an OpenAI AppX/MSIX package, newest first.
/// A synchronous call re-asks; otherwise a worker asks while the caller
/// runs with the last answer.
pub fn store_hits(sync: bool) -> Vec<PathBuf> {
    if !sync {
        let fresh = STORE.lock().ok().and_then(|guard| guard.as_ref().and_then(|(at, hits)| at.elapsed().lt(&STORE_TTL).then(|| hits.clone())));
        if let Some(hits) = fresh {
            return hits;
        }
        schedule_store();
        return Vec::new();
    }
    let hits = package_programs();
    if let Ok(mut guard) = STORE.lock() {
        *guard = Some((Instant::now(), hits.clone()));
    }
    hits
}

/// Forgets the Store answer, so the next look asks PowerShell again.
pub fn forget_store() {
    if let Ok(mut guard) = STORE.lock() {
        *guard = None;
    }
}

/// One worker at a time; the empty answer marks a probe as in flight.
fn schedule_store() {
    if let Ok(mut guard) = STORE.lock() {
        if guard.as_ref().is_some_and(|(at, _)| at.elapsed() < STORE_TTL) {
            return;
        }
        *guard = Some((Instant::now(), Vec::new()));
    }
    let _ = std::thread::Builder::new().name("hud-store-probe".into()).spawn(|| {
        let hits = package_programs();
        if let Ok(mut guard) = STORE.lock() {
            *guard = Some((Instant::now(), hits));
        }
    });
}

fn package_programs() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    let Some(powershell) = powershell() else { return Vec::new() };
    let mut child = match std::process::Command::new(powershell)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-AppxPackage -Name OpenAI.* | Sort-Object Version -Descending | Select-Object -ExpandProperty InstallLocation"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Vec::new(),
    };
    let deadline = Instant::now() + STORE_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let mut printed = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut printed);
    }
    printed.lines().filter_map(|line| {
        let folder = PathBuf::from(line.trim());
        folder.is_absolute().then_some(folder)
    }).flat_map(|folder| ["app\\resources\\codex.exe", "resources\\codex.exe"].map(|rel| folder.join(rel)))
    .filter(|path| path.is_file())
    .collect()
}

fn powershell() -> Option<PathBuf> {
    let system = std::env::var_os("SystemRoot")?;
    let powershell = Path::new(&system).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    powershell.is_file().then_some(powershell)
}

/// What `<program> --version` printed, within a short deadline; `None`
/// never says the program is not installed.
pub fn probe_version(path: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let mut child = std::process::Command::new(path)
        .creation_flags(CREATE_NO_WINDOW)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut printed = Vec::new();
    child.stdout.take()?.take(4096).read_to_end(&mut printed).ok()?;
    version_in(&String::from_utf8_lossy(&printed))
}
