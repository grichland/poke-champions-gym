# Repairs of the shipped pool's broken natures and stat points (0.9.0.dev13)

Pool: `python/champions_gym/data/teams.json`, after pcsa 61dc7f7's exports joined it (874 undated teams, then 153 dated ladder teams). Audit before: `2026-12-05-pool-coherence.md` (113 coherence warnings on 113 sets in 108 teams, every one in the 874 undated teams); after: `2026-12-06-pool-coherence.md`. Machine-readable list: `2026-12-06-pool-repairs.json` (every repair, before and after, and every set left warned).

## What was repaired

42 sets in 40 teams, all in the 874 undated teams; only `nature` and `evs` changed (species, item, ability, moves, level and gender as written; the team lines keep their layout, the other 834 undated lines and all 153 dated lines are byte for byte the same). Every repaired team passes `cg.team_problems` (regmd-singles) with no error and no coherence warning on the repaired set; the Item Clause and every other rule are untouched (no item changed).

| warning (env/src/coherence.rs) | sets | what was wrong |
|---|---:|---|
| points in an attacking stat no move uses | 34 | placeholder spread: 32 points in an attacking stat no move of the set uses |
| nature raises an attacking stat with no points | 5 | the nature raises Sp. Atk, which has 0 points, on an all-defensive spread |
| nature raises an attacking stat no move uses | 2 | the nature raises Attack and every attack is special |
| nature lowers the only attacking stat | 1 | the nature lowers Attack, the stat of the set's only attack |

- **The placeholder spread** (34 sets): Naive 2/32/0/0/0/32 (2/0/0/32/0/32 for one Audino) on Foul Play sets (Umbreon 18, Sableye 3, Grimmsnarl 2) and support sets with no attack of that category (Toxapex 2, Hippowdon 2, Skarmory 2, Grimmsnarl 1, Beedrill 1, Audino 1, Orthworm 1, Scovillain 1), all in the 444 teams added after the first 430. Naive is a mixed attacker's nature, and 32 Attack points on a Foul Play or status set are unused by any move; the same species with the same moves elsewhere in the pool are bulky (Bold Umbreon 32/0/32/0/2/0 15 times with Foul Play, Protect, Toxic, Wish; Impish Hippowdon 8 times ...).
- **Modest Bellibolt with 0 Sp. Atk** (5): all 66 points in HP and the defences under a Sp. Atk nature (teams 18, 354, 369, 405 with Leftovers, 733 with Red Card). Team 734's Modest Leftovers Bellibolt with the same moves invests 32 Sp. Atk; the pool's Modest Bellibolts with Volt Switch and Parabolic Charge are 32/0/0/32/0/2.
- **Brave Musharna with only special attacks** (2, teams 36 and 67): Trick Room, Expanding Force, Brave (+Atk, -Spe) with 32 Sp. Atk. No other Musharna in the pool: Quiet (+Sp. Atk, -Spe), the same Trick Room Speed drop; points as written.
- **Bold Scolipede with Rock Slide** (1, team 400): Bold lowers Attack, the stat of its only attack; no other Scolipede shares 2 moves with it: Impish (+Def as Bold, -Sp. Atk, unused); points as written.

## Method

Targets: the sets of the 874 undated teams whose coherence warnings are all of the four kinds above (the dated ladder teams have none). The build (nature and stat points) of each, the first that applies:

