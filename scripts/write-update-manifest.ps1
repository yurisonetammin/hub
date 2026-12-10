param(
    [Parameter(Mandatory)][string]$BundleDirectory,
    [Parameter(Mandatory)][uri]$AssetBaseUrl,
    [Parameter(Mandatory)][string]$PublicKey
)

$ErrorActionPreference = "Stop"
if ($AssetBaseUrl.Scheme -ne 'https' -or $AssetBaseUrl.UserInfo -or $AssetBaseUrl.Query -or $AssetBaseUrl.Fragment) {
    throw "Use an HTTPS release asset directory URL."
}
$root = Split-Path -Parent $PSScriptRoot
$config = Get-Content (Join-Path $root "apps/desktop/src-tauri/tauri.conf.json") -Raw | ConvertFrom-Json
$version = [string]$config.version
$arch = switch ((rustc -vV | Select-String '^host:').Line) {
    { $_ -match '^host: x86_64-' } { 'x86_64'; break }
    { $_ -match '^host: aarch64-' } { 'aarch64'; break }
    { $_ -match '^host: i686-' } { 'i686'; break }
    default { throw "Unsupported installer target." }
}
$bundleArch = switch ($arch) { x86_64 { 'x64' } aarch64 { 'arm64' } i686 { 'x86' } }
$installers = @(Get-ChildItem -LiteralPath $BundleDirectory -File -Filter "*_${version}_${bundleArch}*-setup.exe")
if ($installers.Count -ne 1) { throw "Expected exactly one installer for Agent HUD $version ($arch)." }
$installer = $installers[0]
$signature = (Get-Content -LiteralPath ($installer.FullName + '.sig') -Raw).Trim()
if (-not $signature) { throw "The installer signature is empty." }
function Get-MinisignKeyId([string]$record) {
    $text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($record.Trim()))
    $lines = $text -split '\r?\n'
    if ($lines.Length -lt 2) { throw "Invalid Tauri signing record." }
    $raw = [Convert]::FromBase64String($lines[1])
    if ($raw.Length -lt 10) { throw "Invalid Minisign key metadata." }
    return [Convert]::ToBase64String($raw, 2, 8)
}
if ((Get-MinisignKeyId $signature) -cne (Get-MinisignKeyId $PublicKey)) {
    throw "The installer signature does not match the configured verification key."
}
$assetUrl = $AssetBaseUrl.AbsoluteUri.TrimEnd('/') + '/' + [uri]::EscapeDataString($installer.Name)
$manifest = @{
    version = $version
    pub_date = [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{ "windows-$arch" = @{ signature = $signature; url = $assetUrl } }
}
$path = Join-Path $BundleDirectory 'latest.json'
[IO.File]::WriteAllText($path, ($manifest | ConvertTo-Json -Depth 5))
Write-Host "Signed release files: $($installer.Name), $($installer.Name).sig, latest.json"
