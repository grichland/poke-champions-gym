# Doubles plan, phase C6: collection speed of the per-seat mode with the open observation

Branch `doubles-c1` on top of commit `1e8ed7e`, the working tree with phases C1, C2 and C5. A release build.
Development desktop, 32 logical processors. The machine was not quiet: editors and agents were running, no
other build or benchmark; each row carries the processor load read at its start (0.01 to 0.18). Not a speed
baseline for other machines.

What is measured: Champions Gym's share of collecting training games, with no network. Per step:
`observe_open` of every game's pending seat into reused arrays, a uniformly random legal pair per game from
the observed `pair_mask`, `act`, `results()`. Shipped doubles pool, default ruleset, the random picker at
preview, 20 s a cell after 3 s of warm-up. A decision is an asked seat decision (22.1 a game, 10.0 turns a
game with random play).

Tools: `doubles_collect_speed` (Rust, `bench`) and `bench/python/doubles_collect_speed.py` (the same loop
through the public Python calls with numpy). `--sweep` of each was run twice.

## Rust loop

N = games in flight, T = threads. Two runs; µs per decision and shares are of the first run.

| N | T | Decisions/s (run 1, run 2) | Seconds for 9,000 games (run 1, run 2) | Spread | µs observe | µs draw | µs act | % observe | % draw | % act | MB written a step |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 256 | 1 | 20,261, 19,819 | 9.81, 10.02 | 2.1% | 24.98 | 1.38 | 22.99 | 50.6 | 2.8 | 46.6 | 7.6 |
| 256 | 8 | 113,782, 110,153 | 1.76, 1.82 | 3.4% | 3.51 | 1.34 | 3.94 | 39.9 | 15.2 | 44.9 | 7.6 |
| 256 | 16 | 130,646, 131,577 | 1.53, 1.52 | 0.7% | 2.86 | 1.34 | 3.46 | 37.3 | 17.5 | 45.2 | 7.6 |
| 512 | 1 | 20,019, 19,554 | 9.95, 10.20 | 2.5% | 25.44 | 1.38 | 23.14 | 50.9 | 2.8 | 46.3 | 15.2 |
| 512 | 4 | 69,833, 69,063 | 2.85, 2.88 | 1.1% | 6.56 | 1.34 | 6.42 | 45.8 | 9.3 | 44.8 | 15.2 |
| 512 | 8 | 119,814, 116,196 | 1.67, 1.72 | 3.0% | 3.37 | 1.33 | 3.65 | 40.4 | 15.9 | 43.7 | 15.2 |
| 512 | 16 | 150,653, 145,003 | 1.33, 1.38 | 3.8% | 2.41 | 1.39 | 2.84 | 36.3 | 20.9 | 42.8 | 15.2 |
| 512 | 24 | 165,304, 158,891 | 1.21, 1.26 | 4.1% | 2.03 | 1.41 | 2.60 | 33.6 | 23.4 | 43.0 | 15.2 |
| 1024 | 1 | 20,042, 19,546 | 9.96, 10.22 | 2.6% | 25.54 | 1.37 | 22.98 | 51.2 | 2.7 | 46.1 | 30.3 |
| 1024 | 8 | 120,482, 118,566 | 1.65, 1.68 | 1.8% | 3.46 | 1.32 | 3.52 | 41.7 | 15.9 | 42.4 | 30.3 |
| 1024 | 16 | 147,355, 158,392 | 1.35, 1.26 | 7.1% | 2.62 | 1.51 | 2.65 | 38.6 | 22.3 | 39.1 | 30.3 |
| 2048 | 1 | 19,967, 19,759 | 10.00, 10.11 | 1.1% | 25.63 | 1.36 | 23.09 | 51.2 | 2.7 | 46.1 | 60.7 |
| 2048 | 8 | 119,326, 117,925 | 1.67, 1.69 | 1.2% | 3.55 | 1.33 | 3.51 | 42.3 | 15.8 | 41.8 | 60.7 |
| 2048 | 16 | 162,017, 165,284 | 1.23, 1.21 | 1.7% | 2.30 | 1.36 | 2.51 | 37.3 | 22.1 | 40.6 | 60.7 |

In every cell: engine problems 0, illegal draws 0, games ended before either seat had a choice 0, `results()`
below 0.01 µs a decision. One observation is 31,059 bytes. Peak working set 25 to 109 MB. Games stopped by the
step cap (1,000 steps): 0 to 20 a cell, about 2 in 10,000 games of random play.

