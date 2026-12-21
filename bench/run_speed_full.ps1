# Measures speed with the full rules, on the same setup as run_milestone.ps1. Output is copied to logs
# under bench\results, and the machine's CPU load is recorded before each run:
#  1. players_run tower vs max_damage with checks off, on one thread and on -Cores threads, in two
#     alternating rounds capped at 20 s a run;
#  2. obs_env --speed: one environment, with and without observations at every decision (alternating
#     inside the run), N = 256 and 4096, observations on 1 thread and on -Cores threads;
#  3. Python: bench\python\pyenv_obs.py on the teams of tools\rig\data\teams.json, run by the
#     interpreter given by -Python (it needs numpy), N = 256 and 4096, the same thread counts.
# Each run lasts well under 10 minutes. -Date is the prefix of the result file names. A .done file is
# written at the end.
# Requires release builds of players_run and obs_env under target\release.
# Use: powershell -File bench\run_speed_full.ps1 -Python PATH [-Cores 24] [-Date 2026-11-18]
param([string]$Python, [int]$Cores = 24, [string]$Date = "2026-11-18")
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$out = "bench\results\$Date-full-speed"
function Load { (Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average }
"start $(Get-Date -Format o) cpu load $(Load) %" | Tee-Object -FilePath "$out.log" -Append
foreach ($round in 1..2) {
    foreach ($t in @(1, $Cores)) {
        $cmd = "target\release\players_run.exe --a tower --b max_damage --games 2000000 --seed $round --threads $t --cap 20 --no-checks --label speed-r$round-t$t --out $out-players.jsonl 2>&1"
        "round $round threads $t cpu load $(Load) %: $cmd" | Tee-Object -FilePath "$out.log" -Append
        cmd /c $cmd | Tee-Object -FilePath "$out.log" -Append
    }
}
foreach ($cfg in @(@(256, 1), @(4096, 1), @(256, $Cores), @(4096, $Cores))) {
    "obs_env n $($cfg[0]) threads $($cfg[1]) cpu load $(Load) %" | Tee-Object -FilePath "$out.log" -Append
    cmd /c "target\release\obs_env.exe --speed --n $($cfg[0]) --threads $($cfg[1]) --secs 24 --rounds 6 --out $out-rust.jsonl 2>&1" | Tee-Object -FilePath "$out.log" -Append
}
$env:PYTHONPATH = Join-Path $repo "python"
$env:PYTHONDONTWRITEBYTECODE = "1"
"python cpu load $(Load) %" | Tee-Object -FilePath "$out.log" -Append
& $Python "bench\python\pyenv_obs.py" "tools\rig\data\teams.json" --secs 24 --rounds 6 --games "256,4096" --threads "1,$Cores" --out "$out-python.jsonl" 2>&1 | Tee-Object -FilePath "$out.log" -Append
"end $(Get-Date -Format o) cpu load $(Load) %" | Tee-Object -FilePath "$out.log" -Append
Set-Content -Path "$out.done" -Value (Get-Date -Format o)
