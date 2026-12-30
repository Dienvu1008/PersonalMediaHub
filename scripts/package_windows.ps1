# Creates a portable Windows package (zip) from the release build.
# Usage: powershell -File scripts\package_windows.ps1 [-FfmpegDir <folder with ffmpeg.exe and ffprobe.exe>]
# FFmpeg is bundled only when -FfmpegDir is given (see docs/adr/0006 and 0008 for licensing).
param([string]$FfmpegDir = "")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$rel = Join-Path $root 'apps\pmh_app\build\windows\x64\runner\Release'
if (-not (Test-Path (Join-Path $rel 'pmh_app.exe'))) { throw "Release build not found. Run: flutter build windows --release" }

$version = (Select-String -Path (Join-Path $root 'apps\pmh_app\pubspec.yaml') -Pattern '^version:\s*(\S+)').Matches[0].Groups[1].Value
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$stage = Join-Path $dist "PersonalMediaHub-$version-windows-x64"
if (Test-Path $stage) { throw "$stage already exists; move it away first (this script never deletes)." }
Copy-Item $rel $stage -Recurse

if ($FfmpegDir) {
  foreach ($f in 'ffmpeg.exe', 'ffprobe.exe') { Copy-Item (Join-Path $FfmpegDir $f) $stage }
}

@"
Personal Media Hub $version (Windows x64, portable)

Run pmh_app.exe. No installation or administrator rights needed.
Requirements: Windows 10/11 x64 with the Microsoft Edge WebView2 Runtime (preinstalled on Windows 11).
App data: %APPDATA%\com.pmh\pmh_app (database). Downloads: Downloads\PersonalMediaHub by default.
Upgrade: replace this folder with the new version; app data is kept.
Media Studio needs ffmpeg.exe and ffprobe.exe next to pmh_app.exe, on PATH, or in a folder set in Settings.
"@ | Set-Content (Join-Path $stage 'README.txt')

$zip = "$stage.zip"
Compress-Archive -Path $stage -DestinationPath $zip
Get-Item $zip | Select-Object FullName, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
