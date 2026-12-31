# Starts the release build on a clean machine (GitHub's runner): its window must open and
# stay, and a second copy must hand over to the first. Not for a PC that uses CloudTide.
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "This replaces CloudTide's settings; run it only on a build machine" }
Add-Type @"
using System; using System.Runtime.InteropServices;
public struct Box { public int L, T, R, B; }
public static class Win {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Box r);
}
"@
$dir = Join-Path $env:APPDATA "CloudTide"
New-Item -ItemType Directory -Force $dir | Out-Null
# Settings as 0.1 wrote them, with a theme that no longer exists.
'{"setup_done":true,"theme":"fusion","side_icons":"big","lang":"tr"}' | Set-Content (Join-Path $dir "config.json") -Encoding ascii
$exe = Join-Path (Split-Path $PSScriptRoot -Parent) "target\release\cloudtide-app.exe"
$p = Start-Process $exe -PassThru
Start-Sleep 12
$p.Refresh()
if ($p.HasExited) { throw "CloudTide ended with code $($p.ExitCode)" }
$box = New-Object Box
[void][Win]::GetWindowRect($p.MainWindowHandle, [ref]$box)
$size = "$($box.R - $box.L) x $($box.B - $box.T)"
# An error message is a window too, but a small one.
if (($box.B - $box.T) -lt 500) { throw "No CloudTide window (found: '$($p.MainWindowTitle)', $size)" }
$second = Start-Process $exe -PassThru
if (-not $second.WaitForExit(5000)) { throw "A second copy kept running" }
if ($p.HasExited) { throw "The first copy ended when a second one started" }
Write-Output "::notice::Window $size, memory $([int]($p.WorkingSet64 / 1MB)) MB"
Stop-Process $p
