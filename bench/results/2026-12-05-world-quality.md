# World quality (0.9.0.dev11, 5 Dec 2026)

pcsa's reviewers audited live `lookahead` notes (player `lookahead@depth=3,worlds=24,...`, builds = CG's
pool plus live sightings) and reported four kinds of wrong worlds. The reported battles are replayed from
pcsa's logs in `env/tests/world_quality.rs` (data `env/tests/data/live_*.jsonl`: the messages CG was sent
and its preview picks).

## What was found and done

| Report | Root cause | Change | Test (real case) |
|---|---|---|---|
| Scolipede held Focus Sash in 100% of worlds after Grafaiai's Sash was spent | the spent Sash counted (`ItemState::Gone(Some)`), but Item Clause against a known item was dropped whenever every build passing the other tests held it, and every Scolipede build with the Protect and Iron Defense it showed holds a Sash | `clause` (default 1): Item Clause against a known item (or a teammate's draw in the world) is never dropped while items cannot have changed hands; when it leaves nothing, the drawn build keeps everything but its item, replaced by the fill's next choice that agrees with the evidence and speed facts (`complete::rehome`, notes `replaced`) | `item_clause_holds_against_a_spent_item` (pcsa 20261204-180742 battle 2) |
| Greninjite in every world beside a Mega Meganium | not a fault: a team may carry any number of stones and only one Mega Evolves (owner's correction); the State built from the Battle has the side's Mega spent (`from_battle`: `mega_spent`, every `can_mega` cleared), so no second Mega is offered or played | no cap and no drop; notes `can_mega` on a member holding its own stone | `two_stone_holders_before_a_mega_one_evolves`, `a_teammate_keeps_its_stone_after_a_mega_and_cannot_evolve` (pcsa 20261204-151740 battle 2) |
| Regidrago moved after our Swampert, worlds kept a Scarf Regidrago (217) | no contradiction: our Swampert Mega Evolved that turn, Mega Swampert has Swift Swim and Pelipper's rain was up (122 x 2 = 244); the fact was recorded at 244 | none needed; the case and its counterfactual without the rain (fact at 122, the drawn builds repaired) are pinned | `regidrago_after_a_swift_swim_mega_swampert` (pcsa 20261204-151740 battle 1) |
| Items that would have shown | no such check | facts `sitrus_berry` and `focus_sash` (`battle/src/facts_items.rs`), options `berry` and `sash` inside `checks` | `primarina_ate_no_sitrus_at_29_percent` (pcsa 20261205-014827 battle 16), `latios_fell_from_full_without_a_sash` (battle 18); recording and silences in `battle/tests/facts_items.rs` |

## pcsa's live battles (145, all runs to 5 Dec), 1,288 turn decisions, 24 worlds, pcsa's builds file

| | before | after |
|---|---|---|
| member-worlds holding an item a teammate was known to have had | 36 | 0 |
| member-worlds with an item replaced | | 120 (128 before the review fixes of the second commit: Illusion and items shown under it) |
| worlds' States offering a second Mega Evolution, of 12,336 worlds after theirs | | 0 |
| worlds contradicting a turn order seen (all facts, the four kept and older ones) | 0 | 0 |
| same-priority move turns: speed fact recorded / silent | 454 / 32 | 454 / 32 |
| Sitrus Berry facts / Focus Sash facts (Pokemon-battles) | | 86 / 30 |
| of those, the item later shown as that item (a false fact) | | 0 (14 and 1 showed another item) |

The 32 silent turns: an Illusion possible (Zoroark in their preview), an anomaly, an unread row, Encore.

To run the audit again (the test `audit_pcsa_runs`, ignored by default and skipped without `CG_PCSA_RUNS`):

```
source tools/build/env.sh
CG_PCSA_RUNS=C:/Users/<name>/Code/pcsa/output/runs CG_PCSA_BUILDS=C:/Users/<name>/Code/pcsa/assets/sets/lookahead_builds.json cargo test --offline --release -p env --test world_quality -- --ignored audit_pcsa_runs --nocapture
```

pcsa's folder grows while it plays: after the third commit (no member noted `replaced` when its item stays;
an item another member of the world showed counts as drawn there) it held 150 battles and the audit gave
1,317 turn decisions, 0 Item Clause broken, 0 States offering a second Mega (12,552 worlds after theirs), 0
turn orders contradicted, 120 members with an item replaced, 462 / 32 same-priority turns recorded / silent,
87 Sitrus Berry and 32 Focus Sash facts, none contradicted later.

