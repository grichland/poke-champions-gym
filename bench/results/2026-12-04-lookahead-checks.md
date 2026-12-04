# Lookahead evidence checks (phase 1): gate and measurements, 4 Dec 2026

Branch `lookahead-checks` (framework 1f3fdb2, then the checks). Two checks, both on by default:
`choice_lock` (two different moves chosen in one stay: no Choice item) and `entry` (an entry without the row
the build's ability or item writes then: Intimidate, Pressure, Mold Breaker, Slow Start, Supreme Overlord,
Frisk, Sand Stream, Drizzle, Drought, Snow Warning, Grassy and Psychic Surge, Air Balloon, Grassy and
Psychic Seed). `lookahead@checks=0` turns both off.

## Gate

`evidence_gate --a A --b B --games N --seed S --threads 8 --teams POOL`, seeds 9101 and 9202 summed; the
shipped pool (`python/champions_gym/data/teams.json`) and the rare-mechanics pool
(`bench/data/gate_rare.json`); 76,000 games. At every turn or replace decision of each seat, the
opponent's true builds are tested against the facts in that seat's Battle. Recorded: distinct facts per
battle and seat. Power: the share of the table's candidates that pass the reveals and the fact excludes,
over member-decisions holding the fact. The last column is the pre-existing reveal tests (not these
checks) excluding the true build, by kind; all but 71 of them are on teams with an Illusion user.

| pool | pairing | games | decisions | choice_lock: recorded / deleted / power | entry (all): recorded / deleted / power | all facts: power | reveal kinds deleting the true build (move/item/mega_stone/ability) |
|---|---|---|---|---|---|---|---|
| shipped | tower vs max_damage | 16000 | 248432 | 5799 / 0 / 0.0321 | 921190 / 0 / 0.0017 | 0.0061 | 97/0/0/18 (no Illusion user: 0) |
| shipped | pilot_stall vs tower | 8000 | 154094 | 5041 / 0 / 0.0220 | 448026 / 0 / 0.0015 | 0.0056 | 56/0/0/1 (no Illusion user: 0) |
| shipped | random vs random | 12000 | 464548 | 18924 / 0 / 0.0081 | 703086 / 0 / 0.0012 | 0.0055 | 724/48/0/270 (no Illusion user: 0) |
| shipped | lookahead vs tower | 2000 | 34961 | 1106 / 0 / 0.0255 | 115279 / 0 / 0.0015 | 0.0058 | 21/0/0/0 (no Illusion user: 0) |
| rare | tower vs max_damage | 16000 | 237151 | 4655 / 0 / 0.0402 | 847759 / 0 / 0.0022 | 0.0071 | 637/1/0/4 (no Illusion user: 1) |
| rare | pilot_stall vs tower | 8000 | 144978 | 4064 / 0 / 0.0262 | 408542 / 0 / 0.0017 | 0.0058 | 276/0/0/15 (no Illusion user: 0) |
| rare | random vs random | 12000 | 503152 | 17454 / 0 / 0.0120 | 676120 / 0 / 0.0011 | 0.0052 | 3630/172/0/1008 (no Illusion user: 70) |
| rare | lookahead vs tower | 2000 | 33572 | 902 / 0 / 0.0220 | 106077 / 0 / 0.0018 | 0.0061 | 80/0/0/5 (no Illusion user: 0) |

| fact | recorded | member-decisions held | power (distinct) | power (by count) | true build deleted |
|---|---|---|---|---|---|
| choice_lock | 57945 | 607068 | 0.0129 | 0.0134 | 0 |
| entry:airballoon | 403009 | 3859952 | 0.0048 | 0.0037 | 0 |
| entry:drizzle | 331393 | 3120217 | 0.0000 | 0.0000 | 0 |
| entry:drought | 326589 | 3109980 | 0.0000 | 0.0000 | 0 |
| entry:frisk | 311995 | 2951587 | 0.0002 | 0.0001 | 0 |
| entry:grassyseed | 17727 | 137173 | 0.0022 | 0.0018 | 0 |
| entry:grassysurge | 320297 | 3069816 | 0.0000 | 0.0000 | 0 |
| entry:intimidate | 331048 | 3086693 | 0.0038 | 0.0038 | 0 |
| entry:moldbreaker | 335021 | 3174217 | 0.0057 | 0.0058 | 0 |
| entry:pressure | 335021 | 3174217 | 0.0012 | 0.0012 | 0 |
| entry:psychicseed | 5269 | 70717 | 0.0004 | 0.0004 | 0 |
| entry:psychicsurge | 332520 | 3137091 | 0.0000 | 0.0000 | 0 |
| entry:sandstream | 322834 | 3048402 | 0.0005 | 0.0005 | 0 |
| entry:slowstart | 335021 | 3174217 | 0.0000 | 0.0000 | 0 |
| entry:snowwarning | 327015 | 3101089 | 0.0000 | 0.0000 | 0 |
| entry:supremeoverlord | 191320 | 1130168 | 0.0006 | 0.0006 | 0 |

Deletions found on the way and fixed (all now 0):
- Intimidate (shipped pool): a pivot brought theirs in while ours had fainted; ours came in at the end of
  the turn with no row between the two `enter` rows, read as one batch. Fix: the same-batch rule only for
  leads and fainted Pokemon's replacements on both sides.
- Choice lock (rare pool): Trace or Skill Swap gave theirs Klutz in the stay. Fix: an ability change ends
  what the stay can tell.
- Frisk (shipped pool, random vs random): our Psychic Seed was used up in the same batch before their
  Frisk acted. Fix: our item must still be held when the entry window ends.

## Default lookahead vs tower, 1000 games per seed, 16 threads

| seed | checks on | steps | checks=0 | steps |
|---|---|---|---|---|
| 4411 | 65.1% | 10436 | 65.0% | 10444 |
| 4412 | 65.5% | 10526 | 65.3% | 10496 |
| 4413 | 64.4% | 10273 | 64.5% | 10288 |

Margin sqrt(p(1-p)/n) at p = 0.65, n = 1000: 1.5 points per seed; every difference (at most 0.2 points)
is inside it. In simulation the build table is the pool, so the true set is always a candidate.

## Reference lines (unchanged)

tower vs max_damage (20000, seed 8001, 24 threads, cap 300, replace after rows) 50.7%, steps 190030,
refusals 0, anomalies 0; pilot_stall vs tower (2000, seed 7001, 16 threads) 63.1%, steps 22871;
`lookahead@depth=1,worlds=1` vs tower (1000, seed 4411, 16 threads) 56.0%, steps 10535;
`lookahead@checks=0` vs tower 65.0%, steps 10444.

## Cost

Machine shared with other jobs: timings varied up to 50% between runs; best of four alternating runs.
- `lookahead_speed --name lookahead --games 30 --seed 1 --threads 1 --rounds 1` (272 decisions): before
  (main 447fd18) best 17.9 ms per decision (runs 20.8, 21.0, 18.8, 17.9); after best 17.4 ms (24.8, 32.2,
  21.2, 17.4); after with `checks=0` best 17.3 ms. No cost measurable above the noise.
- BatchEnv, `players_run --a tower --b max_damage --games 20000 --seed 8001 --threads 8
  --replace-after-rows` (same steps 189778 before and after): decisions per second before 277.6k, 279.7k,
  287.9k, 292.2k, 288.1k, 292.6k (median 288.0k); after 283.7k, 271.8k, 240.7k, 282.6k, 283.2k, 288.4k
  (median 283.0k), 1.7% slower at the median, within the run-to-run spread.