The two runs agree within 10% in every cell (worst 7.1%), so no third run was needed.

The pair draw runs on the calling thread at every thread count: it is the tool's cost, not the environment's,
and it is what limits the scaling above 8 threads.

## Python loop

N = 512. `observe`: the loop above. `copy`: every array of the step is also copied into a second set of
preallocated arrays, as a store would. `gather`: also a fancy-index copy of the asked games' rows into
contiguous arrays.

| Variant | T | Decisions/s (run 1, run 2) | Seconds for 9,000 games (run 1, run 2) | Spread | µs observe | µs draw | µs act | µs copy | µs gather |
|---|---|---|---|---|---|---|---|---|---|
| observe | 8 | 87,582, 85,459 | 2.27, 2.33 | 2.6% | 3.44 | 4.12 | 3.74 | | |
| copy | 8 | 68,578, 67,985 | 2.90, 2.93 | 1.0% | 3.64 | 4.24 | 4.01 | 2.55 | |
| gather | 8 | 41,337, 41,487 | 4.81, 4.79 | 0.4% | 3.77 | 4.49 | 4.33 | 2.26 | 9.18 |
| observe | 16 | 95,731, 93,794 | 2.08, 2.13 | 2.4% | 2.75 | 4.52 | 3.04 | | |
| copy | 16 | 78,204, 76,810 | 2.54, 2.59 | 2.0% | 2.76 | 4.62 | 3.17 | 2.09 | |
| gather | 16 | 46,477, 45,417 | 4.28, 4.38 | 2.3% | 2.73 | 4.56 | 3.27 | 2.18 | 8.62 |

The calls cost the same from Python as from Rust (observe 3.4 against 3.4 µs, act 3.7 against 3.7 µs at 8
threads). What Python adds is the numpy pair draw (4.1 µs against 1.3) and whatever the caller does with the
arrays: a plain copy of a step costs 2.1 to 2.6 µs a decision, a fancy-index gather 8.6 to 9.2 µs.

## Three collectors at once

N = 512, T = 8, 60 s each, the Rust loop: three processes started together, then one alone.

| | Decisions/s each | Seconds for 9,000 games, each | µs observe | µs act |
|---|---|---|---|---|
| Three at once | 82,326, 82,644, 82,726 | 2.43, 2.41, 2.41 | 5.0 | 5.5 |
| One alone | 111,089 | 1.80 | 3.7 | 4.0 |

Three collectors together finish 9,000 games in 0.8 s (3,000 each); each runs at 74% of its speed alone.

## Against singles and the budget

Singles collects 9,000 games in 92 to 132 s in its training run logs (the plan's "about 130 s"), and that time
includes the network's forward passes. Singles figures of the environment alone, from this repository (measured
in November on another machine, not comparable to the row): `README.md` "Speed" gives 41,000 decisions/s on 1
thread and 353,000 on 24 with the observation at 4,096 games; `2026-11-18-full-speed-rust.jsonl` gives 16.1 µs
an observation at 1 thread.

| Cell | Environment's share of 9,000 games | Left of 130 s |
|---|---|---|
| Rust loop, N = 512, T = 8 | 1.7 s | 128.3 s |
| Python `observe`, N = 512, T = 8 | 2.3 s | 127.7 s |
| Python `copy`, N = 512, T = 8 | 2.9 s | 127.1 s |
| Python `gather`, N = 512, T = 8 | 4.8 s | 125.2 s |
| Rust loop, one thread | 10.0 s | 120.0 s |

9,000 games are about 199,000 decisions; 130 s allows 653 µs a decision. The environment with the open
observation takes 7 to 9 µs of it at 8 threads and 50 µs on one thread. The limit set for this phase (a
profile and a reduction round if the share at N = 512, T = 8 is above 40 s) is not reached. The time of a
doubles iteration will be the network's.

Per decision on one thread the doubles observation costs 25 µs (31 KB written) and a doubles step 23 µs.

## Tests

`bench/tests/doubles_collect_speed.rs` (2) and `python/tests/test_doubles_collect_speed.py` (4) pass; they are
in the whole-suite runs of `2026-12-08-doubles-c5-gate.md`, which also shows the reference lines unchanged.