It prints one map of counts (the table's rows) and fails if a member holds an item a teammate is known to
have had or a world's State offers a second Mega Evolution. The live runs' own settings differed (4 Dec: 5
worlds over CG's shipped pool; 5 Dec: 24 over pcsa's builds file); the audit uses 24 worlds over the file
it is given.

## Evidence gate (`evidence_gate`, seed 9101, 4 threads), true builds excluded by any fact: 0

| pool | pairing | games | sitrus_berry recorded / held / power | focus_sash recorded / held / power |
|---|---|---|---|---|
| shipped | tower vs max_damage | 16000 | 14790 / 57535 / 0.061 | 10042 / 45680 / 0.109 |
| shipped | random vs random | 12000 | 17562 / 190750 / 0.030 | 4226 / 43520 / 0.095 |
| shipped | pilot_stall vs tower | 8000 | 8124 / 42305 / 0.065 | 3198 / 15978 / 0.089 |
| shipped | lookahead vs tower | 1000 | 998 / 4644 / 0.057 | 486 / 2446 / 0.104 |
| rare | tower vs max_damage | 16000 | 16339 / 63940 / 0.014 | 17891 / 79272 / 0.005 |
| rare | random vs random | 12000 | 16356 / 191934 / 0.011 | 5350 / 58378 / 0.023 |
| rare | pilot_stall vs tower | 8000 | 9197 / 46819 / 0.016 | 5458 / 25512 / 0.003 |
| rare | lookahead vs tower | 1000 | 1084 / 4899 / 0.012 | 914 / 4383 / 0.005 |

Lines in `2026-12-05-wq-gate.jsonl`. After the second commit (no Sitrus Berry fact for the rest of a stay in
which the berry was blocked while the holder was low) the tower and random pairings were run again
(`2026-12-05-wq-gate-fix.jsonl`): still 0 deleted, Sitrus Berry facts 14784, 17514, 16290 and 16114 where
they were 14790, 17562, 16339 and 16356.

## Against tower: `players_run --b tower --games 1000 --seed 4411 --threads 4`

| A | teams | before (9e7cd8d) | after | `berry=0,sash=0,clause=0` |
|---|---|---|---|---|
| `lookahead` | shipped | 66.4% | 66.5% | 66.4% (same games, steps and rows as before) |
| `lookahead@builds=` shipped pool | rig | 64.5% | 64.5% | 64.5% (same) |

No detectable change in win rate (within about ±1.5 points, the run's margin). The same after the second commit, to the game (`2026-12-05-wq-winrates-fix.jsonl`). Per searched decision (7,977 and 8,002), opposing Pokemon whose candidates the rule excluded or replaced:
Sitrus Berry 0.049 / 0.049, Focus Sash 0.068 / 0.074, Item Clause against a known item 0.45 / 0.49
(counted before too, as passes over), an item replaced 0.018 / 0.014. `builds_incomplete` 0. Lines in
`2026-12-05-wq-winrates.jsonl`.

Time per decision (`lookahead_speed --games 40 --seed 1 --threads 1 --rounds 5`, shipped teams, best of 5,
on a loaded machine where single runs varied by about 20%): `lookahead` 23.8 ms against 21.4 ms with the new
options off; with `builds=` the rig pool 20.6 ms against 20.4 ms. `players_run`'s 4-thread figures (16.4 ms
after, 16.6 ms before) are as noisy. The worlds' work is a small part of a decision; no change is measurable
here.

## Digests

`env/tests/scorer_depth.rs` (`GOLDEN`, three cases) and `env/tests/scorer_budget.rs` (`DIGESTS`, two cases)
changed: new facts exclude builds, the one world's fill reads them, Item Clause replaces items. With
`berry=0,sash=0,clause=0` both give the old values (`DEV10_GOLDEN`, `DEV10_DIGESTS`, tests
`depth_one_with_the_dev11_options_off_is_dev10` and `no_budget_with_the_dev11_options_off_is_dev10`).
