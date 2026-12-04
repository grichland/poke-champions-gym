# lookahead with a scorer, depth 1 to 4: cost and plumbing (4 Dec 2026)

contracts/SCORER.md 0.4, CG 0.9.0.dev5 (branch `scorer-depth`). **The scorer here is `env::scorer::Material`,
a toy** (HP and Pokemon standing from the arrays, uniform odds, no odds of our own actions). These numbers
check the plumbing and the cost of the search; they say nothing about how strong a deeper search with a
trained network would be.

## Cost per decision (one thread)

`bench/src/scorer_depth.rs`: 60 games of `lookahead` against tower on the shipped pool
(`python/champions_gym/data/teams.json`, seed 1, 537 requests of ours, 502 searched), then per depth the
search with Material on the first searched decisions (the default options: 5 worlds, `samples` 1, history 0;
`rootkeep` 3, `keeptheirs` 3, `mass` 0.9, `keepours` 2). Raw lines: `2026-12-04-scorer-depth.jsonl` (one per
depth and decision, the field `budget_ms` tells the runs apart). Logs: `2026-12-04-scorer-depth-bench-a.log`
(depth 1 to 3), `-bench-b.log` (depth 4), `-bench-d.log` (budget 200 ms), `-bench-probe.log` (6 decisions at
depth 3, 4 and 5, before depth 5 was dropped).

### No budget (`budget_ms=0`): the full trees

| | depth 1 | depth 2 | depth 3 | depth 4 |
|---|---|---|---|---|
| decisions | 300 | 300 | 300 | 100 |
| positions, call 1 (mean / median / p90) | 200 / 145 / 450 | 200 / 145 / 450 | 200 / 145 / 450 | 206 / 176 / 434 |
| positions, call 2 | | 6,315 / 3,312 / 17,230 | 453 / 314 / 1,174 | 453 / 318 / 1,162 |
| positions, call 3 | | | 3,148 / 1,796 / 8,965 | 3,198 / 1,902 / 8,954 |
| positions, call 4 | | | | 21,709 / 11,616 / 70,737 |
| positions of ours expanded, level 1 / 2 / 3 (mean) | | 171 | 60 / 408 | 60 / 415 / 2,852 |
| positions, all calls (mean / max) | 200 / 1,430 | 6,515 / 81,060 | 3,801 / 21,045 | 25,566 / 146,040 |
| calls | 1 | 2 | 3 | 4 |
| engine steps (mean) | 213 | 7,171 | 17,157 | 128,092 |
| replies added by the guard (mean) | 0 | 0 | 236 | 1,597 |
| ms building positions (mean / median / p90 / max) | 5.4 / 3.5 / 12.7 / 39 | 302 / 129 / 781 / 4,380 | 253 / 138 / 705 / 1,318 | 1,822 / 849 / 5,793 / 12,815 |
| ms in the scorer (Rust Material, mean) | 0.0 | 0.6 | 0.3 | 2.4 |
| ms total (mean / median / p90 / max) | 5.6 / 3.7 / 13.1 / 39.9 | 308 / 131 / 797 / 4,449 | 258 / 141 / 719 / 1,341 | 1,847 / 871 / 5,876 / 13,049 |

- Building the positions (the steps with their events, the next requests, the arrays) is nearly all of the
  time; the Rust Material scorer is free. With a network add its time for these position counts (about
  8 KB of arrays per position; a Python scorer also copies them once).
- Depth 2 is unpruned, so it is dearer than depth 3: every root action against every reply, then every
  action against every reply at every level-1 position (about 37 level-2 positions per level-1 position).
