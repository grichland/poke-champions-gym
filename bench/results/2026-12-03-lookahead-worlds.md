# lookahead worlds per possible three, 3 Dec 2026 (0.9.0.dev3, branch lookahead-worlds)

Worlds: at least one per possible three of the opponent (10 / 4 / 1 after one / two / three have entered),
max(`worlds`, threes) in all, builds drawn stably from the battle's key, weighted mean over the worlds, the
opponent may switch to any of its world's three. No brings file (all threes equal). vs tower, seed 4411,
rig pool (`tools/rig/data/teams.json`), 1000 games, 16 threads. Margin: sqrt(p(1-p)/n).

## Win rate

| Player | Win rate | Margin | Steps | us per decision (16 threads) |
|---|---|---|---|---|
| `lookahead` on main (0.9.0.dev2, `2026-12-03-lookahead-mega.txt`) | 65.5% | 1.5 | 10379 | 22184 |
| `lookahead` (new default, worlds=5: 10 worlds at the first turns) | 62.4% | 1.5 | 10406 | 41566 |
| `lookahead@worlds=10` | 62.5% | 1.5 | 10405 | 58644 |
| `lookahead@worlds=20` | 62.9% | 1.5 | 10410 | 121601 |

```
players_run --a lookahead --b tower --games 1000 --seed 4411 --threads 16
lookahead vs tower: 1000 games, A 62.4% (A seat0 62.0%, A seat1 62.8%), turns mean 7.1 max 34, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1551 steps), refused trapped 0, steps 10406, 40 battles/s, 780 decisions/s
A stalling: over 20 turns 0.4%, of 6930 turn choices recovery 3.8% protect 1.3% switch 6.8%, Rest 10; A 41566 us per decision (16 threads)

players_run --a lookahead@worlds=10 --b tower --games 1000 --seed 4411 --threads 16
lookahead@worlds=10 vs tower: 1000 games, A 62.5% (A seat0 62.6%, A seat1 62.4%), turns mean 7.1 max 34, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9997, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1540 steps), refused trapped 0, steps 10405, 29 battles/s, 554 decisions/s
A stalling: over 20 turns 0.4%, of 6926 turn choices recovery 3.7% protect 1.2% switch 6.7%, Rest 9; A 58644 us per decision (16 threads)

players_run --a lookahead@worlds=20 --b tower --games 1000 --seed 4411 --threads 16
lookahead@worlds=20 vs tower: 1000 games, A 62.9% (A seat0 62.8%, A seat1 63.0%), turns mean 7.1 max 34, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9997, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1560 steps), refused trapped 0, steps 10410, 14 battles/s, 267 decisions/s
A stalling: over 20 turns 0.4%, of 6920 turn choices recovery 3.6% protect 1.3% switch 6.9%, Rest 13; A 121601 us per decision (16 threads)
```

## Time per decision, one thread

