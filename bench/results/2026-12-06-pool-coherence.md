# Set coherence of the shipped singles pool (python/champions_gym/data/teams.json, 0.9.0.dev13)

1027 teams, 6162 sets, ruleset regmd-singles; the check is env/src/coherence.rs (warnings of `cg.team_problems`: a warned team is still accepted). Produced by `tools/pools/pool_coherence.py`; nothing was repaired. Machine-readable list: `2026-12-06-pool-coherence.json` (team index, set index, species, kinds, messages).

## Counts

71 warnings on 71 sets in 71 teams (6.9% of the teams, 1.2% of the sets).

| kind | warnings | teams |
|---|---:|---:|
| warning: Choice item with status moves | 70 | 70 |
| warning: Assault Vest with status moves | 0 | 0 |
| warning: nature raises an attacking stat no move uses | 0 | 0 |
| warning: nature raises an attacking stat with no points | 0 | 0 |
| warning: nature lowers the only attacking stat | 0 | 0 |
| warning: points in an attacking stat no move uses | 0 | 0 |
| warning: attacks with no investment | 1 | 1 |

Other warnings and errors of the team check, not counted above: warning: Mega's ability, Showdown rewrites it 25.

## Reading

**The rules** (env/src/coherence.rs; tools/data/check_team.py follows it): a nature raising Attack or Sp. Atk
that no damaging move uses; a nature raising an attacking stat with 0 points while the other attacking stat has
16+ or HP + Def + Sp. Def hold 60+ (not with a setup move for that stat, not Brave / Quiet with 0 Speed); a
nature lowering the only stat the damaging moves use (judged only when one of them has 60+ base power); 16+
points in Attack or Sp. Atk that no damaging move uses; damaging moves whose stats have under 16 points, no
raising nature and no setup move, with under 32 points in HP + Def + Sp. Def; a Choice item with a status move
(not Trick, Switcheroo, Healing Wish, Lunar Dance, Memento, Parting Shot, Transform); Assault Vest with a status
move. Body Press uses Defence; Foul Play, fixed and counter damage and OHKO moves use no stat of the set.

**What changed since `2026-12-05-pool-coherence.md`** (113 warnings on 113 sets in 108 teams, all in the 874
undated teams). 0.9.0.dev13 shipped pcsa 61dc7f7's exports of 4 and 5 December (153 dated ladder teams, 9 more
than bebd4a0's 144; `tools/pools/check_export.py`: all accepted, no warning, none a duplicate) and repaired 42
sets in 40 of the 874 undated teams (`2026-12-06-pool-repairs.md`): the 34 "points in an attacking stat no move
uses" (the placeholder spread Naive 2/32/0/0/0/32 on Foul Play and status sets), the 5 "nature raises an
attacking stat with no points" (Modest Bellibolts with 0 Sp. Atk on a defensive spread), the 2 "nature raises
an attacking stat no move uses" (Brave Musharnas with Expanding Force) and the 1 "nature lowers the only
attacking stat" (a Bold Scolipede whose one attack is Rock Slide). Only natures and stat points changed, each to
the pool's most common warning-free build of the species with the same moves (31), sharing 3 moves (7), or the
smallest change where the pool has none (4).

**Why each remaining warning stays.** 71 warnings on 71 sets in 71 teams, every one in the 874 undated teams; the
153 dated ladder teams add none.

- *Choice item with status moves*, 70: item and move choices, not nature or stat-point data. Choice Scarf
  Garchomp with Stealth Rock (30: Rock Tomb 23, Rock Slide 4, Poison Jab 3) is a real lead set, rocks first
  and then locked into attacks or switched out. Choice Scarf Basculegion with Agility (27) or Protect (1) and
  Choice Scarf Garchomp with Swords Dance (5) are odd but left as written and listed. Choice Scarf Espeon with
  Yawn and Wish (4) carries Trick, which passes the Scarf away. Choice Scarf Rotom-Heat with Will-O-Wisp (3)
  is a Scarf set that may lock into its status move.
- *attacks with no investment*, 1: the Mega Staraptor of team 490 (Jolly 27/7/0/0/0/32, Brave Bird, Final
  Gambit, Blaze Kick, Close Combat): a Final Gambit lead whose HP is what Final Gambit uses; the pool's other
  Final Gambit Staraptors (Jolly 32/2/0/0/0/32) have the same intent. Left.

## (species, kind) pairs: all 5

| # | species | kind | sets | example (team, set: the set; the warning) |
|---:|---|---|---:|---|
| 1 | garchomp | Choice item with status moves | 35 | team 25, set 4: Garchomp @ Choice Scarf, Rough Skin, Jolly 2/32/0/0/0/32: Earthquake, Outrage, Rock Tomb, Stealth Rock; *garchomp choicescarf: stealthrock* |
| 2 | basculegion | Choice item with status moves | 28 | team 13, set 2: Basculegion @ Choice Scarf, Adaptability, Jolly 2/32/0/0/0/32: Agility, Last Respects, Wave Crash, Phantom Force; *basculegion choicescarf: agility* |
| 3 | espeon | Choice item with status moves | 4 | team 94, set 4: Espeon @ Choice Scarf, Magic Bounce, Timid 32/0/15/0/0/19: Psychic, Yawn, Trick, Wish; *espeon choicescarf: yawn,wish* |
| 4 | rotomheat | Choice item with status moves | 3 | team 153, set 5: Rotom-Heat @ Choice Scarf, Levitate, Timid 2/0/0/32/0/32: Overheat, Thunderbolt, Will-O-Wisp, Volt Switch; *rotomheat choicescarf: willowisp* |
| 5 | staraptor | attacks with no investment | 1 | team 490, set 5: Staraptor @ Staraptite, Intimidate, Jolly 27/7/0/0/0/32: Brave Bird, Final Gambit, Blaze Kick, Close Combat; *staraptor Jolly: atk=7, hp+def+spd=27* |

## Bellibolt: every set in the pool

| team | set | warned |
|---:|---|---|
| 13 | Bellibolt @ Shuca Berry, Electromorphosis, Bold 32/0/31/0/0/3: Volt Switch, Parabolic Charge, Slack Off, Soak | - |
| 18 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Sucker Punch, Volt Switch, Parabolic Charge, Soak | - |
| 177 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Soak, Toxic, Parabolic Charge, Slack Off | - |
| 254 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 323 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 353 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 354 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Sucker Punch, Volt Switch, Parabolic Charge, Soak | - |
| 369 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Sucker Punch, Volt Switch, Parabolic Charge, Soak | - |
| 405 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Sucker Punch, Volt Switch, Parabolic Charge, Soak | - |
| 545 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 552 | Bellibolt @ Shuca Berry, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 631 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Slack Off, Soak, Toxic, Volt Switch | - |
| 640 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 733 | Bellibolt @ Red Card, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Soak, Toxic, Volt Switch | - |
| 734 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Soak, Sucker Punch, Volt Switch | - |
| 781 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Toxic | - |
| 814 | Bellibolt @ Shuca Berry, Electromorphosis, Bold 32/0/31/0/0/3: Soak, Parabolic Charge, Slack Off, Volt Switch | - |
| 830 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 874 | Bellibolt @ Leftovers, Electromorphosis, Calm 32/0/2/0/32/0: Parabolic Charge, Volt Switch, Slack Off, Soak | - |
| 953 | Bellibolt @ Leftovers, Electromorphosis, Calm 32/0/2/0/32/0: Parabolic Charge, Volt Switch, Slack Off, Soak | - |