- From depth 3 each further level costs about 7 to 8 times the one before (per expanded position: at most
  `keepours` 2 actions x (`keeptheirs` 3 + the guard's 1) replies, plus replacements played on). Depth 5
  would be about 8 times depth 4 again: 245,000 positions in its last call and 20 s per decision in the probe
  (6 decisions, `-bench-probe.log`); it is refused.
- The guard added a reply to about a quarter of the kept actions (depth 3: 236 per decision over about 470
  expanded positions with 2 kept actions each; depth 4 alike). With Material's uniform odds the `mass` rule
  keeps the first replies by index, so the built-in worst reply is often another one; with a network's odds
  expect fewer.
- Our odds were missing at every expanded position with more than one action of ours (Material gives none):
  the built-in one-turn worst case ranked our actions there.

### Budget 200 ms (`budget_ms=200`, the setting for simulation runs)

| | depth 1 | depth 2 | depth 3 | depth 4 |
|---|---|---|---|---|
| decisions the budget cut short | 0 of 300 | 100 | 108 | 238 |
| depth reached (mean) | 1.0 | 1.7 | 2.6 | 2.8 |
| positions, all calls (mean / max) | 200 / 1,430 | 1,594 / 6,779 | 1,385 / 4,974 | 1,556 / 4,481 |
| ms total (mean / median / p90 / max) | 11.6 / 8.6 / 26.9 / 124 | 121 / 123 / 208 / 228 | 127 / 139 / 206 / 217 | 182 / 206 / 212 / 226 |

The budget holds: the slowest decision of 1,200 took 228 ms against 200. The time of a level dropped half
built is in `ms total` but not in `obs_ms` (the arrays of a dropped level are not asked). This run's depth 1
is about twice as slow as the unbudgeted run's: the machine was busier (compare times within one run). With
a budget, which decisions reach which depth depends on the machine: only `budget_ms=0` repeats exactly.

## Against tower (Material, budget 200 ms)

`players_run --a-scorer material --b tower --threads 8 --teams python/champions_gym/data/teams.json`, half
the games in each seat. The budget is per decision on a machine running 8 games at once, so the depth reached
here is shallower than single-threaded. Margin: 1.96 x sqrt(p(1 - p) / n). Logs `-win-1.log`, `-win-2.log`,
`-win-3.log`, `-win-1000.log`, `-win-1000b.log`; summary lines in `2026-12-04-scorer-depth-winrates.jsonl`.

| A | games (seed) | A wins | margin | depth reached (mean) | decisions cut by the budget | ms per decision (all asked) | positions per searched decision | fallback, scorer errors, anomalies |
|---|---|---|---|---|---|---|---|---|
| `lookahead@depth=1,budget_ms=200` | 200 (41) | 54.5% | 6.9 | 1.00 | 0 | 8.7 | 210 | 0, 0, 0 |
| `lookahead@depth=2,budget_ms=200` | 200 (41) | 61.5% | 6.7 | 1.57 | 675 of 1,604 | 122 | 1,079 | 0, 0, 0 |
| `lookahead@depth=3,budget_ms=200` | 200 (41) | 65.5% | 6.6 | 2.37 | 808 of 1,552 | 137 | 973 | 0, 0, 0 |
| `lookahead@depth=1,budget_ms=200` | 1000 (43) | 56.0% | 3.1 | 1.00 | 0 | 10.3 | 211 | 0, 0, 0 |
| `lookahead@depth=2,budget_ms=200` | 1000 (43) | 60.7% | 3.0 | 1.53 | 3,728 of 8,036 | 126 | 932 | 0, 0, 0 |
| `lookahead@depth=3,budget_ms=200` | 1000 (43) | 64.7% | 3.0 | 2.31 | 4,445 of 7,906 | 142 | 889 | 0, 0, 0 |
| `lookahead@depth=4,budget_ms=200` | 1000 (43) | 64.1% | 3.0 | 2.41 | 6,707 of 7,990 | 171 | 891 | 0, 0, 0 |

With this toy scorer depth 2 and 3 beat depth 1 by more than the margins (1,000 games: +4.7 and +8.7
points); depth 4 under a 200 ms budget on 8 threads mostly stops at depth 2 or 3 and plays like depth 3.

Again: Material is a toy, so this says the deeper search plays legal, complete games through the same
plumbing (no scorer error, no fallback, no anomaly), not how much depth helps a trained network.
