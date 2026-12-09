# Doubles plan, phase C0: baseline at 0.9.0.dev16

Commit `1e8ed7e` (0.9.0.dev16 plus `docs/doubles-plan.md` and `docs/doubles-interface.md`), clean tree, a fresh
release build. Development desktop, 32 logical processors, other work running on it at the same time (speeds
below are not a speed baseline). Commands from the repository root after `source tools/build/env.sh`;
`R = target/release`, `POOL = python/champions_gym/data/teams_doubles.json` (the shipped doubles pool).

## Tests

| What | Command | Result |
|---|---|---|
| Rust | `cargo test --offline --release --workspace --no-fail-fast` | 127 test binaries, 908 passed, 1 failed, 4 ignored (31 minutes) |
| Python, with numpy | `python -m pytest -p no:cacheprovider -q python/tests` (`PYTHONPATH=python`) | 195 passed, 2 failed (12 minutes) |
| Python, without numpy, as plain scripts | each `python/tests/test_*.py` | 20 of 24 files pass; `test_neural`, `test_request_o`, `test_restore`, `test_scorer` fail (three of them on slicing arrays, which needs numpy) |

Failures at this commit, before any doubles change (C0-F ids):

- C0-F1 `env/tests/scorer_budget.rs::the_notes_say_so`: `budget.cut` is `dropped_level_2`, the test expects
  `pruned_level_2`. Failed in the full run and again run alone (`cargo test -p env --test scorer_budget`). The
  test's own comment says the first decision's predicted time is near the budget on a busy machine.
- C0-F2 `python/tests/test_neural.py::test_every_fallback_path`: `assert 3 == 6` (with numpy).
- C0-F3 `python/tests/test_restore.py::test_repeated_and_errors`: `KeyError: 'moves'` (with and without numpy).
- C0-F4 `rig/tests/doubles_tapes.rs` passes without replaying anything when the tapes are not unpacked
  (`python tools/rig/doubles_unpack.py` first). In the full run above it had nothing to replay; the tapes were
  replayed with the harness below.

## Singles reference lines (`players_run`)

| Run | Result |
|---|---|
| `--a tower --b max_damage --games 20000 --seed 8001 --threads 24 --cap 300 --replace-after-rows` | A 50.7% (seat 0 50.3%, seat 1 51.0%), turns mean 6.1 max 81, truncated 0, refusals 0, anomalies 0, steps 190030 |
| the same without `--replace-after-rows` | A 50.7% (seat 0 50.0%, seat 1 51.4%), turns mean 6.1 max 81, truncated 0, refusals 35, anomalies 0, steps 190361 |
| `--a pilot_stall --b tower --games 2000 --seed 7001 --threads 16` | A 63.2% (seat 0 63.1%, seat 1 63.4%), turns mean 8.2 max 84, refusals 3, anomalies 0, steps 22914 |
| `--a lookahead --b tower --games 1000 --seed 4411 --threads 16` | A 65.6% (seat 0 64.0%, seat 1 67.2%), turns mean 7.1 max 28, refusals 0, anomalies 0, steps 10387 |

## Doubles, per position (`doubles_run`, 20,000 games each, `--problems`)

| Run | Result |
|---|---|
| tower vs max_damage, rig pool (`tools/rig/data/doubles/teams.json`), seed 1, 16 threads | A 57.6% (seat 0 57.4%, seat 1 57.9%), turns mean 5.9 max 25, truncated 0, refusals 11, auto 63312, steps 177003 |
| tower vs max_damage, `--teams POOL`, seed 1, 16 threads | A 56.0% (seat 0 55.6%, seat 1 56.5%), turns mean 4.7 max 27, truncated 0, refusals 20, auto 36629, steps 149950 |
| the same, 1 thread | identical line (56.0%, steps 149950) |
| tower vs max_damage, `--teams POOL`, seed 2, 16 threads | A 55.4% (seat 0 56.2%, seat 1 54.7%), turns mean 4.7 max 48, truncated 0, refusals 17, auto 36698, steps 150024 |
| tower vs random, `--teams POOL`, seed 1 | A 98.8%, turns mean 5.1 max 30, truncated 0, refusals 45, steps 151010 |
| max_damage vs random, `--teams POOL`, seed 1 | A 98.1%, turns mean 4.5 max 34, truncated 0, refusals 65, steps 137590 |

No game was truncated; no panic, engine error or not-implemented stop in any run. One run's margin at 20,000
games is about 0.7 points (95%); two runs differ by less than 1.0 point 95% of the time.

## Doubles tapes (`python tools/rig/doubles_unpack.py`, then `R/rig_doubles.exe target/doubles-<set> --quiet`)

| Set | Tapes identical | Steps identical |
|---|---|---|
| `tapes` | 200 / 200 | 2590 / 2590 |
| `tapes-doubles-pool` | 400 / 400 | 7070 / 7070 |
| `tapes-scenarios` | 37 / 37 | 69 / 69 |
| `heldout-a-ladder` | 500 / 500 | 7040 / 7040 |
| `heldout-a-pool` | 500 / 500 | 8889 / 8889 |
| `tapes-regmd-pool` | 500 / 500 | 8033 / 8033 |
| all | 2,137 / 2,137 | 33,691 / 33,691 |
