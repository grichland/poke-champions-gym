# lookahead: turn order against speed, and the speed repair (4 Dec 2026)

Branch `lookahead-speed` (on `lookahead-checks`' framework). What was measured, with the commands.

## The check

A fact is one turn where both sides' first action was a move of the same priority. It is taken at the turn's
first `move` row (after switches and Mega Evolutions, before any move) and kept at the next `turn` event when
the battle has had no gap, unread row or anomaly so far. Per opposing Pokemon, at most 4 (the oldest goes).
A candidate build's speed is an interval (Unburden after its item went, Slow Start and Quick Feet taken both
ways); it is excluded only when the whole interval contradicts the order (a tie never excludes). No fact is
recorded for: a switch, `cant`, charge, confusion self-hit or faint as a side's first action; a called move;
Counter, Mirror Coat, Focus Punch, Beak Blast, Chilly Reception, Round, Instruct, Grassy Glide (any move with
a turn-start action or a state-set priority); different table priorities, or a shown priority off the
table; a Quick Claw or Quick Draw row; Encore starting in the turn; our Stall, Mycelium Might, Quick Draw,
Prankster, Gale Wings, Triage, Protosynthesis, Quark Drive, Slow Start, Quick Claw, Unburden without its item,
an unknown own order or item, a form whose stats need a nature not known; Trick Room; Transform on either
side; Speed Swap seen; an opposing Illusion user possible (fainted or not). A candidate with one of those
abilities, Neutralizing Gas, Cloud Nine, Air Lock or Quick Claw passes; so does every candidate while items
may have changed hands.

## Engine agreement (`cargo test -p env --test speed_check -- --nocapture`)

Over 60 real-pool and 12 games of each of 11 stress pools (and the rare pool), both seat orders, random
against max damage: the integer chain on the engine's own inputs differs from `getStat('spe')` in 0 of 21,696
actives; our speed from the Battle differs in 0 of 10,658 (190 with no exact value); the true build's
interval in the opposing context misses the engine in 0 of 8,676 (66 pass outright).

## Gate (`evidence_gate`, true build excluded must be 0)

`./target/release/evidence_gate --a A --b B --games N --seed S --threads 6 --cap 280 [--teams bench/data/gate_rare.json]`,
seeds 11 to 16 in table order. Recorded: distinct speed facts at the end of each battle and seat; held:
member-decisions with at least one speed fact; share: candidates of the pool's build table that pass the
reveals and the speed facts exclude (distinct, and weighted by count).

| players | pool | games | decisions | speed facts recorded | held | share excluded | true build excluded by speed | other kinds' true-build exclusions | reveals excluding the truth (teams without Illusion) |
|---|---|---|---|---|---|---|---|---|---|
| tower vs max_damage | real | 4000 | 62319 | 20820 | 63349 | 6.32% / 5.27% | 0 | none | 22 (0) |
| random vs random | real | 4000 | 156968 | 37458 | 233028 | 4.70% / 3.65% | 0 | none | 568 (0) |
| lookahead vs tower | real | 1000 | 17705 | 5398 | 19086 | 6.34% / 4.84% | 0 | none | 15 (0) |
| tower vs max_damage | gate_rare | 4000 | 59150 | 16591 | 48050 | 0.85% / 0.83% | 0 | choice_lock 1 | 146 (0) |
| random vs random | gate_rare | 4000 | 166556 | 33160 | 216958 | 0.32% / 0.30% | 0 | choice_lock 102 | 1124 (36) |
| lookahead vs tower | gate_rare | 600 | 9965 | 2654 | 8749 | 0.74% / 0.80% | 0 | none | 19 (0) |

Two earlier versions failed this gate and were fixed: Encore used mid-turn re-queues the target's move with
a new priority (a slower Encore user moved first against a move that had been of lower priority), and the
item a disguised Illusion user showed stayed on the Pokemon it wore after the Illusion user fainted.
The other kinds' exclusions and the reveal exclusions on teams without Illusion are not this check's.

## Repair

The table that lacks the true builds: the pool's sets (`tools/rig/data/teams.json`, 2580 sets of 157
species) with nature Serious and Speed points 0, given as `builds=FILE`.

`speed_repair --a A --b B --games N --builds FILE --threads 6`: at every decision, the worlds drawn three
ways; for each opposing Pokemon with a fact, the guessed raw Speed (its form at the last fact) against the
true one, per world.

| players | member-decisions with a fact | repair triggered | facts dropped with repair on | mean abs error: off / speed / speed + repair | exact: off / speed / repair |
|---|---|---|---|---|---|
| tower vs max_damage, 1000 games | 15012 | 21.0% | 0 | 30.22 / 30.22 / 25.64 | 16.1% / 16.1% / 18.1% |
| lookahead vs tower, 400 games | 6654 | 18.6% | 0 | 28.76 / 28.76 / 24.99 | 18.9% / 18.9% / 20.5% |
| tower vs max_damage, 400 games, the pool's own builds as the table | 5722 | 0% | 0 | 1.76 / 1.42 / 1.42 | 90.7% / 91.9% / 91.9% |

The speed check alone does not move the neutral table's guesses (its builds of a species share one Speed,
so a fact excludes all or none of them, and all is dropped); the repair moves the guess to the nearest
Speed that fits, so the error falls by about a sixth, not to zero (a fact bounds the Speed on one side).

lookahead vs tower with that table, 1000 games each,
`players_run --a lookahead@builds=FILE,speedfix=X --b tower --games 1000 --seed S --threads 6`:

| seed | speedfix=1 | speedfix=0 |
|---|---|---|
| 4411 | 63.0% | 62.5% |
| 4412 | 64.6% | 64.2% |
| 4413 | 60.8% | 60.3% |
| all 3000 | 62.80% | 62.33% |

Margin sqrt(p(1-p)/n): 1.5 points per 1000 games, 0.9 points over 3000. The difference (+0.47) is inside
it, with the same sign on all three seeds (same seeds and team draws).

## Reference lines (unchanged)

- `players_run --a lookahead@checks=0 --b tower --games 1000 --seed 4411 --threads 16`: 65.0%, steps 10444.
- `players_run --a tower --b max_damage --games 20000 --seed 8001 --threads 24 --cap 300 --replace-after-rows`:
  50.7%, steps 190030, refusals 0, anomalies 0.
- Same as the first with the defaults (every check on, speed and speedfix included): 65.3%, steps 10436;
  with `speed=0,speedfix=0`: 65.1%, steps 10436.

## Cost

`worlds` per decision on one thread (`speed_repair`, tower vs max_damage, 400 games): 16.9 us with the
checks off, 15.8 us with speed, 18.1 us with speed and repair (neutral table, repair triggered in 19%); 16.8,
16.0, 15.9 us with the pool's own table. `lookahead_speed --games 300 --seed 1 --threads 1`, best of 2, on a
loaded machine: default 19.4 ms per decision, `checks=0` 17.5 ms, `speed=0,speedfix=0` 21.5 ms (main before
the change: 15.9 ms, best of 3); the run-to-run spread is larger than the check's cost.
