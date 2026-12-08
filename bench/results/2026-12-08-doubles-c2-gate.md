# Doubles plan, phase C2: the open observation per seat, gate run

Branch `doubles-c1` on top of commit `1e8ed7e`, the working tree with phase C1 (`2026-12-07-doubles-c1-gate.md`)
and this phase. A release build. Development desktop, 32 logical processors, other work running on it at the
same time (speeds below are not a speed baseline). Commands from the repository root after
`source tools/build/env.sh`; `R = target/release`, `POOL = python/champions_gym/data/teams_doubles.json`,
`RIG = tools/rig/data/doubles/teams.json`, `COV = tools/rig/data/doubles/coverage_teams.json`.

The phase adds `env.observe_open(seat=None, out=None)` on a per-seat environment (interface D1, section 3):
both team sheets in full, the other side's choice of four only as far as it has been seen. Contract:
`contracts/MODEL-DOUBLES-OPEN.md`; spec hash `c03c82ecd69f2b73`.

## What must be unchanged

| What | Result |
|---|---|
| Singles reference lines (the four `players_run` commands of the C0 record) | every field equal to C0 except the timing fields |
| Doubles per-position lines (the six `doubles_run` commands of the C0 record) | identical lines |
| Doubles per-seat lines (the seven `doubles_run --per-seat` commands of the C1 record) | identical lines |
| Doubles tapes (`rig_doubles` on the six unpacked sets) | 2,137 / 2,137 tapes and 33,691 / 33,691 steps identical |
| `doubles_seat_check` (the six runs of the C1 record, same seeds) | identical output: every count of the C1 table, PASS |
| Per-position observation arrays at 1 and 8 threads (`env --test doubles_obs`) | hash `2544e73800fadfa1`, the value commit `1e8ed7e` gives |
| The views a seat is given in per-position play (`env --test doubles_views_fixed`) | hash `d10ba2ba76378e77`, the value commit `1e8ed7e` gives with the test file copied into it |

## Tests

| What | Command | Result | At C1 |
|---|---|---|---|
| Rust | `cargo test --offline --release --workspace --no-fail-fast` | 134 test binaries, 962 passed, 1 failed, 4 ignored (17 minutes) | 129 binaries, 929 passed, 1 failed, 4 ignored |
| Python, with numpy | `python -m pytest -p no:cacheprovider -q python/tests` (`PYTHONPATH=python`) | 221 passed, 2 failed (12 minutes) | 208 passed, 2 failed |
| Python, a plain script | `python python/tests/test_doubles_seat.py` | 13 of 13 pass | 13 of 13 |

The failures are the three of the baseline with the same messages (C0-F1 `env/tests/scorer_budget.rs::the_notes_say_so`,
C0-F2 `test_neural.py::test_every_fallback_path`, C0-F3 `test_restore.py::test_repeated_and_errors`).

New tests: `env/tests/doubles_open.rs` (24), `env/tests/doubles_open_twin.rs` (5), `env/tests/doubles_views_fixed.rs` (1),
`obs/tests/doubles_open_contract.rs` (2), `python/tests/test_doubles_open.py` (13). No existing test file was changed.

## The twin check (`doubles_open_twin`)

For every game the tool builds twins that differ only in which unseen members the other side brought in its back
slots (both exchanged, the first, the second), plays the same pairs in all of them and compares the checked
seat's observation at every decision. It also compares a seat's observation under different choices of the
other seat (a Mega pair, a switch pair, two pairs that differ only in a target), with choices still queued, and
with the queued moves edited at a replace in the middle of a turn. It keeps its own record of which members
have entered, from the rows played, and checks every open view and every observation against it (`rows.brought`
and `field.seen`). Every observation passes `doubles_open_check`. A count marked "must be 0" that is not 0
makes it exit 1.

| Run | Decisions played | Observations checked | Views and observations against the entered record | Result |
|---|---|---|---|---|
| `--games 10000 --seed 20261221 --threads 8 --teams POOL` | 220,564 | 2,396,631 | 2,567,597 / 2,396,631 | PASS |
| `--games 10000 --seed 20261222 --threads 8 --teams RIG` | 275,923 | 3,051,225 | 3,250,309 / 3,051,225 | PASS |
| `--games 10000 --seed 20261223 --threads 8 --teams COV` | 256,785 | 2,819,216 | 3,015,996 / 2,819,216 | PASS |
| `--games 2000 --seed 777 --teams POOL`, `--threads 1` and `--threads 8` | 43,498 each | 473,142 each | | PASS, the two outputs identical |

