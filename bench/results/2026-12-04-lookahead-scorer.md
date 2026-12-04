# lookahead with a scorer, 4 Dec 2026 (branch lookahead-scorer, from 0.9.0.dev3)

A caller's scorer in place of lookahead's reward (`contracts/SCORER.md`): depth 1, every world's root and
every (our action, their choice) leaf in one batch of MODEL.md arrays with the world's builds as the
opponent's sets; the root's odds mapped onto the world's choices; 0.8 x odds-weighted + 0.2 x worst.
Sections 1 and 2 are the morning's (contract 0.1: one step per pair, no history); sections 4 to 6 the
afternoon's (0.2: replacements played on to our next turn request, history sent by CG, the Python binding).
The afternoon's machine was busier: the plain engine step took 9.5 us against 5.0 us in the morning.

## 1. What building the positions costs (one thread)

A leaf's arrays: our Battle at the request as a Builder, our order, the step's events for our seat, the next
request, then `observe` with the world's three as the truth. Proven against real games by
`env/tests/scorer.rs` (`a_searched_step_gives_the_real_next_observation`: 240 random games, 4111 of 4111
steps followed by our request give the real next request's Battle and arrays, 465 of them replace requests;
the Battle also in the 470 steps after which we were not asked; 7 differences in 6 steps, all under an
Illusion user's disguise, which a fresh emitter does not know, none with the game's own emitter).

```
scorer_cost --games 500 --seed 1
500 games of lookahead vs tower (seed 1): 4062 searched decisions recorded in 66.1 s
decisions measured 4062 (456 replace, 9585 positions there)
our actions A                      mean       5.2  median       5.0  p90       9.0  p99      10.0  max      10.0
their choices B (per world)        mean       3.9  median       4.0  p90       8.0  p99       8.0  max       9.0
their choices B, unseen=1          mean       4.9  median       5.0  p90       8.0  p99      10.0  max      10.0
worlds W                           mean       6.5  median       5.0  p90      10.0  p99      10.0  max      10.0
positions per decision             mean     157.5  median     105.0  p90     370.0  p99     770.0  max     810.0
positions per decision, unseen=1   mean     201.6  median     130.0  p90     490.0  p99     970.0  max    1010.0
leaves 613037 (game over at 21776), roots 26575, arrays built 617831
us per leaf: step with events and request 11.36 (plain engine step 4.97); us per array set 6.73 (damage off 1.77); us per root view 4.40
us per decision (root views, leaves, arrays) mean    2767.4  median    1723.5  p90    6506.1  p99   15269.1  max   25905.9
us per decision allocating the arrays 47.9
```

Positions = sum over worlds of (1 + A x B), one draw per pair. Per position about 18 us (11.4 for the step,
its events and the request, 6.7 for the arrays), against 5.0 us for the engine step the search takes anyway.

## 2. Plumbing check: the material scorer against tower

`env::scorer::Material`: HP fractions (F3-1) plus Pokémon standing (G1-4) per side, ours less theirs over 6,
uniform odds over their live `opp_prior` actions. Not a strength claim.
`players_run --a lookahead --b tower --games 1000 --seed <s> --threads 8 --a-scorer material`.
Margin: sqrt(p(1-p)/n).

| Seed | Win rate | Margin | Positions per searched decision | Steps |
|---|---|---|---|---|
| 4411 | 57.2% | 1.6 | 152.2 | 11028 |
| 4412 | 55.8% | 1.6 | 152.4 | 10967 |
| 4413 | 55.7% | 1.6 | 151.6 | 10897 |
| mean | 56.2% | 0.9 | | |

Scorer calls equal searched decisions in every run (8401, 8366, 8356), 0 errors; game-over leaves not asked
5.6 to 5.7 per searched decision.

