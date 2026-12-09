# `innerblend` and `rootmargin`: two options of the deeper search with a scorer (SCORER.md 0.7.2)

6 Dec 2026, branch innerblend (from 977908f, 0.9.0.dev12). Every run here ran at below-normal priority in a
logged window while pcsa played live on the machine: Material runs on 1 lookahead thread, replays with pcsa's
network on 2 lookahead threads and 1 torch thread with `CG_LOOKAHEAD_MEMORY_MB=2048`, all with `budget_ms=0`
(repeatable). Replays: pcsa's real scorer (`pcsa.network.scorer:Scorer`, league-trained-00400) through pcsa's
own interpreter (read-only), the recorded messages of `C:\Users\<name>\Code\pcsa\output\runs` (read-only), the
investigators' copies of pcsa's builds and brings files (bebd4a0 as played, and "now", pcsa 0dfcc8e).
Rows: `2026-12-06-innerblend-bug3.jsonl`, `2026-12-06-rootmargin-flagged.jsonl`; logs `2026-12-06-ib-*.log`.

Both options are off by default: `innerblend` defaults to `blend`, `rootmargin` to 0. Every pinned digest holds
(section 4).

## 1. `innerblend`: the blend below the root (pcsa's bug 3, SYNTHESIS F2)

The backup at a position of ours below the root (the second turn on) used `blend` like the root, so with
`blend=0.5` the worst-case term is applied once per level: at depth 3 a rare reply two turns ahead pulls a line
down twice. `innerblend` takes the place of `blend` in that backup only (each searched position's replies and the
opponent's replacements in its lines); the root's own scores, its replacements and the depth-1 scores that rank
`rootkeep` keep `blend`. The tree is the same (no position asked differs), so it costs nothing.

Bug 3: run 20261205-174747, battle 3, turn 4 (Skarmory at +2 Def; we chose switch Golisopod, the owner wanted
Gholdengo). Live player string of the time (`depth=3,worlds=24,blend=0.5,rules=1,maxsame=4,maxswitches=2,
onemega=1,unseen=1`), `budget_ms=0`:

| builds | options | Outrage | Golisopod | Gholdengo | choice | positions |
|---|---|---|---|---|---|---|
| bebd4a0 (as played) | dev10's (`keepswitches=0,berry=0,sash=0,clause=0`) | 0.1106 | **0.3419** | 0.3140 | Golisopod (as live) | 8,785 |
| bebd4a0 | same, `innerblend=0.8` | 0.1729 | 0.4211 | **0.4502** | Gholdengo (+0.029) | 8,785 |
| bebd4a0 | same, `innerblend=1` | 0.2175 | 0.4712 | **0.5247** | Gholdengo (+0.054) | 8,785 |
| bebd4a0 | dev12 defaults | 0.1106 | **0.3419** | 0.3140 | Golisopod | 8,785 |
| bebd4a0 | dev12, `innerblend=0.8` | 0.1729 | 0.4211 | **0.4502** | Gholdengo (+0.029) | 8,785 |
| bebd4a0 | dev12, `innerblend=1` | 0.2175 | 0.4712 | **0.5247** | Gholdengo (+0.054) | 8,785 |
| bebd4a0 | dev12, `blend=0.8` (pcsa's config now) | 0.1918 | 0.4473 | **0.5011** | Gholdengo (+0.054) | 8,785 |
| now (0dfcc8e) | dev12 defaults | 0.0982 | **0.3285** | 0.2943 | Golisopod | 8,867 |
| now | dev12, `innerblend=0.8` | 0.1625 | 0.4096 | **0.4300** | Gholdengo (+0.020) | 8,867 |
| now | dev12, `innerblend=1` | 0.2080 | 0.4650 | **0.5032** | Gholdengo (+0.038) | 8,867 |
| now | dev12, `blend=0.8` | 0.1809 | 0.4385 | **0.4834** | Gholdengo (+0.045) | 8,867 |

The first row reproduces the live numbers exactly. `innerblend=0.8` and `1` keep `blend=0.5` at the root and
flip the choice to Gholdengo, with either builds table; the margins (0.02-0.05) are larger than the depth-3
margin for Golisopod (0.028-0.034). (With `keepswitches=1` the depth-3 tree, about 35,000 positions, did not fit
the 2,048 MiB bound of these replays: level 3 was dropped, `cut_reason` "memory", so those rows, in the jsonl, are
depth 2.) The choice between `blend=0.8` everywhere and `blend=0.5,innerblend=0.8` or `1` is pcsa's A/B
(SYNTHESIS step 3).

Held by `env/tests/scorer_depth.rs` `inner_blend_backs_up_below_the_root`: depth 2 equals a plain recursion with
`blend` at the root and `innerblend` below it, for (0.5, 1), (0.8, 0) and (1, 0.3), 25 decisions each (75
decisions, 15 replace requests); the notes give both blends.

## 2. Root comparability and `rootmargin`

**(a) The choice is made among the kept actions only, and was already.** From depth 3 (and at depth 2 when the
budget prunes level 2) only the best `rootkeep` root actions by their depth-1 score are searched deeper.
`LookaheadPlayer::search` chooses among the actions with `kept` true (`scored.kept`); an action not kept shows
its depth-1 score in `notes.search` for information only. When nothing was searched deeper (every root line
ended, or the budget or memory bound dropped level 2) every action keeps its depth-1 score and every one can be
chosen. So no depth-1 score is ever compared with a deeper one. Held by `depth_three_plays_games` (every action
chosen in 6 games was kept), `pruning_bounds_and_our_odds` and the new `root_margin_keeps_near_ties`. Example of
why this matters (pingpong turn 11, `blend=0.5`, "now"): Thunderbolt, not kept, shows -0.9322, above the kept
Shadow Ball's deep -0.9356; searched deeper (`rootmargin=0.05`) its own score is -0.9405, below both.

**(b) `rootmargin` and `rootmax`.** The ranking for `rootkeep` uses depth-1 scores, which sit well below the
deeper ones and are noisy (pcsa: whether Garchomp is kept at the emboar decision depends on the seed). With
`rootmargin` above 0, besides the best `rootkeep`, every root action whose depth-1 score is within `rootmargin` of
the best depth-1 score is searched deeper too, the best first, until `rootmax` are kept in all (never fewer
than `rootkeep`). `rootmargin=0` is the rule before, whatever `rootmax`.

### Material, simulated decisions

`measure_root_margin` (`env/tests/scorer_depth.rs`, ignored; `cargo test --release -p env --test scorer_depth
-- --ignored measure_root_margin --nocapture`): tower's decisions with more than one action in 12 games against
max damage (seed 41; 87 decisions), depth 3, 3 worlds, `keepswitches=0`, `budget_ms=0`, one thread, Material's
-1..1 scale. "Agrees with rootkeep=11": the choice equals the one with every root action searched deeper (the
fair comparison). ms are wall time on a loaded machine (noisy); positions are exact.

`blend=0.8` (default), `unseen=0` (`2026-12-06-ib-m1.log`, arms of the first version of the test; the window's 10
minutes ended in its second configuration, which `-m3` then ran alone):

| arm | root actions searched (mean) | decisions with an action added | positions | x rootmargin=0 | choice differs from rootmargin=0 | agrees with rootkeep=11 |
|---|---|---|---|---|---|---|
| rootmargin=0 (today) | 2.87 | 0 | 403,336 | 1.00 | 0 | 73 of 87 |
| rootmargin=0.01 | 2.90 | 1 | 405,954 | 1.01 | 0 | 73 of 87 |
| rootmargin=0.02 | 2.91 | 2 | 405,954 | 1.01 | 0 | 73 of 87 |
| rootmargin=0.05 | 3.16 | 15 | 445,242 | 1.10 | 2 | 75 of 87 |
| rootmargin=0.1 | 3.55 | 29 | 517,928 | 1.28 | 8 | 81 of 87 |
| rootmargin=0.05, rootmax=11 | 3.18 | 15 | 449,722 | 1.12 | 3 | 76 of 87 |
| rootmargin=0.1, rootmax=11 | 3.67 | 29 | 540,917 | 1.34 | 9 | 82 of 87 |
| rootkeep=11 | 5.01 | 72 | 769,941 | 1.91 | 14 | 87 of 87 |

`blend=0.5,unseen=1` (pcsa's shape; `2026-12-06-ib-m3.log`):

| arm | root actions searched (mean) | decisions with an action added | positions | x rootmargin=0 | choice differs from rootmargin=0 | agrees with rootkeep=11 |
|---|---|---|---|---|---|---|
| rootmargin=0 (today) | 2.87 | 0 | 462,793 | 1.00 | 0 | 73 of 87 |
| rootmargin=0.02 | 2.91 | 3 | 465,374 | 1.01 | 0 | 73 of 87 |
| rootmargin=0.05 | 3.16 | 19 | 517,229 | 1.12 | 3 | 76 of 87 |
| rootmargin=0.1 | 3.62 | 34 | 628,835 | 1.36 | 8 | 81 of 87 |
| rootmargin=0.2 | 4.24 | 55 | 761,055 | 1.64 | 12 | 85 of 87 |
| rootmargin=0.1, rootmax=11 | 3.68 | 34 | 640,056 | 1.38 | 9 | 82 of 87 |
| rootkeep=11 | 5.01 | 72 | 876,074 | 1.89 | 14 | 87 of 87 |

Read: with `rootkeep=3` the pruned root disagrees with the full root in 14 of 87 decisions (16%). The margin
recovers them roughly in proportion to its cost: 0.05 recovers 3 for +12% positions, 0.1 recovers 8 for +36%,
0.2 recovers 12 for +64%; `rootkeep=11` costs +89%. `rootmax` 6 against 11 changes little (one decision at
0.05 and at 0.1) and bounds the worst case at twice `rootkeep=3`.

### pcsa's flagged positions (real network, "now" builds, depth 3, 24 worlds, `keepswitches=0`, `unseen=1`)

| position | blend | rootmargin 0 | 0.05 | 0.1 |
|---|---|---|---|---|
| emboar (174747 b1 t5) | 0.8 | Garchomp 0.909, kept SB/MIR/Garchomp; 12,892 pos | + Recover kept (0.891); Garchomp; 16,456 pos | all 6 kept: level 3 **dropped by the memory bound** (2,048 MiB): depth 2, Shadow Ball 0.855 |
| emboar | 0.5 | Shadow Ball 0.870, Garchomp not kept (0.515 one turn) | same (no action within 0.05) | Garchomp kept: 0.857 deep, Shadow Ball 0.870 stays |
| primarina (170015 b1 t2) | 0.8 / 0.5 | Thunderbolt; switches not kept | nothing added | nothing added |
| pingpong t9 (170015 b6) | 0.8 / 0.5 | Gholdengo | nothing added | nothing added |
| pingpong t10 | 0.8 / 0.5 | Nasty Plot (dev12's `noboostko` fix) | nothing added | nothing added |
| pingpong t11 | 0.8 | Nasty Plot -0.833 | nothing added | Thunderbolt kept, -0.885; Nasty Plot |
| pingpong t11 | 0.5 | Nasty Plot -0.923; Thunderbolt not kept shows -0.932 | Thunderbolt kept, -0.941; Nasty Plot | same |

(Primarina's level 3 did not fit the 2,048 MiB bound of these replays at any margin: depth 2 throughout.) No
flagged choice changes with `rootmargin` 0.05 or 0.1 when the search reaches depth 3; at the emboar decision
the extra root actions pushed level 3 past the memory bound, and the shallower search changed the choice.

### Defaults

`rootmargin` stays 0 (the search of 0.9.0.dev12, bit for bit). Its benefit is real but proportional to its cost
(section above), and with a budget (pcsa's `budget_ms=9000`) or the memory bound the extra positions can drop the
last level, which changes more than the margin fixes (emboar). Whether 0.05 to 0.1 wins games under the live
budget is a tune_lookahead A/B. `rootmax` defaults to 6: at 0.05 and 0.1 it cuts almost nothing that 11 keeps
and caps the cost at about twice the positions of `rootkeep=3`.

## 3. Cost

`innerblend`: none (the same positions; one blend per backup either way). `rootmargin`: the positions above, only
when an action is added; `rootmargin=0` runs `top` exactly as before.

## 4. Defaults unchanged

`env/tests/scorer_budget.rs` `the_new_options_at_their_defaults_are_unchanged`: `innerblend=0.8` (= `blend`),
`rootmargin=0,rootmax=11` and `innerblend=0.8,rootmargin=0,rootmax=1` give `DIGESTS` bit for bit (depth 2 and 3:
every batch, score, step); `blend=0.5,innerblend=0.5` equals `blend=0.5`; `innerblend=0.9` changes both digests;
`rootmargin=2,rootmax=11` leaves depth 2 alone and changes depth 3. `env/tests/scorer_depth.rs`
`depth_one_ignores_the_new_options`: depth 1 with `innerblend=0.2,rootmargin=1,rootmax=11` gives `GOLDEN`. The
whole suite passes, every pinned digest included, in groups under a Windows job capping each process at 4,096 MiB
of committed memory (logs `2026-12-06-ib-g*.log` and `-py*.log`): the workspace and env's unit tests (g1),
`scorer` and `scorer_depth` (g2a), `scorer_budget` (g2b), g3, g4a, g4b, `search_speed` one test at a time (g5s,
peak 4,028 MiB; run with two test threads it passed the cap, g5) and the Python tests (190 + the slow one). One
test could not run under the cap: `restore.rs`
`same_save_and_seed_give_the_same_game_in_any_slot_and_thread_count` (a failed allocation past 4,096 MiB, g4r;
0.9.0.dev12's run peaked at 5.8 GiB there). It does not touch lookahead; the other four tests of `restore.rs`
pass.
