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
