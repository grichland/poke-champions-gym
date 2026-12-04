# lookahead rule masks, 3 Dec 2026 (0.9.0.dev3, branch lookahead-masks)

`lookahead@rules=1` (every rule mask, limits 3, mirrors of Primarina; `env/src/masks.rs`) next to plain
`lookahead` (depth 2, five worlds) against tower and disciplined, seeds 4411 to 4413, 1000 games each, rig
pool (`tools/rig/data/teams.json`), 16 threads. Margin: sqrt(p(1-p)/n). Same seed, same teams and seats for
both players.

## Win rate

| Opponent | Seed | `lookahead` | `lookahead@rules=1` |
|---|---|---|---|
| tower | 4411 | 62.4% (1.5) | 62.7% (1.5) |
| tower | 4412 | 61.2% (1.5) | 61.3% (1.5) |
| tower | 4413 | 60.3% (1.5) | 60.1% (1.5) |
| tower | all, 3000 games | 61.3% (0.9) | 61.4% (0.9) |
| disciplined | 4411 | 62.0% (1.5) | 62.5% (1.5) |
| disciplined | 4412 | 62.8% (1.5) | 63.3% (1.5) |
| disciplined | 4413 | 63.2% (1.5) | 63.3% (1.5) |
| disciplined | all, 3000 games | 62.7% (0.9) | 63.0% (0.9) |

## How often each rule closed something

Decisions (turn and replace requests of `lookahead`) at which each rule closed at least one action, per 1000
decisions (`a_fired`, `mask_*` over `decisions`):

| Rule | tower 4411 | tower 4412 | tower 4413 | disciplined 4411 | disciplined 4412 | disciplined 4413 |
|---|---|---|---|---|---|---|
| null_move | 129.6 | 121.5 | 125.3 | 133.4 | 129.1 | 131.4 |
| wasted_self | 53.5 | 64.1 | 59.7 | 52.5 | 55.9 | 58.0 |
| boost_ko | 31.6 | 29.5 | 30.6 | 30.9 | 32.2 | 34.3 |
| failing_status | 24.4 | 23.0 | 21.3 | 25.3 | 22.2 | 24.3 |
| same_move | 16.8 | 16.1 | 16.1 | 13.6 | 11.3 | 14.2 |
| double_protect | 8.0 | 9.8 | 7.7 | 7.9 | 8.5 | 9.9 |
| redundant_field | 2.6 | 6.1 | 4.2 | 4.9 | 12.0 | 5.9 |
| mirror | 2.8 | 5.1 | 1.3 | 2.4 | 4.7 | 1.8 |
| heals | 1.3 | 2.1 | 0.8 | 1.6 | 3.1 | 1.1 |
| boosts | 0 | 0 | 0 | 0 | 0 | 0 |
| switches | 0 | 0 | 0 | 0 | 0 | 0 |
| decisions | 8470 | 8576 | 8309 | 8381 | 8498 | 8257 |

## Lines

