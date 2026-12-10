param(
    [switch]$Installer,
    [switch]$SignedUpdate,
    [string]$UpdateAssetBaseUrl
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    if ($SignedUpdate) {
        $Installer = $true
        foreach ($name in @("AGENT_HUD_UPDATE_URL", "AGENT_HUD_UPDATE_PUBKEY", "TAURI_SIGNING_PRIVATE_KEY")) {
            if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($name))) {
                throw "Signed updates require $name."
            }
        }
        foreach ($value in @($env:AGENT_HUD_UPDATE_URL, $UpdateAssetBaseUrl)) {
            $uri = $null
            if (-not [uri]::TryCreate($value, [UriKind]::Absolute, [ref]$uri) -or $uri.Scheme -ne 'https' -or $uri.UserInfo) {
                throw "Provide HTTPS URLs for AGENT_HUD_UPDATE_URL and -UpdateAssetBaseUrl."
            }
        }
    } elseif ($env:AGENT_HUD_UPDATE_URL -or $env:AGENT_HUD_UPDATE_PUBKEY) {
        throw "Pass -SignedUpdate when building with update settings."
    }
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
    cargo test --workspace --locked
    if ($LASTEXITCODE -ne 0) { throw "workspace tests failed" }
    cargo clippy --workspace --all-targets --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }

    Write-Host "==> 4/5 Building release workspace & staging bin/..."
    cargo build --release --workspace --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    $binDir = if ($SignedUpdate) { Join-Path $root "target/signed-update-stage" } else { Join-Path $root "bin" }
    New-Item -ItemType Directory -Force -Path $binDir | Out-Null
    Copy-Item -Force "target/release/agent-hud.exe" (Join-Path $binDir "agent-hud.exe")
    Copy-Item -Force "target/release/agent-hud-hook.exe" (Join-Path $binDir "agent-hud-hook.exe")
    & (Join-Path $PSScriptRoot "ensure-webview2-dll.ps1") -Profile release
    if ($LASTEXITCODE -ne 0) { throw "Could not stage the WebView2 loader" }
    Copy-Item -Force "target/release/WebView2Loader.dll" (Join-Path $binDir "WebView2Loader.dll")

    if ($Installer) {
        Write-Host "==> 5/5 Building Windows NSIS installer..."
        $hookResourceDir = Join-Path $root "apps\desktop\src-tauri\resources"
        New-Item -ItemType Directory -Force -Path $hookResourceDir | Out-Null
        foreach ($resource in @("agent-hud-hook.exe", "WebView2Loader.dll")) {
            Copy-Item -Force (Join-Path $binDir $resource) (Join-Path $hookResourceDir $resource)
        }
        Push-Location "apps/desktop"
        try {
            $bundleArgs = @("--ci", "--bundles", "nsis", "--config", "src-tauri/tauri.installer.conf.json")
            if ($SignedUpdate) {
                $updateConfig = Join-Path $binDir 'tauri.updater.conf.json'
                $overrides = @{
                    bundle = @{ createUpdaterArtifacts = $true }
                    plugins = @{ updater = @{ pubkey = $env:AGENT_HUD_UPDATE_PUBKEY.Trim() } }
                }
                [IO.File]::WriteAllText($updateConfig, ($overrides | ConvertTo-Json -Depth 5))
                $bundleArgs += @("--config", $updateConfig)
            }
            npx --yes --package @tauri-apps/cli@2.11.0 tauri bundle @bundleArgs
            if ($LASTEXITCODE -ne 0) { throw "tauri bundle --bundles nsis failed" }
        } finally {
            Pop-Location
        }
        if ($SignedUpdate) {
            & (Join-Path $PSScriptRoot "write-update-manifest.ps1") -BundleDirectory (Join-Path $root "target/release/bundle/nsis") -AssetBaseUrl $UpdateAssetBaseUrl -PublicKey $env:AGENT_HUD_UPDATE_PUBKEY
        }
    } else {
        Write-Host "==> 5/5 Skipping NSIS installer (pass -Installer to build setup exe)."
    }

    Write-Host "Release verification and staging completed."
}
finally {
    Pop-Location
}