In every run: mismatches 0, check failures 0. The seeds were not used while the code was written.

What the comparisons of the three 10,000-game runs contained:

| | POOL | RIG | COV |
|---|---|---|---|
| Twins accepted (both / first / second back slot exchanged) | 8,580 / 9,316 / 9,212 | 9,424 / 9,709 / 9,719 | 9,456 / 9,727 / 9,752 |
| Twin decisions compared at a turn (three variants together) | 144,765 | 180,216 | 177,058 |
| At a replace at the end of a turn | 21,657 | 17,572 | 18,512 |
| At a replace in the middle of a turn | 4,544 | 1,296 | 1,210 |
| Other seat's choice: decisions at a turn / answers compared | 97,957 / 583,635 | 126,025 / 750,249 | 115,806 / 688,697 |
| with a Mega pair / a switch pair / pairs differing only in a target | 14,361 / 60,374 / 97,455 | 10,738 / 85,540 / 122,313 | 9,990 / 77,475 / 113,413 |
| Choices still queued: copies compared | 19,693 | 20,148 | 18,457 |
| Queued moves edited at a mid-turn replace (another move / another target) | 2,383 / 2,383 | 768 / 768 | 688 / 688 |

A twin is rejected when a speed tie at the start would differ. A twin pair stops, without a mismatch, when the
other side's seen members differ (an exchanged member came in) or when the step's rows differ; every stop of
the second kind in these runs is Beat Up, which reads the bench.

## The check tool checked (changes made on purpose)

`doubles_open_twin --games 2000 --seed 99 --threads 8 --teams POOL` on a build with one change, then the change
removed and everything rebuilt:

| Change | Result |
|---|---|
| An open view marks every member the other side brought as brought from the start | FAIL, exit 1: mismatches 386,046 (the view against the entered record 193,023, the observation against it 187,594, twin observations at a turn 5,429) |
| The other seat's stored choice (a switch or not) changes one number of `actions` | FAIL, exit 1: mismatches 11,842, check failures 17,317 |
| Restored | PASS, the output of the run before the changes |

The first change passed an earlier version of the tool, which took the seen members from the view it was
checking. The tool's own record was added because of it, and four more changes of that kind were tried by an
independent check (a member marked brought from the first update; "not brought" written once three are seen;
one number of `field` depending on an unseen member's species): each fails the tool.

## Findings of the phase

- No replace before turn 1 was produced: over 202 games with 836 leads built to provoke one, no decision was
  asked at turn 0. The check accepts turn 0 with a replace only (change request IR-9).
- `first_turn` follows the engine's entry counter (change request IR-10).
- An entry at the end of a turn can force a second replace that is asked (Emergency Exit or Wimp Out on
  residual or hazard damage); a test covers it.
- `rows.mega` and `field.mega_used` are the game's own record, and the speed columns follow the estimate for
  a few abilities and items (change request IR-11; the contract's limits).

## Done-when of C2 against these results

| Condition of the plan | Evidence |
|---|---|
| The twin check passes at turn and replace, also over the other side's unseen members | 30,000 games on three pools, 8.3 million observations, 0 mismatches; all three decision kinds compared in every variant |
| Column tables in the contract | `contracts/MODEL-DOUBLES-OPEN.md`, compared with the code by `obs/tests/doubles_open_contract.rs` |
| Every value finite and in range; `doubles_open_check` passes | every observation of the runs above, 0 check failures; from Python on a per-seat environment's batches (`test_doubles_open.py`) |

## Speed (not a condition of C2)

Tower against max damage, `--teams POOL`, seed 1, 200,000 games, 16 threads, built-in players, two runs each
with other work running. The per-seat mode now keeps a second pair of views per game.

| | Battles/s, this phase | At C1 |
|---|---|---|
| Per position | 28,699 and 28,043 | 28,183 |
| Per seat | 20,164 and 17,744 | 20,776 |

The two per-seat runs differ by 13%, more than the difference from C1. The speed of `observe_open` itself is
measured with its own tool in the collection-speed phase.
