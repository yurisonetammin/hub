use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

static PACKAGE: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
const REFRESH_AFTER: Duration = Duration::from_secs(30);

pub(super) fn executable() -> Option<PathBuf> {
    let mut cache = PACKAGE.lock().ok()?;
    if let Some((_, path)) = cache
        .as_ref()
        .filter(|(checked, _)| checked.elapsed() < REFRESH_AFTER)
    {
        if path.as_ref().is_none_or(|candidate| candidate.is_file()) {
            return path.clone();
        }
    }
    let path = package_executable();
    *cache = Some((Instant::now(), path.clone()));
    path
}

fn package_executable() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot")?;
    let powershell = Path::new(&system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let output = std::process::Command::new(powershell).creation_flags(0x0800_0000)
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-AppxPackage -Name OpenAI.Codex | Sort-Object Version -Descending | Select-Object -ExpandProperty InstallLocation"])
        .output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout)
        .ok()?
        .lines()
        .map(|line| PathBuf::from(line.trim()))
        .filter(|path| path.is_absolute())
        .flat_map(|path| {
            [
                path.join("app/resources/codex.exe"),
                path.join("resources/codex.exe"),
            ]
        })
        .find(|path| path.is_file())
}
