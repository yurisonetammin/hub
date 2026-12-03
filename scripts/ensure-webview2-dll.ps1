param(
    [ValidateSet("debug", "release")]
    [string]$Profile = "debug"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$TargetDir = Join-Path $RepoRoot "target\$Profile"
$BuildDir = Join-Path $TargetDir "build"

if (-not (Test-Path $BuildDir)) {
    Write-Host "Build directory not found: $BuildDir" -ForegroundColor Yellow
    exit 0
}

$Candidates = Get-ChildItem -Path $BuildDir -Recurse -Filter "WebView2Loader.dll" -ErrorAction SilentlyContinue |
    Sort-Object {
        if ($_.FullName -match "\\x64\\") { 0 }
        elseif ($_.FullName -match "\\x86\\") { 2 }
        else { 1 }
    }

$Dll = $Candidates | Select-Object -First 1
if (-not $Dll) {
    Write-Warning "WebView2Loader.dll not found under $BuildDir"
    exit 1
}

$Dest = Join-Path $TargetDir "WebView2Loader.dll"
Copy-Item -Path $Dll.FullName -Destination $Dest -Force
Write-Host "Copied WebView2Loader.dll -> $Dest (from $($Dll.FullName))" -ForegroundColor Green
exit 0
