# Runs the Python tests with the given interpreter (plain-script mode, or pytest when -Pytest), teeing to a log.
param([string]$Python = "C:\Program Files\Python312\python.exe", [string]$Log = "", [switch]$Pytest)
$repo = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$env:PYTHONPATH = Join-Path $repo "python"
$env:PYTHONDONTWRITEBYTECODE = "1"
$tests = @((Join-Path $repo "python\tests\test_env.py"), (Join-Path $repo "python\tests\test_battle_view.py"), (Join-Path $repo "python\tests\test_obs.py"), (Join-Path $repo "python\tests\test_teams_builtin.py"), (Join-Path $repo "python\tests\test_live.py"), (Join-Path $repo "python\tests\test_lookahead.py"), (Join-Path $repo "python\tests\test_masks.py"), (Join-Path $repo "python\tests\test_restore.py"), (Join-Path $repo "python\tests\test_oracle.py"), (Join-Path $repo "python\tests\test_pilots.py"), (Join-Path $repo "python\tests\test_builtin_subset.py"), (Join-Path $repo "python\tests\test_game_views.py"), (Join-Path $repo "python\tests\test_game_from_battle.py"), (Join-Path $repo "python\tests\test_neural.py"), (Join-Path $repo "python\tests\test_rulesets.py"), (Join-Path $repo "python\tests\test_doubles_env.py"), (Join-Path $repo "python\tests\test_doubles_obs.py"), (Join-Path $repo "python\tests\test_doubles_players.py"), (Join-Path $repo "python\tests\test_doubles_snapshot.py"), (Join-Path $repo "python\tests\test_doubles_seat.py"), (Join-Path $repo "python\tests\test_doubles_open.py"), (Join-Path $repo "python\tests\test_doubles_collect_speed.py"), (Join-Path $repo "python\tests\test_doubles_expand.py"), (Join-Path $repo "python\tests\test_scorer.py"), (Join-Path $repo "python\tests\test_tune_lookahead.py"), (Join-Path $repo "python\tests\test_dated_teams.py"), (Join-Path $repo "python\tests\test_check_export.py"), (Join-Path $repo "python\tests\test_request_o.py"))
if ($Log -eq "") { $Log = Join-Path $repo "bench\results\pytests.log" }
Set-Location $repo
if ($Pytest) {
    & $Python -m pytest -p no:cacheprovider -v @tests 2>&1 | Tee-Object -FilePath $Log
} else {
    $tests | ForEach-Object { & $Python $_ 2>&1 } | Tee-Object -FilePath $Log
}
