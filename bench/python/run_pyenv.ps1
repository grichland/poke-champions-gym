# Runs pyenv_play.py on the rig teams with the given Python interpreter, which needs numpy. The
# results are appended to -Out and the console output is copied to a .log file beside it.
# Use: powershell -File bench\python\run_pyenv.ps1 -Python PATH -Out FILE [-Secs 30]
param([string]$Python, [string]$Out, [double]$Secs = 30)
$repo = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$env:PYTHONPATH = Join-Path $repo "python"
$env:PYTHONDONTWRITEBYTECODE = "1"
Set-Location $repo
$log = [IO.Path]::ChangeExtension($Out, ".log")
& $Python (Join-Path $repo "bench\python\pyenv_play.py") (Join-Path $repo "tools\rig\data\teams.json") --secs $Secs --out $Out 2>&1 | Tee-Object -FilePath $log
