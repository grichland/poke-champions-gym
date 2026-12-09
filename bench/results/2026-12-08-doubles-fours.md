# Doubles plan, phase L2, first stage: which four of their six (weights), gate run

Branch `doubles-c1` on top of commit `1e8ed7e`, the working tree with phases C1, C2, C5, C6 and the Showdown
tools. A release build. Development desktop, other work running on it.

The stage adds `env/src/doubles/versions/fours.rs`: the counts-file reader `Brings::from_json` and
`Fours::of(roster, seen, leads, brings, opts)`, which gives every four of a roster of six that holds the
members seen, with a weight. The weights are the rules of `tools/showdown/tables.py` in floats: the product
rule or the pair rule for the four, times the lead factor for the two leads that stood. There is no default
counts file: with none every rate is 0.5. Nothing calls it yet; the draw of guessed versions comes in a later
stage.

`tools/showdown/check_fours.py` writes the same weights as exact fractions, for the engine's values to be
compared with.

## What must be unchanged

The 36 logs of the previous gate (`2026-12-08-doubles-c5-gate.md`: singles reference lines, doubles
per-position and per-seat lines, tapes, `doubles_seat_check`, `doubles_open_twin`, `doubles_expand_check`) are
identical line for line, timing fields aside. Observation hashes `2544e73800fadfa1` and `d10ba2ba76378e77`.

## Tests

| What | Result | Before this stage |
|---|---|---|
| Rust, `cargo test --offline --release --workspace --no-fail-fast` | 141 test binaries, 999 passed, 1 failed, 5 ignored (18 minutes) | 140 binaries, 986 passed, 1 failed, 4 ignored |
| Python with numpy, `pytest python/tests` | 237 passed, 2 failed | the same |
| `pytest tools/showdown/tests` | 60 passed | 54 |

The failures are the three of the baseline. New tests: `env/tests/doubles_versions.rs` (13, and one ignored
that needs files given by environment variables), `tools/showdown/tests/test_check_fours.py` (6). No existing
test was changed.

## Agreement with the exact reference

Reference written by `check_fours.py` for a counts file built from the train games of a clean set of public
replays (kept outside the repository), on every roster of that set, of the shipped doubles pool and of
`tools/rig/data/doubles/coverage_teams.json`: 1,979 rosters, 1,560 sides of games, 93,365 cases. Compared by
`cargo test -p env --test doubles_versions fours_agree -- --ignored`, relative 1e-12:

| Kind | Values compared | Disagreements |
|---|---|---|
| Product weights of the 15 fours | 29,685 | 0 |
| Pair weights of the 15 fours | 29,685 | 0 |
| Lead weights of the six pairs of each four | 178,110 | 0 |
| Combined weight of each candidate four | 654,020 | 0 |
| Number of candidates (6 with two seen, 3 with three, 1 with four) | 195,350 | 0 |
| Weights sum to 1 within 1e-12 | 195,350 | 0 |
| Each weight in (0, 1] | 654,020 | 0 |
| The true four of a fully seen side is a candidate | 15,180 | 0 |

The same comparison on a small made-up counts file (`env/tests/data`) is part of the ordinary tests.

## Deliberate breaks

Each made in a copy of the tree and built there; the file in the working tree had the same checksum before and
after.

| Break in `fours.rs` | Ordinary tests | Agreement run |
|---|---|---|
| The lead share loses its `+ 1` | 4 of 13 fail | lead 178,098 of 178,110 and combined 560,706 of 654,020 disagree |
| The pair clip is 1/2 to 2 | 3 of 13 fail | pair 15,135 of 29,685 and combined 137,829 disagree |
| "Not brought" loses its `+ 1` | 8 of 13 fail | product 29,685, pair 29,685 and combined 588,348 disagree |

## Not done in this stage

The check tool's own section for these weights on games read by the set reader, with the rank of the true four
among the candidates reported, waits for the set reader.
