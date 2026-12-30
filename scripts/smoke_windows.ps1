# Launch smoke test for the Windows build: starts the app, checks it stays alive,
# checks the pmh:// registration, and checks that a second launch hands its link to the first and exits.
param([string]$Exe = "apps\pmh_app\build\windows\x64\runner\Debug\pmh_app.exe")
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path $Exe).Path
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:fail++ } }

# A still-closing previous instance would receive our launch; wait until none is left.
Get-Process pmh_app -ErrorAction SilentlyContinue | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue
$p1 = Start-Process $exe -PassThru
$title = ''
$sw = [Diagnostics.Stopwatch]::StartNew()
while ($sw.Elapsed.TotalSeconds -lt 15 -and -not $p1.HasExited) { $p1.Refresh(); $title = $p1.MainWindowTitle; if ($title) { break }; Start-Sleep -Milliseconds 250 }
$shownAfter = $sw.Elapsed.TotalSeconds
Start-Sleep 3
Check 'first instance stays running' (-not $p1.HasExited)
Check ('window shown with title within 15 s ({0:N1} s)' -f $shownAfter) ($title -eq 'Personal Media Hub')

$cmd = (Get-ItemProperty 'HKCU:\Software\Classes\pmh\shell\open\command' -ErrorAction SilentlyContinue).'(default)'
Check 'pmh:// scheme registered for current user' ($cmd -like '*pmh_app.exe*%1*')

$p2 = Start-Process $exe -ArgumentList 'pmh://add?url=https%3A%2F%2Fexample.com%2Fa.mp3' -PassThru
$exited = $p2.WaitForExit(15000)
Check 'second instance exits (single instance)' $exited
Start-Sleep 2
Check 'first instance still running after link hand-off' (-not $p1.HasExited)

Get-Process pmh_app -ErrorAction SilentlyContinue | ForEach-Object { $_.Kill(); $_.WaitForExit(10000) | Out-Null }
if ($fail -gt 0) { exit 1 }
