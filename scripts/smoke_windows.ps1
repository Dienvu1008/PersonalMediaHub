# Launch smoke test for the Windows build: starts the app, checks it stays alive,
# checks the pmh:// registration, and checks that a second launch hands its link to the first and exits.
param([string]$Exe = "apps\pmh_app\build\windows\x64\runner\Debug\pmh_app.exe")
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path $Exe).Path
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:fail++ } }

$p1 = Start-Process $exe -PassThru
Start-Sleep 10
Check 'first instance stays running' (-not $p1.HasExited)
$p1.Refresh()
Check 'window title is set' ($p1.MainWindowTitle -eq 'Personal Media Hub')

$cmd = (Get-ItemProperty 'HKCU:\Software\Classes\pmh\shell\open\command' -ErrorAction SilentlyContinue).'(default)'
Check 'pmh:// scheme registered for current user' ($cmd -like '*pmh_app.exe*%1*')

$p2 = Start-Process $exe -ArgumentList 'pmh://add?url=https%3A%2F%2Fexample.com%2Fa.mp3' -PassThru
$exited = $p2.WaitForExit(15000)
Check 'second instance exits (single instance)' $exited
Start-Sleep 2
Check 'first instance still running after link hand-off' (-not $p1.HasExited)

Get-Process pmh_app -ErrorAction SilentlyContinue | ForEach-Object { $_.Kill() }
if ($fail -gt 0) { exit 1 }
