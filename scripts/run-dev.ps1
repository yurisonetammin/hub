param(
    [switch]$Release
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$Profile = if ($Release) { "release" } else { "debug" }

Write-Host "[1/4] Building frontend..." -ForegroundColor Cyan
npm --prefix apps/desktop run build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[2/4] Building Rust workspace ($Profile)..." -ForegroundColor Cyan
if ($Release) {
    cargo build --workspace --release
} else {
    cargo build --workspace
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[3/4] Copying WebView2Loader.dll for GNU target..." -ForegroundColor Cyan
& "$PSScriptRoot\ensure-webview2-dll.ps1" -Profile $Profile
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$Exe = Join-Path $RepoRoot "target\$Profile\agent-hud.exe"
Write-Host "[4/4] Launching $Exe ..." -ForegroundColor Green
& $Exe
