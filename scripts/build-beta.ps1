# Builds a beta installer stamped with the build time and puts it in its own folder:
#   dist\CloudTide_0.2b_<yyyyMMdd-HHmm>\CloudTide_0.2b_<yyyyMMdd-HHmm>_x64-setup.exe (+ .sig)
# The app version becomes 0.2.0-beta.<yyyyMMddHHmm>; the app shows it as "0.2b · date time"
# and the updater sees each newer build as newer.
# Signing key: %USERPROFILE%\.tauri\cloudtide.key (or TAURI_SIGNING_PRIVATE_KEY already set).
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$now = Get-Date
$version = "0.2.0-beta." + $now.ToString("yyyyMMddHHmm")
$name = "CloudTide_0.2b_" + $now.ToString("yyyyMMdd-HHmm")

$key = Join-Path $env:USERPROFILE ".tauri\cloudtide.key"
if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and (Test-Path $key)) {
    $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $key -Raw
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
}

$conf = Join-Path $env:TEMP "cloudtide-version.json"
'{"version":"' + $version + '"}' | Set-Content $conf -Encoding ascii
Push-Location (Join-Path $root "crates\cloudtide-app")
try {
    $env:TAURI_CONFIG = Get-Content $conf -Raw # build.rs takes the version from it
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    npx.cmd --yes "@tauri-apps/cli@2.13.1" bundle --config $conf
    if ($LASTEXITCODE -ne 0) { throw "tauri bundle failed" }
} finally {
    Pop-Location
    Remove-Item Env:TAURI_CONFIG -ErrorAction SilentlyContinue
    Remove-Item $conf -ErrorAction SilentlyContinue
}

$nsis = Join-Path $root "target\release\bundle\nsis"
$setup = Get-ChildItem $nsis -Filter "*$version*_x64-setup.exe" | Select-Object -First 1
if (-not $setup) { throw "installer for $version not found in $nsis" }
$out = Join-Path $root "dist\$name"
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item $setup.FullName (Join-Path $out "${name}_x64-setup.exe")
if (Test-Path "$($setup.FullName).sig") { Copy-Item "$($setup.FullName).sig" (Join-Path $out "${name}_x64-setup.exe.sig") }
Write-Output "Ready: $out"
