# Doubles plan, phase C5: playing a table in bulk (`expand`), gate run

Branch `doubles-c1` on top of commit `1e8ed7e`, the working tree with phases C1 and C2
(`2026-12-07-doubles-c1-gate.md`, `2026-12-08-doubles-c2-gate.md`), this phase and the collection speed tools
(`2026-12-08-doubles-collect-speed.md`). A release build. Development desktop, 32 logical processors, other work
running on it at the same time (speeds below are not a speed baseline). Commands from the repository root after
`source tools/build/env.sh`; `R = target/release`, `POOL = python/champions_gym/data/teams_doubles.json`,
`RIG = tools/rig/data/doubles/teams.json`, `COV = tools/rig/data/doubles/coverage_teams.json`.

The phase adds `env.expand(pairs0, pairs1, seed)` on a per-seat environment (interface D1, section 6.1): for
every game waiting on a turn decision, each candidate pair of seat 0 against each candidate pair of seat 1 is
played once in a copy of the game, a *cell*, up to the cell's next asked decision. The result (`DoublesCells`)
has `origin`, `pending`, `done`, `winner`, `observe_open`, `act` and `expand`. `doubles_cell_seed(seed, slot,
episode, decision)` is the luck all cells of one game start from. The environment itself is not changed by the
call.

## What must be unchanged

| What | Result |
|---|---|
| Singles reference lines (the four `players_run` commands of the C0 record) | every field equal to the C2 run except the timing fields |
| Doubles per-position lines (the six `doubles_run` commands of the C0 record) | identical lines |
| Doubles per-seat lines (the seven `doubles_run --per-seat` commands of the C1 record) | identical lines |
| Doubles tapes (`rig_doubles` on the six unpacked sets) | 2,137 / 2,137 tapes and 33,691 / 33,691 steps identical |
| `doubles_seat_check` (the six runs of the C1 record, same seeds) | identical output, PASS |
| `doubles_open_twin` (the five runs of the C2 record, same seeds) | identical output, PASS |
| Per-position observation arrays at 1 and 8 threads (`env --test doubles_obs`) | hash `2544e73800fadfa1` |
| The views a seat is given in per-position play (`env --test doubles_views_fixed`) | hash `d10ba2ba76378e77` |

## Tests

| What | Command | Result | At C2 |
|---|---|---|---|
| Rust | `cargo test --offline --release --workspace --no-fail-fast` | 140 test binaries, 986 passed, 1 failed, 4 ignored (18 minutes) | 134 binaries, 964 passed, 1 failed, 4 ignored |
| Python, with numpy | `python -m pytest -p no:cacheprovider -q python/tests` (`PYTHONPATH=python`) | 237 passed, 2 failed (14 minutes) | 221 passed, 2 failed |
| Python, plain scripts, no numpy and no pytest installed | `python python/tests/<file>` | `test_doubles_seat.py` 13 passed; `test_doubles_open.py` 8 passed, 5 skipped; `test_doubles_expand.py` 1 passed, 11 skipped; `test_doubles_collect_speed.py` 4 skipped; exit code 0 each | |

The failures are the three of the baseline with the same messages (`env/tests/scorer_budget.rs::the_notes_say_so`,
`test_neural.py::test_every_fallback_path`, `test_restore.py::test_repeated_and_errors`).

The C2 record gives 962 passed: its whole-suite run was made before two tests were added to
`env/tests/doubles_open_twin.rs`, which were then run alone. With them the C2 tree has 964.

New tests: `env/tests/doubles_expand.rs` (18), `bench/tests/doubles_expand_check.rs` (2),
`bench/tests/doubles_collect_speed.rs` (2), `python/tests/test_doubles_expand.py` (12),
`python/tests/test_doubles_collect_speed.py` (4).

Changed test file: in plain-script mode `test_doubles_open.py` (from C2) reported its five numpy tests as
failed on a Python with neither numpy nor pytest (`ModuleNotFoundError: pytest`). The three files with numpy
tests now count such tests as skipped. Under pytest nothing changes.

## The check tool (`doubles_expand_check`)

