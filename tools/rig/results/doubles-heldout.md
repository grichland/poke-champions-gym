# Doubles: held-out batches

The engine was fitted to 613 doubles tapes (`tools/rig/data/doubles/`: 200 ladder, 400 doubles pool, 13 scenarios).
These batches are new battles it had never seen, replayed with every random event forced from the tape
(`rig_doubles`) and their battle-log rows compared (`rig/rows_doubles.py`). The first pass of each batch is the
measure; it was taken before anything was fixed for that batch.

## How to make them again

From the repository root, with `RIG_NODE` and `SHOWDOWN_DIR` set (see `tools/rig/data/doubles/README.md`):

| Batch | Command | Kept |
|---|---|---|
| A ladder | `python tools/rig/doubles_record.py --battles 500 --seed 11 --out-dir tools/rig/data/doubles/heldout-a-ladder` | yes (4.4 MB) |
| A pool | `python tools/rig/doubles_record.py --battles 500 --seed 12 --weighted --teams tools/rig/data/doubles/teams.json --out-dir tools/rig/data/doubles/heldout-a-pool` | yes (5.1 MB) |
| B ladder | `python tools/rig/doubles_record.py --battles 500 --seed 21 --out-dir target/heldout-b/ladder` | no |
| B pool | `python tools/rig/doubles_record.py --battles 500 --seed 22 --weighted --teams tools/rig/data/doubles/teams.json --out-dir target/heldout-b/pool` | no |
| C ladder | `python tools/rig/doubles_record.py --battles 1000 --seed 31 --weighted --out-dir target/heldout-c/ladder` | no |
| C pool | `python tools/rig/doubles_record.py --battles 1000 --seed 32 --weighted --teams tools/rig/data/doubles/teams.json --out-dir target/heldout-c/pool` | no |

Same arguments, same bytes (`--start` splits a batch over several processes without changing it). Batches not kept are
unpacked by hand (`gzip -dc` each tape into `target/doubles-<name>/`) and replayed with
`./target/release/rig_doubles.exe target/doubles-<name> [--rows FILE]`. Batch C was an extra check (weighted
choices on both team pools, to reach rarer moves), not asked for.

## Results

| Batch | First pass: tapes | First pass: steps | First pass: rows | After the fixes |
|---|---|---|---|---|
| A ladder | 500/500 | 7,054/7,054 | 7,554/7,554 | same |
| A pool | 495/500 | 8,877/8,934 | 9,355/9,377 | 500/500, 8,934/8,934, rows 9,434/9,434 |
| B ladder | 500/500 | 6,969/6,969 | 7,469/7,469 | same |
| B pool | 500/500 | 8,869/8,869 | 9,369/9,369 | same |
| C ladder | 1,000/1,000 | 12,806/12,806 | 13,806/13,806 | same |
| C pool | 997/1,000 | 17,911/17,932 | 18,910/18,911 | 1,000/1,000, 17,932/17,932, rows 18,932/18,932 |
| 21 new scenarios | 21/21 | 45/45 | 62/66 | 21/21, 45/45, rows 66/66 |

Three more scenarios pin the batch C fixes (Magnetic Flux, Mean Look on two foes, Curse beside No Guard).

Batch B was measured after the fixes for batch A: nothing differed. Rows "first pass" for A pool counts the steps
whose rows matched among the steps that replayed (the four tapes that stopped early contribute fewer steps).

## Causes (first difference per tape) and fixes

Batch A pool, 5 tapes:

| Count | Cause | Fix |
|---|---|---|
| 2 | Anger Point raised Attack on a hit that was not a crit on its holder (a spread move crit another target) | crit kept per target (`getMoveHitData(target).crit`) |
| 1 | Heat Wave drew no accuracy for its second target | Flash Fire sets `move.accuracy = true` when it takes the move |
| 1 | a Fly called by Copycat drew a target on its second turn | the two-turn volatile keeps the defender's location (`targetLoc`) |
| 1 | Encore's replacement of Mirror Coat drew its targets in the wrong order | `changeAction` resolves without a location: the turn-start callback draws first |

Rows, batch A pool: 21 steps with Aroma Veil protecting an ally (the line names the holder with `[of]`; known as R1),
1 step with Heal Block stopping an ally's Pollen Puff (`cant` row).

Scenarios, rows: Sweet Veil and Flower Veil for an ally (same as Aroma Veil), Helping Hand restarted by Instruct (its
second `-singleturn` line).

Batch C pool, 3 tapes and 1 row:

| Count | Cause | Fix |
|---|---|---|
| 1 | Magnetic Flux raised only the user | every ally with Plus or Minus, in position order |
| 1 | a Mean Look trapper that had trapped two Pokémon fainted; one stayed trapped | the trapper links every Pokémon it traps (doubles) |
| 1 | a non-Ghost's Curse ran the Accuracy event (two No Guard holders tied) | the sure-hit check reads the move's target after ModifyMove (`self`) |
| 1 row | Eject Button's row came after Berserk's | AfterMoveSecondary of a spread hit is one event over all targets (Eject Button's priority 2 first) |

## Not covered

No legal Reg M-C holder exists for Costar, Propeller Tail, Storm Drain, Dancer, Lunar Dance or Eject Pack, so no tape
has them. The rows comparison does not check the target of a `[still]` move line (the engine's row names one).