```
lookahead vs tower: 1000 games, A 57.2% (A seat0 56.8%, A seat1 57.6%), turns mean 7.7 max 30, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9996, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1650 steps), refused trapped 0, steps 11028, 260 battles/s, 5328 decisions/s
A scorer: 8401 searched decisions of 9141 asked, 152.2 positions per searched decision (5.6 game-over leaves not asked), 8401 calls, 0 errors; ms per decision (all asked): total 3.212 = search 0.137 + arrays 3.069 + scorer 0.006
lookahead vs tower: 1000 games, A 55.8% (A seat0 55.6%, A seat1 56.0%), turns mean 7.6 max 78, truncated 0, refusals 4, anomalies 0, check a 0, check b 0.9993, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1703 steps), refused trapped 0, steps 10967, 244 battles/s, 4956 decisions/s
A scorer: 8366 searched decisions of 9136 asked, 152.4 positions per searched decision (5.7 game-over leaves not asked), 8366 calls, 0 errors; ms per decision (all asked): total 3.325 = search 0.141 + arrays 3.178 + scorer 0.006
lookahead vs tower: 1000 games, A 55.7% (A seat0 56.2%, A seat1 55.2%), turns mean 7.6 max 28, truncated 0, refusals 5, anomalies 0, check a 0, check b 0.9992, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1587 steps), refused trapped 0, steps 10897, 244 battles/s, 4943 decisions/s
A scorer: 8356 searched decisions of 9068 asked, 151.6 positions per searched decision (5.7 game-over leaves not asked), 8356 calls, 0 errors; ms per decision (all asked): total 3.348 = search 0.148 + arrays 3.193 + scorer 0.008
```

(`arrays` in these three lines is the positions' building: steps, events and arrays; the label was renamed
before the one-thread run.)

Time per decision on one thread (`--threads 1`, seed 4411, 1000 games; another game set than the 8-thread
run, as the seeds are per thread), per asked decision (9284 asked, 8521 searched):

| Part | ms |
|---|---|
| search (worlds, States, choices, mapping, blend) | 0.118 |
| positions (steps with their events, arrays) | 2.803 |
| scorer (material) | 0.006 |
| total | 2.927 |

```
lookahead vs tower: 1000 games, A 54.7% (A seat0 53.2%, A seat1 56.2%), turns mean 7.8 max 35, truncated 0, refusals 5, anomalies 0, check a 0, check b 0.9995, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (250 games, 1787 steps), refused trapped 0, steps 11117, 36 battles/s, 742 decisions/s
A scorer: 8521 searched decisions of 9284 asked, 151.0 positions per searched decision (6.0 game-over leaves not asked), 8521 calls, 0 errors; ms per decision (all asked): total 2.927 = search 0.118 + positions (steps, events, arrays) 2.803 + scorer 0.006
```

## 3. Unchanged without a scorer

Run on the morning's code and again on the final code of contract 0.2: the same two lines both times.

```
players_run --a lookahead --b tower --games 1000 --seed 4411 --threads 16
lookahead vs tower: 1000 games, A 65.0% (A seat0 64.6%, A seat1 65.4%), turns mean 7.1 max 28, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1567 steps), refused trapped 0, steps 10444, 63 battles/s, 1214 decisions/s
players_run --a tower --b max_damage --games 20000 --seed 8001 --threads 24 --cap 300 --replace-after-rows
tower vs max_damage: 20000 games, A 50.7% (A seat0 50.3%, A seat1 51.0%), turns mean 6.1 max 81, truncated 0, refusals 0, anomalies 0, check a 0, check b 1.0000, rebuild 40000/40000, prior0 0, truth 0, hidden 0 (5024 games, 28581 steps), refused trapped 0, steps 190030, 38493 battles/s, 665979 decisions/s
```

## 4. Contract 0.2: positions and time (Rust, one thread)

`scorer_cost --games 500 --seed 1` (the same 4062 recorded decisions as section 1), the search with the
material scorer, every request of ours stored for the history:

```
search with the material scorer, history 0 (4062 decisions, lines left out at the cap 0):
  positions                        mean     181.8  median     105.0  p90     424.0  p99     948.0  max    1361.0
  of them history                  mean       0.0  median       0.0  p90       0.0  p99       0.0  max       0.0
  of them through replacements     mean      69.4  median      27.0  p90     206.0  p99     498.0  max    1040.0
  us building the positions        mean    8046.2  median    4633.9  p90   19512.3  p99   46926.4  max   71840.3
  us in the scorer (Rust material) mean      13.9  median       7.6  p90      32.6  p99      80.0  max     434.4
search with the material scorer, history 15 (4062 decisions, lines left out at the cap 0):
  positions                        mean     205.9  median     142.0  p90     434.0  p99     948.0  max    1361.0
  of them history                  mean      24.1  median      20.0  p90      50.0  p99      75.0  max     150.0
  of them through replacements     mean      69.4  median      27.0  p90     206.0  p99     498.0  max    1040.0
  us building the positions        mean    8515.6  median    5321.3  p90   20091.5  p99   43110.5  max   70482.5
  us in the scorer (Rust material) mean      15.9  median      10.6  p90      34.3  p99      77.6  max     190.8
```

