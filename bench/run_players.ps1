# Runs one players_run match between the built-in players -A and -B (--cap 600, --save-events 50) and
# copies its output to a log beside the result files under bench\results. -Date is the prefix and -Tag
# an optional suffix of the result file names; -Extra is appended to the players_run command line
# unchanged.
# Requires target\release\players_run.exe (a release build of the bench crate).
# Use: powershell -NoExit -File bench\run_players.ps1 -A tower -B max_damage -Games 10000 [-Seed 17] [-Threads 1]
#      [-Date 2026-11-17] [-Tag SUFFIX] [-Extra "ARGS"]
param(
    [string]$A = "tower",
    [string]$B = "max_damage",
    [int]$Games = 1000,
    [int]$Seed = 17,
    [int]$Threads = 1,
    [string]$Date = "2026-11-17",
    [string]$Tag = "",
    [string]$Extra = ""
)
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$name = "bench\results\$Date-players-run-$A-$B$Tag"
$exe = "target\release\players_run.exe"
$cmd = "$exe --a $A --b $B --games $Games --seed $Seed --threads $Threads --cap 600 --label $A-$B " +
    "--out $name.jsonl --games-out $name-games.jsonl --events-out $name-events.jsonl --save-events 50 $Extra 2>&1"
Write-Output "running: $cmd"
cmd /c $cmd | Tee-Object -FilePath "$name.log"
Write-Output "done: $name.log"