```
players_run --a lookahead --b tower --games 1000 --seed 4411 --threads 16 --cap 115
lookahead vs tower: 1000 games, A 62.4% (A seat0 62.0%, A seat1 62.8%), turns mean 7.1 max 34, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1551 steps), refused trapped 0, steps 10406, 42 battles/s, 817 decisions/s
players_run --a lookahead@rules=1 --b tower --games 1000 --seed 4411 --threads 16 --cap 115
lookahead@rules=1 vs tower: 1000 games, A 62.7% (A seat0 62.6%, A seat1 62.8%), turns mean 7.0 max 40, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1525 steps), refused trapped 0, steps 10372, 41 battles/s, 779 decisions/s
players_run --a lookahead --b tower --games 1000 --seed 4412 --threads 16 --cap 115
lookahead vs tower: 1000 games, A 61.2% (A seat0 61.6%, A seat1 60.8%), turns mean 7.2 max 55, truncated 0, refusals 2, anomalies 0, check a 0, check b 0.9996, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1605 steps), refused trapped 0, steps 10570, 39 battles/s, 766 decisions/s
players_run --a lookahead@rules=1 --b tower --games 1000 --seed 4412 --threads 16 --cap 115
lookahead@rules=1 vs tower: 1000 games, A 61.3% (A seat0 62.6%, A seat1 60.0%), turns mean 7.1 max 43, truncated 0, refusals 2, anomalies 0, check a 0, check b 0.9995, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1625 steps), refused trapped 0, steps 10435, 41 battles/s, 787 decisions/s
players_run --a lookahead --b tower --games 1000 --seed 4413 --threads 16 --cap 115
lookahead vs tower: 1000 games, A 60.3% (A seat0 62.2%, A seat1 58.4%), turns mean 7.0 max 37, truncated 0, refusals 2, anomalies 0, check a 0, check b 0.9996, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1573 steps), refused trapped 0, steps 10273, 39 battles/s, 735 decisions/s
players_run --a lookahead@rules=1 --b tower --games 1000 --seed 4413 --threads 16 --cap 115
lookahead@rules=1 vs tower: 1000 games, A 60.1% (A seat0 61.8%, A seat1 58.4%), turns mean 6.9 max 36, truncated 0, refusals 2, anomalies 0, check a 0, check b 0.9996, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1560 steps), refused trapped 0, steps 10185, 39 battles/s, 743 decisions/s
players_run --a lookahead --b disciplined --games 1000 --seed 4411 --threads 16 --cap 115
lookahead vs disciplined: 1000 games, A 62.0% (A seat0 61.4%, A seat1 62.6%), turns mean 7.0 max 41, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1502 steps), refused trapped 0, steps 10326, 40 battles/s, 767 decisions/s
players_run --a lookahead@rules=1 --b disciplined --games 1000 --seed 4411 --threads 16 --cap 115
lookahead@rules=1 vs disciplined: 1000 games, A 62.5% (A seat0 62.0%, A seat1 63.0%), turns mean 6.9 max 43, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1501 steps), refused trapped 0, steps 10255, 42 battles/s, 794 decisions/s
players_run --a lookahead --b disciplined --games 1000 --seed 4412 --threads 16 --cap 115
lookahead vs disciplined: 1000 games, A 62.8% (A seat0 64.0%, A seat1 61.6%), turns mean 7.2 max 64, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9999, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1582 steps), refused trapped 0, steps 10533, 42 battles/s, 813 decisions/s
players_run --a lookahead@rules=1 --b disciplined --games 1000 --seed 4412 --threads 16 --cap 115
lookahead@rules=1 vs disciplined: 1000 games, A 63.3% (A seat0 64.8%, A seat1 61.8%), turns mean 7.0 max 41, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1537 steps), refused trapped 0, steps 10334, 43 battles/s, 826 decisions/s
players_run --a lookahead --b disciplined --games 1000 --seed 4413 --threads 16 --cap 115
lookahead vs disciplined: 1000 games, A 63.2% (A seat0 67.0%, A seat1 59.4%), turns mean 6.9 max 67, truncated 0, refusals 1, anomalies 0, check a 0, check b 0.9997, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1556 steps), refused trapped 0, steps 10201, 43 battles/s, 808 decisions/s
players_run --a lookahead@rules=1 --b disciplined --games 1000 --seed 4413 --threads 16 --cap 115
lookahead@rules=1 vs disciplined: 1000 games, A 63.3% (A seat0 66.4%, A seat1 60.2%), turns mean 6.8 max 65, truncated 0, refusals 0, anomalies 0, check a 0, check b 0.9998, rebuild 2000/2000, prior0 0, truth 0, hidden 0 (256 games, 1566 steps), refused trapped 0, steps 10110, 43 battles/s, 801 decisions/s
```

## Reading

The masks change the result by less than one margin against both opponents (tower +0.1 points, disciplined
+0.4 points over 3000 games, margins 0.9 each): the search already avoids most of what they close (a move
that does nothing scores no better than the others, so closing it rarely changes the choice). The time per
decision is unchanged within run-to-run noise (about 42 ms per decision on 16 busy threads for both).
`maxboosts` and `maxswitches` never fired: `lookahead` rarely sets up or switches three turns in a row.
Inside the search nothing is masked (our later turns, the opponent's choices).

## With the released default (`unseen=0`)

The runs above were made before `unseen=0` became the default. The same comparison on the merged tree,
`players_run --games 1000 --threads 16`, seeds 4411 / 4412 / 4413 (margin 1.5 a run, 0.9 over 3000 games):

| Opponent | `lookahead` | `lookahead@rules=1` |
|---|---|---|
| tower | 65.0 / 65.3 / 64.5% (64.9%) | 65.7 / 65.0 / 63.4% (64.7%) |
| disciplined | 64.9 / 66.2 / 66.8% (66.0%) | 65.4 / 66.3 / 66.4% (66.0%) |

Time per decision on one thread (`lookahead_speed --games 30 --seed 1 --threads 1 --rounds 1`): `lookahead` 15.4 ms,
`lookahead@rules=1` 14.9 ms, `lookahead@unseen=1` 22.9 ms.