The same run's section-1 part (the 0.1 positions) took 5069 us per decision on the mean against 2767 us
in the morning (21.1 us per step with events against 11.4; plain step 9.5 against 5.0): the machine was
about 1.9 times slower. History 15 adds 24.1 positions and 0.47 ms per decision on the mean.

## 5. Contract 0.2: the material scorer against tower (Rust)

`players_run --a lookahead --b tower --games 1000 --seed <s> --threads 8 --a-scorer material` (history 0).

| Seed | Win rate | Margin | Positions per searched decision | Steps |
|---|---|---|---|---|
| 4411 | 57.3% | 1.6 | 184.1 | 10919 |
| 4412 | 55.2% | 1.6 | 184.4 | 10948 |
| 4413 | 56.2% | 1.6 | 182.4 | 10945 |
| mean | 56.2% | 0.9 | | |

```
lookahead vs tower: 1000 games, A 57.3% (A seat0 55.8%, A seat1 58.8%), turns mean 7.6 max 23, truncated 0, refusals 4, anomalies 0, check a 0, check b 0.9992, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1631 steps), refused trapped 0, steps 10919, 115 battles/s, 2339 decisions/s
A scorer: 8348 searched decisions of 9036 asked, 184.1 positions per searched decision (5.6 game-over leaves not asked), 8348 calls, 0 errors; ms per decision (all asked): total 7.392 = search 0.273 + positions (steps, events, arrays) 7.103 + scorer 0.016
lookahead vs tower: 1000 games, A 55.2% (A seat0 54.8%, A seat1 55.6%), turns mean 7.6 max 78, truncated 0, refusals 4, anomalies 0, check a 0, check b 0.9991, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1703 steps), refused trapped 0, steps 10948, 128 battles/s, 2611 decisions/s
A scorer: 8382 searched decisions of 9116 asked, 184.4 positions per searched decision (5.8 game-over leaves not asked), 8382 calls, 0 errors; ms per decision (all asked): total 6.518 = search 0.247 + positions (steps, events, arrays) 6.257 + scorer 0.014
lookahead vs tower: 1000 games, A 56.2% (A seat0 56.2%, A seat1 56.2%), turns mean 7.7 max 44, truncated 0, refusals 6, anomalies 0, check a 0, check b 0.9989, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1593 steps), refused trapped 0, steps 10945, 109 battles/s, 2221 decisions/s
A scorer: 8435 searched decisions of 9108 asked, 184.4 positions per searched decision (5.8 game-over leaves not asked), 8435 calls, 0 errors; ms per decision (all asked): total 7.411 = search 0.268 + positions (steps, events, arrays) 7.128 + scorer 0.015
```

(ms per decision here are per thread with 8 threads on the busy machine.)

## 6. Contract 0.2 from Python: the material scorer against tower (one thread)

`PYTHONPATH=python python bench/python/scorer_run.py --games 300 --seed 4411 --history 15`: a
`ScorerPlayer` with `champions_gym.scorer.Material(history=15)` (numpy), through `play_games` (16 games at
a time through one player), half the games in each seat.

```
lookahead (Material, history 15) vs tower: 300 games, win rate 53.7% +- 2.9, wall 18.1 s, errors 0
decisions asked 2848, searched 2637, calls 2637; per searched decision: positions 210.0 (history 27.6, through replacements 72.8), game-over lines 5.6, lines left out at the cap 0
ms per decision asked: total 6.142 = search 0.212 + positions (steps, events, arrays) 4.652 + scorer call 1.278
```

The scorer call (1.28 ms per decision asked) holds the batch's copy into Python (about 8 KB per position),
the numpy views, the material sums and the answers read back. The same run with `--history 0` (the same
games: the material scorer does not read the history, and each request's search is seeded from its own id)
measured 5.742 ms for the positions and 1.448 ms for the call: the machine's load varied by more than the
history's cost between the two runs, so the history's cost is read from section 4 instead.
