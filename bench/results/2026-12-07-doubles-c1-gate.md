# Doubles plan, phase C1: decisions per seat, gate run

Branch `doubles-c1` on top of commit `1e8ed7e` (the C0 baseline, `2026-12-07-doubles-c0-baseline.md`), a
release build of the working tree. Development desktop, 32 logical processors, other work running on it at the
same time (speeds below are not a speed baseline). Commands from the repository root after
`source tools/build/env.sh`; `R = target/release`, `POOL = python/champions_gym/data/teams_doubles.json`,
`RIG = tools/rig/data/doubles/teams.json`, `COV = tools/rig/data/doubles/coverage_teams.json`.

The seeds of the per-seat checks below were chosen for this run and were not used while the code was written.

## What must be unchanged

| What | Result |
|---|---|
| Singles reference lines (the four `players_run` commands of the C0 record) | every field equal to C0 except the timing fields (`a_us_per_decision`, `battles_per_s`, `decisions_per_s`, `wall_s`) |
| Doubles per-position lines (the six `doubles_run` commands of the C0 record) | identical lines (win rates, turns, refusals, auto, steps) |
| Doubles tapes (`python tools/rig/doubles_unpack.py`, then `R/rig_doubles.exe target/doubles-<set> --quiet`) | 2,137 / 2,137 tapes and 33,691 / 33,691 steps identical, all six sets |

## Tests

| What | Command | Result | At C0 |
|---|---|---|---|
| Rust | `cargo test --offline --release --workspace --no-fail-fast` | 129 test binaries, 929 passed, 1 failed, 4 ignored (16 minutes) | 127 test binaries, 908 passed, 1 failed, 4 ignored |
| Python, with numpy | `python -m pytest -p no:cacheprovider -q python/tests` (`PYTHONPATH=python`) | 208 passed, 2 failed (12 minutes) | 195 passed, 2 failed |
| Python, the new file as a plain script | `python python/tests/test_doubles_seat.py` | 13 of 13 pass | |

The two Python failures are the two of the baseline (C0-F2 `test_neural.py::test_every_fallback_path`, C0-F3
`test_restore.py::test_repeated_and_errors`), with the same messages. The one Rust failure is the one of the baseline (C0-F1
`env/tests/scorer_budget.rs::the_notes_say_so`, `dropped_level_2` where the test expects `pruned_level_2`).
`rig/tests/doubles_tapes.rs` replayed the unpacked tapes in this run (C0-F4 does not apply here).

New tests: `env/tests/doubles_seat.rs` (12), `python/tests/test_doubles_seat.py` (13), unit tests in
`players/src/doubles/layout.rs` (5) and `env/src/doubles/mod.rs` (4). No existing test file was changed.

## The pair mask against the engine, and identity with the per-position mode (`doubles_seat_check`)

The tool replays every game on the bare engine. At every decision of a seat it asks the engine about all 2,025
pairs (`State::accepts_doubles`) and compares with the pair mask; two pairs that are the same choice for the
engine count as aliases. It also plays a per-position environment with the same preview picks and the same
single actions and compares state, rows and results with the per-seat environment. It exits 1 if any count
marked "must be 0" is not 0.

| Run | Games | Pairs checked | Result |
|---|---|---|---|
| `--games 10000 --seed 20261207 --threads 8 --teams POOL` | 10,005 | 475,755,525 | PASS |
| `--games 10000 --seed 20261208 --threads 8 --teams RIG` | 10,004 | 592,438,050 | PASS |
| `--games 10000 --seed 20261209 --threads 8 --teams COV` | 10,003 | 552,322,800 | PASS |
| `--games 5000 --seed 515 --threads 8 --teams POOL --picker tower,max_damage` | 5,009 | 213,965,550 | PASS |
| `--games 3000 --seed 4242 --teams POOL`, `--threads 1` and `--threads 8` | 3,000 each | | PASS, the two outputs identical |

In every run: mask mismatches 0, state mismatches 0, rows mismatches 0, result mismatches 0, refusals 0 in
both environments, preview decisions seen 0, actions outside the mask 0, engine problems 0 (panic,
unimplemented, engine error), games that ended before any asked decision 0, every asked game compared.

What the decisions of the three 10,000-game runs contained:

| | POOL | RIG | COV |
|---|---|---|---|
| Turn decisions | 196,358 | 257,920 | 238,674 |
| Replace at end of turn | 32,826 | 33,286 | 32,736 |
| Replace in the middle of a turn | 5,757 | 1,356 | 1,342 |
| Mid-turn steps with both seats asked | 1 | 1 | 1 |
| Revival Blessing | 23 | 0 | 0 |
| Locked into a move | 1,319 | 14,794 | 15,176 |
| Recharging or forced | 461 | 6,507 | 5,467 |
| Struggle | 819 | 117 | 495 |
| Mega offered | 28,926 | 21,616 | 20,173 |
| Commander | 4,647 | 0 | 4,702 |
| Hidden trap | 1,011 | 1,205 | 1,795 |
| Hidden Imprison | 72 | 7 | 33 |
| Seats asked / filled without asking | 218,814 / 16,127 | 276,480 / 16,082 | 255,533 / 17,219 |

