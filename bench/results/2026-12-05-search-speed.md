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
Configurations: `threads=1,cache=0,keepswitches=0` is the search before (0.9.0.dev10); `threads=4,cache=0,
keepswitches=1` the new default (with 4 threads; `cache` is opt-in). The cache's key here is the final one: a
position is shared only on the same line of `between` positions and from the same parent (an earlier draft
without that rule found 8 to 14% hits).

Columns: ms per decision (mean / p90 / max) in all; of it ms building the positions (steps, events, arrays:
the part `threads` speeds up) and ms in the scorer (0.1 ms per position: the part the cache's fewer positions
save); positions asked per decision (mean); the cache's hits per decision and its hit rate (hits /
(positions + hits)); the depth reached (mean); replies `keepswitches` added (mean).

## No budget (`budget_ms=0`)

Depth 2 (10 decisions; no pruning, so `keepswitches` changes nothing):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 10 | 8286 / 15579 / 16688 | 3115 | 5118 | 51175 | 0 (0.0%) | 2.00 | 0 | {"none": 10} |
| `threads=1,cache=1,keepswitches=0` | 10 | 8358 / 15632 / 19693 | 3637 | 4665 | 46651 | 3668 (7.3%) | 2.00 | 0 | {"none": 10} |
| `threads=4,cache=0,keepswitches=0` | 10 | 6370 / 11227 / 15634 | 1204 | 5118 | 51175 | 0 (0.0%) | 2.00 | 0 | {"none": 10} |
| `threads=4,cache=1,keepswitches=0` | 10 | 5863 / 10765 / 13372 | 1149 | 4665 | 46651 | 3668 (7.3%) | 2.00 | 0 | {"none": 10} |

