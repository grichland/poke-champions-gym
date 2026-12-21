# Runs on the second build machine over ssh: opens a visible PowerShell window in the logged-in user's
# session that runs one repo script under Git Bash and writes its output to a log. Needs that user logged
# in. One job at a time.
# Needs LAPTOP_ROOT (the folder on that machine holding champions-gym) and LAPTOP_UI_USER (MACHINE\name of
# that user).
param([Parameter(Mandatory)][string]$Script, [string]$ScriptArgs = '', [Parameter(Mandatory)][string]$Log,
      [string]$Name = 'champions-gym')
if (-not $env:LAPTOP_ROOT -or -not $env:LAPTOP_UI_USER) { throw 'set LAPTOP_ROOT and LAPTOP_UI_USER' }
$repo = Join-Path $env:LAPTOP_ROOT 'champions-gym'
$bashRepo = '/' + $repo.Substring(0, 1).ToLower() + ($repo.Substring(2) -replace '\\', '/')
$old = Get-ScheduledTask -TaskName $Name -ErrorAction SilentlyContinue
if ($old -and $old.State -eq 'Running') { throw "task $Name is still running: close its window first" }
$bash = 'C:\Program Files\Git\bin\bash.exe'
$cmd = "`$host.UI.RawUI.WindowTitle = '$Name'; & '$bash' -lc 'cd $bashRepo && bash $Script $ScriptArgs' 2>&1 | Tee-Object -FilePath '$Log'"
$arg = "-NoExit -ExecutionPolicy Bypass -Command `"$cmd`""
$a = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument $arg -WorkingDirectory $repo
$p = New-ScheduledTaskPrincipal -UserId $env:LAPTOP_UI_USER -LogonType Interactive -RunLevel Limited
$s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::FromMinutes(15)) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName $Name -Action $a -Principal $p -Settings $s -Force | Out-Null
Start-ScheduledTask -TaskName $Name
Start-Sleep 2
Get-ScheduledTask -TaskName $Name | Select-Object TaskName, State
