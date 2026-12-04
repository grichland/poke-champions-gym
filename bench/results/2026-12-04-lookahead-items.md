# lookahead item-effect checks, 4 Dec 2026 (branch lookahead-items, on the evidence-checks framework)

Three evidence checks for `lookahead`'s worlds (`battle::facts_items`, tested in `env::worlds::fact_excludes`):
the engine writes a `Held Item` row at a moment it would certainly write it, and the row did not come.
Each has its own `Exclusion` kind (before `item_clause`) and option, on by default.

| Check | Fact bits | Exclusion | Option | Default |
|---|---|---|---|---|
| Leftovers: below full HP at the end of a turn, no recovery row | `leftovers` | `leftovers` | `leftovers=0\|1` | on |
| Life Orb: their damaging move hit, no recoil row | `life_orb`, `life_orb_sf` | `life_orb` | `life_orb=0\|1` | on |
| Rocky Helmet: our contact move hit, no row | `rocky_helmet` | `rocky_helmet` | `rocky_helmet=0\|1` | on |

Black Sludge, Protective Pads, Punching Glove and Embargo are not in the engine's data, so nothing is
built for them. The positive direction (the row was seen) stays a reveal of the item.

## Engine conditions (file:line on this branch)

**Leftovers.** The residual handler runs for the Pokemon at the holder's position unless it fainted
(`engine/src/sim/residual.rs:231`, `:359`); it needs the item still held and not ignored
(`engine/src/sim/items.rs:566-571`: `ignoring_item`, `items.rs:162`: not active, Magic Room, Klutz); `heal`
fails under Heal Block (`conds.rs:955`) and writes nothing at 0 HP, off the field or at full HP
(`status.rs:690`). The row is the holder's `Held Item` row and its HP row (`emit/src/view.rs:868`).
Recorded when: the opposing Pokemon was on the field from its last action row (any side's `move`, `cant`,
`prepare`) or the turn's start through the next `turn` event, its HP was below 100% at that point and at
every HP row since (Leftovers runs inside the residual step; anything that healed it to full first shows
as a 100), and no Leftovers row came. Not recorded: HP not known since a return (a silent Regenerator heal;
known after the first entry or any HP row of it), fainted, withdrew, entered after that point (a
replacement after the residual step), Magic Room up or ending in the turn, Heal Block on it, Klutz shown,
an ability change or Transform, its item shown, an Illusion possible or ended.
A build passes with Klutz, or when items may have moved (`items_may_move`).

**Life Orb.** `AfterMoveSecondarySelf` runs only when the move succeeded (`moves.rs:693`), unless Sheer
Force suppresses secondaries or the move is a future move (`moves.rs:701`; `abilities.rs:215`, Sheer Force
applies to moves with secondary effects, not Electro Shot, `abilities.rs:1523`); the handler needs a
target other than the user, a non-status move and no forced switch of the user (`items.rs:903`; Red Card
sets it, `items.rs:878`); `damage` writes nothing at 0 HP (`status.rs:609`) and Magic Guard blocks it
(`abilities.rs:1902`). Rows: `Held Item: Life Orb`, the HP row, `lost_some_hp` (`view.rs:868`, `:875`).
Recorded when: their move row (not called, not Struggle, not status, not self-targeted, not a future move)
is followed by an HP loss of our Pokemon on the field with only `crit`, `result` or `hits` rows between,
and no Life Orb row of the user came before the next `move`, `cant`, `prepare`, `enter`, `withdraw`,
`turn` or `end`. `life_orb_sf` when the move has secondary effects. Not recorded: the user fainted, a Red
Card row, Magic Room, an ability change or Transform, its item shown, an Illusion possible or ended, a hit
into our Substitute (no HP row of ours). A build passes with Magic Guard or Klutz, and with Sheer Force on
`life_orb_sf`; with items that may have moved.

**Rocky Helmet.** `DamagingHit` runs on targets that took numeric damage (`moves.rs:1772`); the handler
damages the attacker when the move makes contact (`items.rs:787`); contact is the move's flag only (no
Protective Pads in this engine, `abilities.rs:223`), and Long Reach removes it (`abilities.rs:1532`);
item handlers are not collected while the holder ignores its item (`events.rs:848`); Magic Guard on the
attacker blocks the damage. Recorded when: our move row with the contact flag (not called, not Struggle,
our ability not Long Reach or Magic Guard) is followed by an HP loss of their Pokemon with only `crit`,
`result` or `hits` rows between, and no Rocky Helmet row came before the next action row. Not recorded:
either Pokemon fainted in the move, a Substitute took it, Magic Room, Klutz shown, an ability change or
Transform, its item shown, an Illusion possible or ended. A build passes with Klutz, or with items that
may have moved.

All rows read are carried by the phone's log (`Held Item` rows, LIVE rule 7; `tools/phone/convert.py`
T03). Facts wait for the framework's commit point and are dropped with a gap, unread row or anomaly in the
turn.

## Gate (bench `evidence_gate`, 6 threads, 25,500 games)

Pools: `default` = `python/champions_gym/data/teams.json`; `rare` = `bench/data/gate_rare.json` (100 teams
with Leftovers on Klutz and Poison types, Life Orb with Sheer Force, Magic Guard and multi-hit moves,
Rocky Helmet, Rough Skin, Long Reach, Substitute, Magic Room, Knock Off, Trick, Switcheroo, Thief,
Covet, Fling, Illusion, Transform). Recorded: distinct facts per battle and seat. Share: of the candidate
builds passing the reveals, the share the fact excludes, over member-decisions holding it (distinct /
weighted by count). True build excluded must be 0.