`lookahead_speed --name lookahead --games 30 --seed 1 --threads 1 --rounds 1 --also 'lookahead@worlds=10;lookahead@worlds=20;lookahead@depth=1,worlds=1'`
(262 decisions, 240 searched; main's default was 13.8 ms in `2026-12-03-lookahead-mega-speed.txt`):

```
best of 1: lookahead threads 1: 22763.8 us per decision, 24850.2 us per searched decision
best of 1: lookahead@worlds=10 threads 1: 30912.7 us per decision, 33745.4 us per searched decision
best of 1: lookahead@worlds=20 threads 1: 61360.3 us per decision, 66984.0 us per searched decision
best of 1: lookahead@depth=1,worlds=1 threads 1: 325.5 us per decision, 355.2 us per searched decision
```

## Reference lines (identical to main)

```
lookahead@depth=1,worlds=1 vs tower: 1000 games, A 56.0% (A seat0 55.0%, A seat1 57.0%), turns mean 7.2 max 42, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9995, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1552 steps), refused trapped 0, steps 10535, 1812 battles/s, 35269 decisions/s
lookahead@depth=1,worlds=1,megaonly=1 vs tower: 1000 games, A 56.4% (A seat0 55.6%, A seat1 57.2%), turns mean 7.2 max 42, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9995, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1565 steps), refused trapped 0, steps 10564, 1887 battles/s, 36823 decisions/s
pilot_stall vs tower: 2000 games, A 63.1% (A seat0 62.9%, A seat1 63.3%), turns mean 8.1 max 84, truncated 0, refusals 3, anomalies 0, check a 0, check b 0.9997, rebuild 4000/4000, prior0 0, truth 0, hidden 0 (512 games, 3571 steps), refused trapped 0, steps 22871, 815 battles/s, 17387 decisions/s
tower vs max_damage: 20000 games, A 50.7% (A seat0 50.3%, A seat1 51.0%), turns mean 6.1 max 81, truncated 0, refusals 0, anomalies 0, check a 0, check b 1.0000, rebuild 40000/40000, prior0 0, truth 0, hidden 0 (5024 games, 28589 steps), refused trapped 0, steps 190030, 23968 battles/s, 414675 decisions/s
```

## Reading

The three new settings are within one margin of each other (62.4 to 62.9%); all three are about 3 points
below main's default (65.5%): the difference (3.1 points) is about 1.4 times its margin (2.2). More worlds do not pay for their time here. The likely
cause of the drop is that the opponent in the search may now switch to an unseen member (at full HP), which
the maximin-like reply rule (`replies` 2) takes as a threat; this was not swept (one run each, no sweep by rule).

## Cause of the drop: the opponent switching to unseen members

`unseen=0` keeps the opponent in the search to the members that have entered (its forced replacement still
offers unseen ones when nothing else is left); worlds per three, weights and stable draws are unchanged. The
diagnostic (not committed) is `unseen=0` with builds redrawn at every decision from the request's seed, as on
main. `players_run --a <player> --b <opponent> --games 1000 --threads 16`; margin of a mean of k runs:
1.5 / sqrt(k).

| Player | vs tower, 4411..4415 | vs disciplined, 4411..4413 | vs best_matchup_max_damage, 4411..4413 |
|---|---|---|---|
| main default (coordinator's runs) | 64.4 ± 0.7 | | |
| `lookahead` (unseen=1) | 61.3 ± 0.7 (62.4 / 61.2 / 60.3 / 63.6 / 58.9, coordinator) | 62.7 ± 0.9 (62.0 / 62.8 / 63.2) | 62.7 ± 0.9 (60.9 / 62.8 / 64.4) |
| `lookahead@unseen=0` | 65.6 ± 0.7 (65.0 / 65.3 / 64.5 / 68.0 / 65.0) | 66.0 ± 0.9 (64.9 / 66.2 / 66.8) | 66.3 ± 0.9 (65.2 / 66.6 / 67.2) |
| diagnostic: `unseen=0`, builds redrawn per decision | 65.3 ± 0.7 (65.7 / 66.0 / 65.3 / 65.7 / 63.8) | | |

Seed 4411 vs tower, our turn choices (`players_run`'s stalling line):

| | switch | Protect | recovery | mean turns | over 20 turns | us per decision (16 threads) |
|---|---|---|---|---|---|---|
| main default | 8.5% | 1.6% | 3.8% | 7.1 | 0.4% | 22184 |
| unseen=1 | 6.8% | 1.3% | 3.8% | 7.1 | 0.4% | 41566 |
| unseen=0 | 8.3% | 1.4% | 4.1% | 7.1 | 0.3% | 29964 |

Reading: the whole drop comes from letting the opponent switch to unseen members. With `unseen=0` the new
worlds score 65.6 against main's 64.4 (difference 1.2 ± 1.0), and the stable draws are neutral against
redrawing (65.6 against 65.3, ± 1.0). unseen=1 does not turn passive: it switches less (6.8% against 8.3%)
and is as fast to finish games; a fresh unseen member at full HP as a reply makes our switches and
positions look worse, and the worst-replies rule (`replies` 2) weighs that threat in every world.

Conclusion: `unseen=0` is the default from this point (commit after 3b617a0); `unseen=1` stays as an
option for callers whose scoring weighs replies by likelihood. The lines above named `lookahead` were run
with `unseen=1`, the default at the time.

## Team preview: one Mega Stone holder

`players_run --a lookahead@onemega=1 --b tower --games 1000 --seed <s> --threads 16`, seeds 4411..4413, next to
the plain default (unseen=1) on the same seeds (4411 above; 4412 and 4413 from the coordinator's runs of this
branch, whose default play is unchanged):

| Player | 4411 | 4412 | 4413 | Mean ± margin |
|---|---|---|---|---|
| `lookahead` | 62.4 | 61.2 | 60.3 | 61.3 ± 0.9 |
| `lookahead@onemega=1` | 62.8 | 64.0 | 64.1 | 63.6 ± 0.9 |

Over the shipped-pool previews of the test (`onemega_brings_one_stone_holder`), the rule changes the three in
76 of 158 previews with a stone holder. The gain, 2.3 ± 1.2 points, is under twice its margin.