1. **same**: the most common (nature, points) among the pool's other sets of the species with the same four moves (any order) that carry no coherence warning (the 874 and the 153 ladder teams), counting only builds that leave the target set warning-free;
2. **overlap**: otherwise the same among the species' warning-free sets sharing the most moves with it (at least 2);
3. **rule**: otherwise the smallest change, as `tools/pools/repair_spreads.py` does it for H1 to H3: a nature raising an attacking stat no move uses raises the used one instead (Brave -> Quiet), a nature lowering the only used stat lowers the unused attacking stat instead (Bold -> Impish), points in an unused attacking stat go to HP up to 32, then the lower of Def / Sp. Def (repair_spreads' `move_points`).

Ties go to the build seen first in pool order. `repair_spreads.py` itself does not fit: it leaves walls (at most one attacking move: every Foul Play and status set here) and mixed sets alone, and its rule changes keep the placeholder's shape instead of the pool's own builds. Sources: same 31, rule 4, overlap 3 moves 7.

## Every repair

| team | set | species | item | moves | warning | before | after | from |
|---:|---:|---|---|---|---|---|---|---|
| 18 | 0 | Bellibolt | Leftovers | Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points | Modest 32/0/2/0/32/0 | Modest 32/0/0/32/0/2 | same (1 sets) |
| 36 | 1 | Musharna | Pecha Berry | Yawn, Trick Room, Expanding Force, Psychic Terrain | nature raises an attacking stat no move uses | Brave 32/0/2/32/0/0 | Quiet 32/0/2/32/0/0 | rule |
| 67 | 4 | Musharna | Pecha Berry | Yawn, Trick Room, Expanding Force, Psychic Terrain | nature raises an attacking stat no move uses | Brave 32/0/2/32/0/0 | Quiet 32/0/2/32/0/0 | rule |
| 354 | 4 | Bellibolt | Leftovers | Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points | Modest 32/0/2/0/32/0 | Modest 32/0/0/32/0/2 | same (1 sets) |
| 369 | 2 | Bellibolt | Leftovers | Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points | Modest 32/0/2/0/32/0 | Modest 32/0/0/32/0/2 | same (1 sets) |
| 400 | 4 | Scolipede | Focus Sash | Rock Slide, Toxic, Protect, Toxic Spikes | nature lowers the only attacking stat | Bold 30/0/30/0/0/6 | Impish 30/0/30/0/0/6 | rule |
| 405 | 2 | Bellibolt | Leftovers | Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points | Modest 32/0/2/0/32/0 | Modest 32/0/0/32/0/2 | same (1 sets) |
| 542 | 5 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 543 | 3 | Umbreon | Leftovers | Foul Play, Protect, Wish, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (11 sets) |
| 544 | 3 | Beedrill | Beedrillite | Endeavor, String Shot, Toxic, Toxic Spikes | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Naive 32/0/2/0/0/32 | rule |
| 550 | 4 | Toxapex | Leftovers | Baneful Bunker, Light Screen, Recover, Toxic | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Careful 32/0/2/0/32/0 | overlap 3 moves (5 sets) |
| 552 | 1 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |
| 559 | 1 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 569 | 5 | Hippowdon | Leftovers | Protect, Stealth Rock, Whirlwind, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 32/0/32/0/2/0 | same (8 sets) |
| 589 | 2 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |
| 591 | 2 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |
| 594 | 1 | Toxapex | Leftovers | Baneful Bunker, Light Screen, Recover, Toxic | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Careful 32/0/2/0/32/0 | overlap 3 moves (5 sets) |
| 594 | 2 | Grimmsnarl | Light Clay | Foul Play, Light Screen, Reflect, Taunt | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 32/0/24/0/10/0 | same (5 sets) |
| 598 | 2 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 609 | 5 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |
| 614 | 4 | Skarmory | Red Card | Roost, Stealth Rock, Taunt, Whirlwind | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 31/0/20/0/12/3 | same (2 sets) |
| 646 | 3 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 653 | 5 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 669 | 1 | Umbreon | Leftovers | Foul Play, Protect, Toxic, Wish | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (15 sets) |
| 670 | 1 | Hippowdon | Leftovers | Protect, Stealth Rock, Whirlwind, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 32/0/32/0/2/0 | same (8 sets) |
| 671 | 1 | Umbreon | Leftovers | Baton Pass, Calm Mind, Foul Play, Light Screen | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (7 sets) |
| 701 | 2 | Umbreon | Leftovers | Baton Pass, Calm Mind, Foul Play, Light Screen | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (7 sets) |
| 702 | 0 | Grimmsnarl | Light Clay | Foul Play, Light Screen, Parting Shot, Reflect | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 32/0/24/0/10/0 | same (1 sets) |
| 702 | 4 | Audino | Audinite | Healing Wish, Protect, Wish, Yawn | points in an attacking stat no move uses | Naive 2/0/0/32/0/32 | Sassy 32/0/24/0/10/0 | same (1 sets) |
| 733 | 3 | Bellibolt | Red Card | Parabolic Charge, Soak, Toxic, Volt Switch | nature raises an attacking stat with no points | Modest 32/0/2/0/32/0 | Modest 32/0/0/32/0/2 | overlap 3 moves (6 sets) |
| 735 | 0 | Orthworm | Sitrus Berry | Body Press, Iron Defense, Shed Tail, Stealth Rock | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 31/0/15/0/17/3 | overlap 3 moves (3 sets) |
| 737 | 5 | Sableye | Sablenite | Encore, Foul Play, Recover, Will-O-Wisp | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | overlap 3 moves (2 sets) |
| 759 | 2 | Skarmory | Red Card | Roost, Stealth Rock, Taunt, Whirlwind | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 31/0/20/0/12/3 | same (2 sets) |
| 764 | 4 | Umbreon | Leftovers | Baton Pass, Calm Mind, Foul Play, Light Screen | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (7 sets) |
| 778 | 3 | Sableye | Sablenite | Encore, Foul Play, Metal Burst, Recover | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (2 sets) |
| 779 | 3 | Sableye | Leftovers | Encore, Foul Play, Metal Burst, Will-O-Wisp | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | overlap 3 moves (2 sets) |
| 787 | 3 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |
| 817 | 0 | Umbreon | Leftovers | Detect, Foul Play, Wish, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | overlap 3 moves (11 sets) |
| 827 | 5 | Umbreon | Leftovers | Foul Play, Protect, Wish, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (11 sets) |
| 835 | 4 | Grimmsnarl | Light Clay | Light Screen, Parting Shot, Reflect, Swagger | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Impish 32/0/32/0/2/0 | same (7 sets) |
| 851 | 5 | Scovillain | Scovillainite | Leech Seed, Protect, Substitute, Super Fang | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Timid 5/0/32/0/18/11 | same (1 sets) |
| 855 | 4 | Umbreon | Leftovers | Foul Play, Moonlight, Protect, Yawn | points in an attacking stat no move uses | Naive 2/32/0/0/0/32 | Bold 32/0/32/0/2/0 | same (1 sets) |

## Left alone, deliberately

71 warned sets in 71 teams stay as written: they are item or move choices, not broken nature or stat-point data.

| warning | species | item | nature, points | moves | sets | why it stays |
|---|---|---|---|---|---:|---|
| Choice item with status moves | Basculegion | Choice Scarf | Jolly 2/32/0/0/0/32 | Agility, Last Respects, Phantom Force, Wave Crash | 27 | odd (Agility under a Scarf), but a move choice: left, listed |
| Choice item with status moves | Garchomp | Choice Scarf | Jolly 2/32/0/0/0/32 | Earthquake, Outrage, Rock Tomb, Stealth Rock | 23 | a real lead set: Stealth Rock first, then locked into attacks or switched out |
| Choice item with status moves | Garchomp | Choice Scarf | Jolly 2/32/0/0/0/32 | Earthquake, Outrage, Rock Tomb, Swords Dance | 5 | odd (Swords Dance under a Choice lock), but a move choice: left, listed |
| Choice item with status moves | Garchomp | Choice Scarf | Jolly 2/32/0/0/0/32 | Earthquake, Outrage, Rock Slide, Stealth Rock | 4 | a real lead set: Stealth Rock first, then locked into attacks or switched out |
| Choice item with status moves | Espeon | Choice Scarf | Timid 32/0/15/0/0/19 | Psychic, Trick, Wish, Yawn | 4 | Trick passes the Scarf away; Yawn and Wish are then usable |
| Choice item with status moves | Garchomp | Choice Scarf | Adamant 2/32/0/0/0/32 | Earthquake, Outrage, Poison Jab, Stealth Rock | 3 | a real lead set: Stealth Rock first, then locked into attacks or switched out |
| Choice item with status moves | Rotom-Heat | Choice Scarf | Timid 2/0/0/32/0/32 | Overheat, Thunderbolt, Volt Switch, Will-O-Wisp | 2 | a Scarf set that may lock into Will-O-Wisp: a move choice |
| Choice item with status moves | Rotom-Heat | Choice Scarf | Timid 2/0/0/32/0/32 | Discharge, Overheat, Thunderbolt, Will-O-Wisp | 1 | a Scarf set that may lock into Will-O-Wisp: a move choice |
| Choice item with status moves | Basculegion | Choice Scarf | Jolly 2/32/0/0/0/32 | Last Respects, Protect, Waterfall, Wave Crash | 1 | odd (Protect under a Scarf), but a move choice: left, listed |
| attacks with no investment | Staraptor | Staraptite | Jolly 27/7/0/0/0/32 | Blaze Kick, Brave Bird, Close Combat, Final Gambit | 1 | a Final Gambit lead: its HP (27) is what Final Gambit uses; the pool's other Final Gambit Staraptors are Jolly 32/2/0/0/0/32, the same intent |

Not warned and not touched: 41 other sets with the Naive 2/32/0/0/0/32 or 2/0/0/32/0/32 spread (19 Mega Garchomp Z, 6 Salamence, 5 Meowscarada, 4 Primarina, 2 Victreebel, Dragonite, Goodra-Hisui, Swampert, Pawmot): mixed sets whose moves use both attacking stats, where Naive is a coherent choice.