| Pairing | Pool | Games | Fact | Recorded | Share | Share (weighted) | True build excluded |
|---|---|---|---|---|---|---|---|
| tower vs max_damage | default | 6000 | leftovers | 4935 | 0.0721 | 0.0693 | 0 |
| | | | life_orb | 6317 | 0.0537 | 0.0466 | 0 |
| | | | life_orb_sf | 3959 | 0.0311 | 0.0274 | 0 |
| | | | rocky_helmet | 2623 | 0.0232 | 0.0226 | 0 |
| pilot_stall vs tower | default | 4000 | leftovers | 3781 | 0.0957 | 0.0879 | 0 |
| | | | life_orb | 4215 | 0.0397 | 0.0357 | 0 |
| | | | life_orb_sf | 3175 | 0.0234 | 0.0210 | 0 |
| | | | rocky_helmet | 2372 | 0.0233 | 0.0223 | 0 |
| random vs random | default | 4000 | leftovers | 8020 | 0.0487 | 0.0426 | 0 |
| | | | life_orb | 6540 | 0.0333 | 0.0319 | 0 |
| | | | life_orb_sf | 5058 | 0.0221 | 0.0204 | 0 |
| | | | rocky_helmet | 5076 | 0.0158 | 0.0124 | 0 |
| lookahead vs tower | default | 1500 | leftovers | 1380 | 0.0718 | 0.0690 | 0 |
| | | | life_orb | 1646 | 0.0436 | 0.0388 | 0 |
| | | | life_orb_sf | 1173 | 0.0289 | 0.0258 | 0 |
| | | | rocky_helmet | 782 | 0.0208 | 0.0194 | 0 |
| tower vs max_damage | rare | 3000 | leftovers | 2568 | 0.0553 | 0.0413 | 0 |
| | | | life_orb | 3384 | 0.0147 | 0.0143 | 0 |
| | | | life_orb_sf | 2590 | 0.0033 | 0.0032 | 0 |
| | | | rocky_helmet | 1672 | 0.0003 | 0.0004 | 0 |
| pilot_stall vs tower | rare | 2000 | leftovers | 2012 | 0.0644 | 0.0440 | 0 |
| | | | life_orb | 2388 | 0.0101 | 0.0093 | 0 |
| | | | life_orb_sf | 1737 | 0.0028 | 0.0027 | 0 |
| | | | rocky_helmet | 1454 | 0.0003 | 0.0003 | 0 |
| random vs random | rare | 4000 | leftovers | 6994 | 0.0316 | 0.0218 | 0 |
| | | | life_orb | 6232 | 0.0074 | 0.0068 | 0 |
| | | | life_orb_sf | 5128 | 0.0032 | 0.0028 | 0 |
| | | | rocky_helmet | 4824 | 0.0002 | 0.0003 | 0 |
| lookahead vs tower | rare | 1000 | leftovers | 970 | 0.0527 | 0.0413 | 0 |
| | | | life_orb | 1170 | 0.0120 | 0.0116 | 0 |
| | | | life_orb_sf | 961 | 0.0033 | 0.0032 | 0 |
| | | | rocky_helmet | 677 | 0.0014 | 0.0017 | 0 |

Seeds 101-104 (default) and 201-204 (rare). Other kinds in the same runs, not these checks: `choice_lock`
excluded the true build 2 times (pilot_stall vs tower, rare) and 8 times (random vs random, rare); reveals
excluded it 4 times without an Illusion user (random vs random, rare); no gate errors.

A first run found one Rocky Helmet deletion (pilot_stall vs tower, default, seed 102): an Illusion user
disguised as another Pokemon took our contact hit and fainted, and the fact went to the Pokemon it posed
as. Item facts are now silent from any watch or move during which an Illusion was possible or ended; the
run above is after that change.

## Win rate vs tower (1000 games, 6 threads; margin sqrt(p(1-p)/n))

| Seed | `lookahead` (all checks) | `lookahead@leftovers=0,life_orb=0,rocky_helmet=0` |
|---|---|---|
| 4411 | 64.3% ± 1.5 | 64.3% ± 1.5 |
| 4412 | 67.6% ± 1.5 | 67.4% ± 1.5 |
| 4413 | 64.6% ± 1.5 | 64.3% ± 1.5 |
| mean | 65.5% ± 0.9 | 65.3% ± 0.9 |

No measurable difference. References unchanged: `lookahead@checks=0` vs tower, seed 4411, 16 threads: 65.0%,
steps 10444; tower vs max_damage, 20000 games, seed 8001, 24 threads, cap 300, replace after rows: 50.7%,
steps 190030, refusals 0, anomalies 0.

## Time per decision (`lookahead_speed --games 100 --seed 1 --threads 1 --rounds 3`, best of 3)

| Build | us per decision | us per searched decision |
|---|---|---|
| main 0.9.0.dev3 (before the framework) | 17130 | 18551 |
| this branch, `lookahead` | 18477 | 19975 |
| this branch, `lookahead@leftovers=0,life_orb=0,rocky_helmet=0` | 15773 | 17080 |

The machine was shared with other builds; the three rounds of the first line spread from 17130 to 19489,
so these differences are within the noise. The recording itself is a few comparisons per event.
