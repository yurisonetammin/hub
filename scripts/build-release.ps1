param(
    [switch]$Installer
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    Write-Host "==> 1/5 Checking platform boundary, i18n, and file sizes..."
    node scripts/check-platform-boundary.mjs
    if ($LASTEXITCODE -ne 0) { throw "check-platform-boundary failed" }
    node scripts/check-i18n.mjs
    if ($LASTEXITCODE -ne 0) { throw "check-i18n failed" }
    node scripts/check-file-size.mjs
    if ($LASTEXITCODE -ne 0) { throw "check-file-size failed" }

    Write-Host "==> 2/5 Building frontend (TypeScript + Vite)..."
    Push-Location "apps/desktop"
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "frontend build failed" }
    Pop-Location

    Write-Host "==> 3/5 Running Rust workspace tests & clippy..."
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "workspace tests failed" }
    cargo clippy --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }

    Write-Host "==> 4/5 Building release workspace & staging bin/..."
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $binDir = Join-Path $root "bin"
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    Copy-Item -Force "target/release/agent-hud.exe" (Join-Path $binDir "agent-hud.exe")
    Copy-Item -Force "target/release/agent-hud-hook.exe" (Join-Path $binDir "agent-hud-hook.exe")
    if (Test-Path "target/release/WebView2Loader.dll") {
        Copy-Item -Force "target/release/WebView2Loader.dll" (Join-Path $binDir "WebView2Loader.dll")
    }

    if ($Installer) {
        Write-Host "==> 5/5 Building Windows NSIS installer..."
        Push-Location "apps/desktop"
        npx tauri build --bundles nsis
        if ($LASTEXITCODE -ne 0) { throw "tauri build --bundles nsis failed" }
        Pop-Location
    } else {
        Write-Host "==> 5/5 Skipping NSIS installer (pass -Installer to build setup exe)."
    }

    Write-Host "Release verification and staging completed."
}
finally {
    Pop-Location
}