The tool plays random per-seat games and expands every third turn decision with up to six random legal pairs a
side. For every cell it

- plays the same pairs by hand in a restored copy of the game, with the cell's luck, and compares the stop,
  the winner, both seats' observations and the decision numbers; after an answered replace it compares again;
- plays the same pairs in the bare engine from the game's state and compares the engine state;
- checks every cell observation with `doubles_open_check`;
- expands a sample of the cells one level deeper and compares those cells the same way;
- checks that the environment, and a child that was expanded, are unchanged by the call.

The comparison by hand and the bare engine do not use the code under test for the play. A mismatch, or a row of
the coverage list at zero where the list asks for more, makes it exit 1.

| | POOL | RIG | COV | POOL, step cap 12 | POOL, long |
|---|---|---|---|---|---|
| `--games`, `--seed` | 3000, 20261231 | 3000, 20261232 | 3000, 20261233 | 2000, 20261234 | 20000, 20261235 |
| Games | 3,027 | 3,036 | 3,027 | 2,009 | 20,209 |
| Turn decisions met | 70,463 | 91,737 | 84,102 | 35,415 | 467,589 |
| Expanded: seat 0 pending, seat 1 has a choice | 11,812 | 15,232 | 13,918 | 5,963 | 78,397 |
| Expanded: seat 0 pending, seat 1 has one pair | 21 | 156 | 193 | 5 | 231 |
| Expanded: seat 1 pending, seat 0 was asked | 11,107 | 14,565 | 13,205 | 5,496 | 73,679 |
| Expanded: seat 1 pending, seat 0 had one pair | 37 | 119 | 229 | 7 | 199 |
| Cells | 117,390 | 151,723 | 137,355 | 57,000 | 774,576 |
| Cells compared by hand, first stop | 117,390 | 151,723 | 137,355 | 57,000 | 774,576 |
| Cells compared by hand after an answered replace | 31,222 | 27,238 | 26,844 | 17,694 | 204,123 |
| Comparisons with the bare engine | 228,370 | 282,963 | 257,330 | 112,769 | 1,495,301 |
| Cells the bare engine could not replay | 0 | 0 | 0 | 0 | 0 |
| Stops: ended with a winner | 9,858 | 9,552 | 9,467 | 3,200 | 69,157 |
| Stops: next turn | 107,532 | 142,171 | 127,888 | 49,997 | 705,419 |
| Stops: replace at the end of a turn | 22,807 | 22,827 | 22,263 | 12,957 | 150,305 |
| Stops: replace in the middle of a turn | 4,189 | 1,163 | 1,168 | 2,384 | 27,189 |
| Stops: replace after a replace | 1,708 | 258 | 271 | 969 | 10,853 |
| Stops: both seats replacing | 2,518 | 2,990 | 3,142 | 1,384 | 15,776 |
| Stops: step cap | 0 | 0 | 0 | 3,803 | 0 |
| Stops: tie, engine problem | 0 | 0 | 0 | 0 | 0 |
| Cells that played through a turn nobody chose in | 0 | 31 | 63 | 0 | 23 |
| Cell observations checked | 686,800 | 828,084 | 753,402 | 341,184 | 4,510,172 |
| Cells one level deeper, all compared | 81,017 | 105,497 | 94,702 | 38,767 | 524,490 |
| Environments and children compared unchanged | 1,058 | 1,413 | 1,292 | 508 | 6,972 |
| Mismatches | 0 | 0 | 0 | 0 | 0 |
| Result | PASS | PASS | PASS | PASS | PASS |

All runs with `--threads 16`. `--games 300 --seed 606 --teams POOL` at `--threads 1` and `--threads 16`: the
same 26 counts (304 games, 12,056 cells, 0 mismatches), PASS.

Not covered: a tie did not occur in any run. On the shipped pool a cell that plays through a turn in which
nobody has a choice is rare: none in 3,000 games, 23 in 20,000. The two rig pools produce it at 3,000 games.

The seeds were not used while the code was written.

## Deliberate breaks

Each break was made in a copy of the tree, built there, and run through the tool (`--games 600 --seed 99` on
POOL) and `cargo test -p env --test doubles_expand`. The file under test in the working tree was the same
before and after (checksum).