## Built-in players per seat against the C0 figures (`doubles_run --per-seat`, 20,000 games each)

A per-seat run is two environments of the same seed, A in seat 0 of one and seat 1 of the other. The margin
between two runs of 20,000 games is 1.0 point (95%).

| Run | Per seat | Per position (C0) |
|---|---|---|
| tower vs max_damage, rig pool, seed 1 | A 57.4% (seat 0 57.0%, seat 1 57.8%), steps 177723 | 57.6% |
| tower vs max_damage, `--teams POOL`, seed 1 | A 56.1% (seat 0 55.6%, seat 1 56.7%), steps 150151 | 56.0% |
| the same, 1 thread | identical line | |
| tower vs max_damage, `--teams POOL`, seed 2 | A 56.2% (seat 0 56.4%, seat 1 56.0%), steps 150299 | 55.4% |
| tower vs max_damage, `--teams POOL`, seed 1, `--picker random` | A 56.8% (seat 0 57.4%, seat 1 56.1%), steps 159372 | |
| tower vs random, `--teams POOL`, seed 1 | A 98.8%, steps 151166 | 98.8% |
| max_damage vs random, `--teams POOL`, seed 1 | A 98.1%, steps 138265 | 98.1% |

In every per-seat run: truncated 0, refusals 0, unasked 0, no panic, engine error or not-implemented stop.
Every difference from C0 is inside the margin.

## Done-when of C1 against these results

| Condition of the plan | Evidence |
|---|---|
| Every pair of the mask is accepted by the engine and no other is, over many positions (replaces and Revival Blessing included) | 1.83 billion pairs over 35,021 games on three pools, 0 mismatches; the kinds in the table above |
| Seeded games identical to the per-position mode where that mode had no refusal | every game compared, 0 state, rows or result mismatches, 0 refusals |
| Tower against max damage inside the margin of today's figure | 57.4 / 56.1 / 56.2 against 57.6 / 56.0 / 55.4 |
| Random play never leaves the mask | actions outside the mask 0 |
| No preview decision reaches the caller | preview decisions seen 0 |
| Snapshot, fork and restore still work | the snapshot and restore tests of `env/tests/doubles_seat.rs` and `python/tests/test_doubles_seat.py`; the existing doubles snapshot tests unchanged and passing |

## The check tool checked (a mask broken on purpose)

`doubles_seat_check --games 2000 --seed 99 --threads 8 --teams POOL` on a build with one line of
`players/src/doubles/layout.rs` changed, then the line restored and everything rebuilt:

| Change | Result |
|---|---|
| The right position's mask ignores the left's choice (mask too wide) | FAIL, exit 1: mask mismatches 54,738, state mismatches 741, rows mismatches 292, asked games not compared 741 |
| The left position may never pass in a replace (mask too narrow) | FAIL, exit 1: mask mismatches 363 |
| Restored | PASS; the 10,000-game POOL check, the per-seat and per-position lines of seed 1 give the output of the gate run again; `doubles_seat` 12 passed, `test_doubles_seat.py` 13 passed |

After the code review the tool also fails when an asked game is not compared with the per-position
environment ("asked games not compared", must be 0). The four checks of the table above were run again with
that build: the same output, PASS.

## C0-F1 again

`cargo test --offline --release -p env --test scorer_budget`, run alone with the machine at 12% load: 7 passed,
1 failed (`the_notes_say_so`, the same assertion). It has now failed in four runs of four (the baseline's full
run and single run, this branch's full run and single run), so a busy machine does not explain it. The test and
the code it tests are singles code that this branch does not touch.

## Speed (C1-F1, not a condition of C1)

Tower against max damage, `--teams POOL`, seed 1, built-in players, same machine and minute. `doubles_run
--per-seat` splits its slots between two environments, so the fair comparison is per environment.

| Slots per environment | Per position, battles/s | Per seat, battles/s | Difference |
|---|---|---|---|
| 1 thread, 20,000 games (1,024 and 2 x 512 slots) | 2,403 | 2,267 | -6% |
| 16 threads, 128 | 13,534 | 12,997 | -4% |
| 16 threads, 256 | 20,252 | 17,338 | -14% |
| 16 threads, 512 | 24,931 | 20,797 | -17% |

Single short runs of 100,000 games (20,000 at 1 thread), not a speed baseline. With 200,000 games and the
tool's default slots (1,024 per position, 2 x 512 per seat): 28,183 against 20,776 battles/s, two runs each
within 2%. Steps per game are the same in both modes (7.36 against 7.36).
