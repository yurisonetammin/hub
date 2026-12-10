param(
    [ValidateSet("vscode", "insiders", "cursor", "windsurf")]
    [string]$Editor = "vscode"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$SourceDir = Join-Path $RepoRoot "extensions\vscode-bridge"
$EntryJs = Join-Path $SourceDir "out\extension.js"

if (-not (Test-Path $EntryJs)) {
    throw "Missing $EntryJs. Run tsc -p extensions\vscode-bridge\tsconfig.json first."
}

$ExtRoot = switch ($Editor) {
    "insiders" { Join-Path $env:USERPROFILE ".vscode-insiders\extensions" }
    "cursor"   { Join-Path $env:USERPROFILE ".cursor\extensions" }
    "windsurf" { Join-Path $env:USERPROFILE ".windsurf\extensions" }
    default    { Join-Path $env:USERPROFILE ".vscode\extensions" }
}

$DestDir = Join-Path $ExtRoot "agent-hud.vscode-bridge-0.1.0"
New-Item -ItemType Directory -Force -Path (Join-Path $DestDir "out") | Out-Null
Copy-Item -Force (Join-Path $SourceDir "package.json") (Join-Path $DestDir "package.json")
Copy-Item -Force $EntryJs (Join-Path $DestDir "out\extension.js")
if (Test-Path (Join-Path $SourceDir "README.md")) {
    Copy-Item -Force (Join-Path $SourceDir "README.md") (Join-Path $DestDir "README.md")
}

Write-Host "Installed Agent HUD VS Code Bridge -> $DestDir" -ForegroundColor Green
Write-Host "Run 'Developer: Reload Window' in $Editor to activate."