| Break in `env/src/doubles/cells.rs` | Tool | Tests |
|---|---|---|
| A cell records the game's earlier choices in place of the candidates | FAIL | fail |
| A cell keeps the game's luck (the cell seed is not applied) | FAIL | fail |
| Each cell of a game gets a different luck | FAIL | fail |
| Seat 1's decision of the turn is never counted | FAIL | fail |
| Seat 1's decision of the turn is counted also when seat 0 is the one asked next | FAIL | fail |
| A cell keeps the game's rows of earlier actions | FAIL | fail |
| A cell's step count starts at zero (the cap counted from the call) | FAIL | fail |
| `pending()` of a finished cell reports seat 0, kind 1 | FAIL | fail |
| A finished cell does not keep its final observation | passes at 600 games; FAIL at the gate's size (3,000 games: 16, 8 and 8 mismatches on POOL, RIG, COV) | fail |

The last row is why the gate runs are 3,000 games and more: the tool meets that case only in a cell whose game
ends during an answered replace.

## Speed (`doubles_expand_speed`)

One call of `expand` on games in the middle of play, shipped pool, with the copy, the play and one seat's
observation timed apart. 16.6 KB a cell (`bytes_cell=16608`). The machine was running other work.

| Table | Games | Threads | Cells | Copy ms | Play ms | Observe one seat ms | Whole ms | µs a cell |
|---|---|---|---|---|---|---|---|---|
| 4 x 4 | 16 | 1 | 160 | 0.6 | 6.3 | 3.6 | 10.5 | 65.7 |
| 8 x 8 | 16 | 1 | 640 | 3.0 | 25.5 | 14.0 | 42.5 | 66.4 |
| 16 x 16 | 16 | 1 | 2,560 | 13.1 | 98.3 | 52.7 | 164.1 | 64.1 |
| 8 x 8, then 3 x 3 in every cell | 16 | 1 | 3,600 | 19.0 | 144.8 | 73.2 | 237.0 | 65.8 |
| 4 x 4 | 16 | 16 | 160 | 0.5 | 0.7 | 1.0 | 2.2 | 13.8 |
| 8 x 8 | 16 | 16 | 640 | 1.8 | 2.5 | 3.4 | 7.7 | 12.1 |
| 16 x 16 | 16 | 16 | 2,560 | 4.5 | 8.5 | 7.8 | 20.8 | 8.1 |
| 8 x 8, then 3 x 3 in every cell | 16 | 16 | 3,600 | 4.8 | 12.0 | 9.9 | 26.7 | 7.4 |
| 4 x 4 | 64 | 1 | 800 | 2.8 | 33.0 | 18.5 | 54.3 | 67.9 |
| 8 x 8 | 64 | 1 | 3,200 | 16.1 | 126.8 | 68.6 | 211.4 | 66.1 |
| 16 x 16 | 64 | 1 | 12,800 | 63.6 | 495.6 | 282.3 | 841.5 | 65.7 |
| 8 x 8, then 3 x 3 in every cell | 64 | 1 | 17,613 | 97.3 | 707.4 | 360.7 | 1,165.4 | 66.2 |
| 4 x 4 | 64 | 16 | 800 | 2.2 | 2.9 | 4.4 | 9.4 | 11.8 |
| 8 x 8 | 64 | 16 | 3,200 | 4.1 | 10.9 | 9.1 | 24.1 | 7.5 |
| 16 x 16 | 64 | 16 | 12,800 | 12.7 | 40.3 | 28.0 | 81.0 | 6.3 |
| 8 x 8, then 3 x 3 in every cell | 64 | 16 | 17,613 | 21.2 | 56.8 | 36.7 | 114.7 | 6.5 |

A cell costs about 66 µs on one thread (copy 5, play 40, one seat's observation 21) and 6 to 8 µs at 16 threads
for tables of 3,000 cells and more. An 8 x 8 table for one game is 64 cells: about 4 ms on one thread.

## Change requests

IR-12 to IR-16 in `docs/doubles-interface.md` section 10 say where the built call is more exact than the D1
text. None is decided.
