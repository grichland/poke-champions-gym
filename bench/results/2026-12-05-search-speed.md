# Scorer search speed: parallel building, transposition cache, keepswitches (5 Dec 2026)

contracts/SCORER.md 0.7, branch `search-speed` (on 0.9.0.dev10). What `lookahead` with a scorer costs per
decision with pcsa's options before and after: the worlds' positions built on several threads
(`threads`), the transposition cache (`cache`), and every opposing switch kept at a pruned position
(`keepswitches`, now the default).

**Setup.** `bench/src/search_speed.rs` (new): 12 games of `lookahead` (built-in) against tower on the shipped pool
(`python/champions_gym/data/teams.json`, seed 1, 147 requests of ours, 142 searched), then the search on
the first searched decisions **with every configuration in turn, decision by decision** (the order rotated
each decision, so a load that changes during the run weighs on all alike) with `env::scorer::Material` made **0.1 ms per position slower**
(`--pos_ms 0.1`, busy on the calling thread, as a network on a CPU is; pcsa's network takes about 0.035 to
0.12 ms per position), history 0, `samples` 1, and **pcsa's options**: `worlds=24,unseen=1,onemega=1,
blend=0.5,rules=1` (`rootkeep` 3, `keeptheirs` 3, `mass` 0.9, `keepours` 2 by default). "threads 4" is the
parallel case: benchmarks here use at most 4 threads so as not to starve pcsa, which plays live on this
machine (24 logical processors; the default is the machine's threads less one, at most 8, so 8 on it). The
machine was shared with live play during the runs: absolute times move by 10 to 30% from run to run;
compare configurations within one table, not across tables. Raw lines: `2026-12-05-search-speed.jsonl`
(one per configuration and decision; `name` and `budget_ms` tell them apart). Logs: `2026-12-05-ss-sp1.log`,
`-sp2.log`, `-sp3.log` (depth 2, 3, 4, no budget), `-sp-b2.log`, `-sp-b3.log`, `-sp-b4.log` (budget 9000 ms).
Configurations: `threads=1,cache=0,keepswitches=0` is the search before (0.9.0.dev10); `threads=4,cache=1,
keepswitches=1` the new default (with 4 threads).

Columns: ms per decision (mean / p90 / max) in all; of it ms building the positions (steps, events, arrays:
the part `threads` speeds up) and ms in the scorer (0.1 ms per position: the part the cache's fewer positions
save); positions asked per decision (mean); the cache's hits per decision and its hit rate (hits /
(positions + hits)); the depth reached (mean); replies `keepswitches` added (mean).

## No budget (`budget_ms=0`): the same search, cheaper

Depth 2 (10 decisions; no pruning, so `keepswitches` changes nothing):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 10 | 7216 / 11942 / 16354 | 2059 | 5118 | 51175 | 0 (0.0%) | 2.00 | 0 | {"none": 10} |
| `threads=1,cache=1,keepswitches=0` | 10 | 6865 / 11410 / 14192 | 2228 | 4598 | 45981 | 3938 (7.9%) | 2.00 | 0 | {"none": 10} |
| `threads=4,cache=1,keepswitches=0` | 10 | 5318 / 9412 / 11634 | 689 | 4598 | 45981 | 3938 (7.9%) | 2.00 | 0 | {"none": 10} |

Depth 3 (12 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 12 | 3533 / 5855 / 9101 | 1598 | 1917 | 19165 | 0 (0.0%) | 3.00 | 0 | {"none": 12} |
| `threads=1,cache=1,keepswitches=0` | 12 | 2932 / 5673 / 7416 | 1248 | 1667 | 16671 | 2303 (12.1%) | 3.00 | 0 | {"none": 12} |
| `threads=4,cache=1,keepswitches=0` | 12 | 2072 / 3250 / 4416 | 385 | 1667 | 16671 | 2303 (12.1%) | 3.00 | 0 | {"none": 12} |
| `threads=4,cache=1,keepswitches=1` | 12 | 5592 / 9973 / 12568 | 1055 | 4501 | 45005 | 4487 (9.1%) | 3.00 | 11605 | {"none": 12} |
| `threads=1,cache=0,keepswitches=1` | 12 | 8719 / 16936 / 19813 | 3690 | 4984 | 49842 | 0 (0.0%) | 3.00 | 11694 | {"none": 12} |

Depth 4 (4 decisions, few: a decision with `keepswitches=1` takes up to 52 s here):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 4 | 10108 / 23763 / 23763 | 4296 | 5748 | 57476 | 0 (0.0%) | 4.00 | 0 | {"none": 4} |
| `threads=4,cache=1,keepswitches=0` | 4 | 6227 / 17163 / 17163 | 1670 | 4505 | 45051 | 7534 (14.3%) | 4.00 | 0 | {"none": 4} |
| `threads=4,cache=1,keepswitches=1` | 4 | 20292 / 51999 / 51999 | 4704 | 15441 | 154401 | 22359 (12.6%) | 4.00 | 37820 | {"none": 4} |

- **Threads.** Building on 4 threads takes a third to a quarter of one thread's time (depth 2: 2,228 to 689
  ms; depth 3: 1,248 to 385; depth 4: 4,296 to 1,670 with the cache's fewer positions too), for the same batches, scores and notes (held bit
  for bit by `env/tests/search_speed.rs`). The worlds are uneven (24 worlds on 4 threads), and putting the
  worlds' arrays together costs a copy (about 2 us per position, itself split over the threads). With a
  0.1 ms per position scorer the scorer is now most of the time: building was 29 to 45% of a decision on one
  thread, 13 to 27% on four.
- **Cache.** The transposition cache finds 8 to 14% of the positions again (depth 2 7.9%, depth 3 12.1%,
  depth 4 14.3%; with `keepswitches=1` 9 to 13%): 10 to 22% fewer positions asked (depth 4: 57,476 to
  45,051, as shared subtrees are not searched again either), the scorer's time down by as much. Its own cost
  (the State hash, the comparisons, observing a last-level position before it is found again) about
  evens out with the building it saves on one thread (depth 2: 2,059 to 2,228 ms; depth 3: 1,598 to
  1,248), so the scorer's time saved is the gain. The scores are
  those of `cache=0` bit for bit (`env/tests/search_speed.rs`).
- **`keepswitches=1` (the new default) costs about 2.6 times the positions at depth 3** (19,165 to 49,842
  without the cache; 16,671 to 45,005 with it) and **3.4 times at depth 4** (45,051 to 154,401 with the
  cache), every level from depth 3 holding the opponent's switches besides its kept moves: about 11,600
  replies added per decision at depth 3 (with `unseen=1` every member of their three is a switch target).
  With 4 threads and the cache, depth 3 with every switch kept costs 5.6 s a decision against 3.5 s for the
  search before on one thread (the scorer's 0.1 ms per position is 4.5 s of it).

## Budget 9000 ms (pcsa's live setting)

Depth 2 (10 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 10 | 2390 / 5324 / 7777 | 1245 | 1131 | 11310 | 0 (0.0%) | 2.00 | 0 | {"none": 5, "pruned_level_2": 5} |
| `threads=4,cache=1,keepswitches=0` | 10 | 2443 / 4998 / 7545 | 378 | 2047 | 20471 | 1482 (6.8%) | 2.00 | 0 | {"none": 7, "pruned_level_2": 3} |
| `threads=4,cache=1,keepswitches=1` | 10 | 2598 / 5066 / 7547 | 432 | 2148 | 21476 | 1539 (6.7%) | 2.00 | 502 | {"none": 7, "pruned_level_2": 3} |

Depth 3 (10 decisions; pcsa plays at depth 3):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 10 | 2970 / 4009 / 5864 | 982 | 1971 | 19707 | 0 (0.0%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=1,keepswitches=0` | 10 | 2073 / 2974 / 3865 | 324 | 1733 | 17331 | 2198 (11.3%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=1,keepswitches=1` | 10 | 1706 / 3652 / 4980 | 268 | 1416 | 14154 | 1294 (8.4%) | 2.50 | 3349 | {"dropped_level_3": 5, "none": 5} |

Depth 4 (10 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
| `threads=1,cache=0,keepswitches=0` | 10 | 4235 / 6313 / 6947 | 2210 | 1934 | 19336 | 0 (0.0%) | 3.10 | 0 | {"dropped_level_3": 1, "dropped_level_4": 7, "none": 2} |
| `threads=4,cache=1,keepswitches=0` | 10 | 3360 / 4066 / 5503 | 893 | 2332 | 23317 | 1454 (5.9%) | 3.30 | 0 | {"dropped_level_4": 7, "none": 3} |
| `threads=4,cache=1,keepswitches=1` | 10 | 2472 / 4698 / 6800 | 637 | 1739 | 17386 | 727 (4.0%) | 2.60 | 4279 | {"dropped_level_3": 5, "dropped_level_4": 4, "none": 1} |

- Faster building lets more of a level fit: at depth 2 the full second turn fits in 7 of 10 decisions on 4
  threads against 5 of 10 on one (the others prune it); at depth 4 the depth reached rises from 3.1 to 3.3.
- **With `keepswitches=1` depth 3 does not fit in 9 s in half of these decisions at 0.1 ms per position**:
  level 3 is dropped (`dropped_level_3`, depth reached 2.5 on average), the decisions whose full depth-3
  search takes 9 to 13 s here (the budget-0 run above: decisions 5 to 9 of the jsonl). The prediction is
  right about them (they would not have fit); the budget holds (slowest 5.0 s). With keepswitches=0 all ten
  reach depth 3. At pcsa's faster rates (its network's 0.035 ms per position) more of them fit; at its slower
  ones (0.12 ms) fewer. So for live play `keepswitches=1` trades depth for breadth in the heavy decisions:
  either keep it and accept depth 2 there, or lower `keeptheirs` (its moves) to pay for the switches, or
  pass `keepswitches=0`. Worth measuring on pcsa's own scorer before it plays ranked games with it.

## Cache hit rate (pcsa's options, shipped pool, the decisions above)

| depth | keepswitches=0 | keepswitches=1 |
|---|---|---|
| 2 | 7.9% | (the same: no pruning) |
| 3 | 12.1% | 9.1% |
| 4 | 14.3% | 12.6% |

Hits are positions found again in a world within one call (hits / (positions + hits)). Where they come from:
lines whose end does not depend on one side's choice (a faster side's knock-out before the other moves, a
move that fails) reach the same position, and the same replacements follow. A position searched further is
shared only with the same draw seed (its subtree depends on it), so most hits are at the last level.