Depth 3 (10 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 10 | 4096 / 6101 / 9174 | 2095 | 1971 | 19707 | 0 (0.0%) | 3.00 | 0 | {"none": 10} |
| `threads=1,cache=1,keepswitches=0` | 10 | 3766 / 5465 / 8471 | 1929 | 1810 | 18094 | 1434 (7.3%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=0,keepswitches=0` | 10 | 2563 / 3490 / 5228 | 566 | 1971 | 19707 | 0 (0.0%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=1,keepswitches=0` | 10 | 2396 / 3328 / 4926 | 567 | 1810 | 18094 | 1434 (7.3%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=0,keepswitches=1` | 10 | 7026 / 11762 / 12343 | 1420 | 5556 | 55552 | 0 (0.0%) | 3.00 | 13698 | {"none": 10} |
| `threads=4,cache=1,keepswitches=1` | 10 | 6768 / 11647 / 12186 | 1519 | 5194 | 51933 | 3250 (5.9%) | 3.00 | 13591 | {"none": 10} |

Depth 4 (4 decisions, few: a decision with `keepswitches=1` takes up to 58 s here):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 4 | 9748 / 24689 / 24689 | 3942 | 5748 | 57476 | 0 (0.0%) | 4.00 | 0 | {"none": 4} |
| `threads=4,cache=1,keepswitches=0` | 4 | 6380 / 17530 / 17530 | 1653 | 4672 | 46717 | 5874 (11.2%) | 4.00 | 0 | {"none": 4} |
| `threads=4,cache=0,keepswitches=1` | 4 | 23043 / 57970 / 57970 | 3863 | 18935 | 189345 | 0 (0.0%) | 4.00 | 41056 | {"none": 4} |
| `threads=4,cache=1,keepswitches=1` | 4 | 21721 / 58011 / 58011 | 5589 | 15902 | 159014 | 17755 (10.0%) | 4.00 | 37822 | {"none": 4} |

- **Threads.** Building on 4 threads takes a quarter to a third of one thread's time (depth 2: 3,115 to
  1,204 ms; depth 3: 2,095 to 566 ms, without the cache), for the same batches, scores and notes (held bit
  for bit by `env/tests/search_speed.rs`). The worlds are uneven (24 worlds on 4 threads), and putting the
  worlds' arrays together costs a copy (about 2 us per position, itself split over the threads). With a
  0.1 ms per position scorer the scorer is then most of the time.
- **Cache (opt-in).** Found again: depth 2 7.3%, depth 3 7.3% (5.9% with `keepswitches=1`), depth 4 11.2%
  (10.0%): 8 to 19% fewer positions asked (depth 4: 57,476 to 46,717, as shared subtrees are not searched
  again either), the scorer's time down by as much; its own cost about evens out with the building it
  saves. The scores are those of `cache=0` bit for bit, also for a scorer that reads the `between` chain
  and the parent (`env/tests/search_speed.rs`).
- **`keepswitches=1` (the new default) costs about 2.8 times the positions at depth 3** (19,707 to 55,552;
  1.8 to 5 times per decision) **and 3.3 times at depth 4** (57,476 to 189,345; 3 to 10 times per decision), every level from depth 3 holding the opponent's
  switches besides its kept moves: about 13,700 replies added per decision at depth 3 (with `unseen=1`
  every member of their three is a switch target). On 4 threads depth 3 then costs 7.0 s a decision against
  2.6 s with `keepswitches=0` (the scorer's 0.1 ms per position is 5.6 s of it).

## Budget 9000 ms (pcsa's live setting)

Depth 2 (10 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 10 | 2253 / 5710 / 6338 | 648 | 1594 | 15938 | 0 (0.0%) | 2.00 | 0 | {"none": 6, "pruned_level_2": 4} |
| `threads=4,cache=0,keepswitches=0` | 10 | 2613 / 5482 / 8095 | 322 | 2278 | 22783 | 0 (0.0%) | 2.00 | 0 | {"none": 7, "pruned_level_2": 3} |
| `threads=4,cache=0,keepswitches=1` | 10 | 2737 / 5462 / 8217 | 337 | 2385 | 23849 | 0 (0.0%) | 2.00 | 507 | {"none": 7, "pruned_level_2": 3} |
| `threads=4,cache=1,keepswitches=1` | 10 | 2522 / 4557 / 7727 | 298 | 2211 | 22109 | 1306 (5.6%) | 2.00 | 502 | {"none": 7, "pruned_level_2": 3} |

Depth 3 (10 decisions; pcsa plays at depth 3):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 10 | 2650 / 4086 / 4315 | 991 | 1642 | 16421 | 0 (0.0%) | 2.90 | 0 | {"dropped_level_3": 1, "none": 9} |
| `threads=4,cache=0,keepswitches=0` | 10 | 2512 / 3619 / 5471 | 519 | 1971 | 19707 | 0 (0.0%) | 3.00 | 0 | {"none": 10} |
| `threads=4,cache=0,keepswitches=1` | 10 | 1898 / 3953 / 5752 | 295 | 1578 | 15773 | 0 (0.0%) | 2.50 | 3445 | {"dropped_level_3": 5, "none": 5} |
| `threads=4,cache=1,keepswitches=1` | 10 | 1782 / 4261 / 5082 | 313 | 1444 | 14435 | 1013 (6.6%) | 2.50 | 3349 | {"dropped_level_3": 5, "none": 5} |

Depth 4 (10 decisions):

| options | decisions | ms total mean / p90 / max | ms building | ms scorer | positions | cache hits (rate) | depth reached | switches added | cuts |
|---|---|---|---|---|---|---|---|---|---|
| `threads=1,cache=0,keepswitches=0` | 10 | 4046 / 6175 / 6548 | 1726 | 2230 | 22292 | 0 (0.0%) | 3.20 | 0 | {"dropped_level_3": 1, "dropped_level_4": 6, "none": 3} |
| `threads=4,cache=0,keepswitches=0` | 10 | 3535 / 4882 / 5782 | 867 | 2558 | 25578 | 0 (0.0%) | 3.30 | 0 | {"dropped_level_4": 7, "none": 3} |
| `threads=4,cache=0,keepswitches=1` | 10 | 2583 / 4963 / 7464 | 654 | 1846 | 18454 | 0 (0.0%) | 2.60 | 4380 | {"dropped_level_3": 5, "dropped_level_4": 4, "none": 1} |
| `threads=4,cache=1,keepswitches=1` | 10 | 2257 / 4574 / 5838 | 428 | 1746 | 17453 | 659 (3.6%) | 2.60 | 4279 | {"dropped_level_3": 5, "dropped_level_4": 4, "none": 1} |

- Faster building lets more of a level fit: at depth 3 all ten decisions reach depth 3 on 4 threads
  (9 of 10 on one); at depth 2 the full second turn fits in 7 of 10 (6 on one thread); at depth 4 the depth
  reached rises from 3.2 to 3.3.
- **With `keepswitches=1` depth 3 reaches 2.5 turns on average under 9000 ms at 0.1 ms per position**:
  level 3 is dropped (`dropped_level_3`) in the 5 heavy decisions of 10, those whose full depth-3 search
  takes 9 to 13 s (the budget-0 run above). The prediction is right about them and the budget holds
  (slowest 5.8 s). With `keepswitches=0` all ten reach depth 3. At pcsa's faster rates (its network's 0.035
  ms per position) more of them fit; at its slower ones (0.12 ms) fewer. If that is too slow: `keeptheirs=2`
  (fewer of their moves kept, to pay for the switches) or `keepswitches=0`; the owner decides with the tuning
  sweep.

## Cache hit rate (pcsa's options, shipped pool, the decisions above, `cache=1`)

| depth | keepswitches=0 | keepswitches=1 |
|---|---|---|
| 2 | 7.3% | (the same: no pruning) |
| 3 | 7.3% | 5.9% |
| 4 | 11.2% | 10.0% |

Hits are positions found again in a world within one call (hits / (positions + hits)), on the same line of
`between` positions and from the same parent. Where they come from: lines from one position whose end does
not depend on one side's choice (a faster side's knock-out before the other moves, a move that fails) reach
the same position, and the same replacements follow. A position searched further is shared only with the
same draw seed (its subtree depends on it), so most hits are at the last level.
