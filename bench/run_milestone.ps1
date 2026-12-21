# Runs the full-rules comparison of the built-in players with players_run, every check on: tower vs
# max_damage (10,000 games, 5,000 per seat assignment), tower vs random and max_damage vs random (2,000
# games each). Each run is capped at 590 s (--cap 590) and its output is copied to a log under
# bench\results. -Date is the prefix of the result file names. A .done file is written when all three
# runs have finished.
# Requires target\release\players_run.exe (a release build of the bench crate).
# Use: powershell -File bench\run_milestone.ps1 [-Threads 24] [-Seed 18] [-Date 2026-11-18]
param([int]$Threads = 24, [int]$Seed = 18, [string]$Date = "2026-11-18")
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$exe = "target\release\players_run.exe"
foreach ($run in @(@("tower", "max_damage", 10000), @("tower", "random", 2000), @("max_damage", "random", 2000))) {
    $a, $b, $n = $run
    $name = "bench\results\$Date-full-milestone-$a-$b"
    $cmd = "$exe --a $a --b $b --games $n --seed $Seed --threads $Threads --cap 590 --label full-$a-$b " +
        "--out $name.jsonl --games-out $name-games.jsonl --events-out $name-events.jsonl --save-events 20 2>&1"
    Write-Output "running: $cmd"
    cmd /c $cmd | Tee-Object -FilePath "$name.log"
}
Set-Content -Path "bench\results\$Date-full-milestone.done" -Value (Get-Date -Format o)
