# Set coherence of the shipped singles pool (python/champions_gym/data/teams.json)

1018 teams, 6108 sets, ruleset regmd-singles; the check is env/src/coherence.rs (warnings of `cg.team_problems`: a warned team is still accepted). Produced by `tools/pools/pool_coherence.py`; nothing was repaired. Machine-readable list: `2026-12-05-pool-coherence.json` (team index, set index, species, kinds, messages).

## Counts

113 warnings on 113 sets in 108 teams (10.6% of the teams, 1.9% of the sets).

| kind | warnings | teams |
|---|---:|---:|
| warning: Choice item with status moves | 70 | 70 |
| warning: Assault Vest with status moves | 0 | 0 |
| warning: nature raises an attacking stat no move uses | 2 | 2 |
| warning: nature raises an attacking stat with no points | 5 | 5 |
| warning: nature lowers the only attacking stat | 1 | 1 |
| warning: points in an attacking stat no move uses | 34 | 32 |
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
move. Body Press uses Defence; Foul Play, fixed and counter damage and OHKO moves use no stat of the set. The
move rules judge only sets with four known moves. Not flagged on purpose: any Speed choice (Trick Room natures
with 0 Speed), defensive support sets with one weak attack (the 33 bulky Rotom-Wash / Rotom-Heat sets with
Leftovers and Volt Switch, a Calm or Bold nature and no attacking points pass), a mixed set's minority move
under a lowered stat, attacking points under 16, and Ditto.

**Against tools/pools/repair_spreads.py.** The repair (commit 510cbc8, the first 430 teams, the Reg M-C ladder
teams) applied H1 (a nature lowering the one category of 2+ attacks), H2 (a nature raising an attacking stat no
move uses) and H3 (16+ points in an attacking stat no move uses) only to sets with four moves that were neither
mixed (both attacking stats used) nor walls (at most one attacking move), H4 to spreads under 60 points and H5
to 3 / 1 mixed splits. The coherence check reuses H2 and H3 as they are (`K_RAISES_UNUSED`, `K_POINTS_UNUSED`,
the same stat per move: Body Press Defence, Foul Play and fixed damage none) and H1 with one attack of 60+ base
power instead of two (`K_LOWERS_ONLY`), and judges walls and mixed sets too; it adds the zero-points nature
(`K_RAISES_NO_POINTS`), the no-investment spread (`K_NO_INVESTMENT`, which with a full 66 points catches what H4
catches below 60) and the two item rules. It only warns: nothing here changes a set.

Of the 113 warned sets, 70 are in the first 430 (repaired) teams: 63 Choice items with a status move (outside the
repair's rules), 4 Modest Bellibolts (mixed: Sucker Punch with special moves, which the repair left alone), 2
Brave Musharnas with Expanding Force and a Scolipede whose Bold nature lowers its one attack, Rock Slide (walls:
one attacking move each). The other 43 are in the 444 teams added after the repair: all 34 "points in an attacking
stat no move uses", every one the same placeholder spread, Naive 2/32/0/0/0/32 (2/0/0/32/0/32 for one Audino),
on sets that cannot use it: Foul Play sets (Umbreon 18, Sableye 3, Grimmsnarl 2) and support sets with no
attack or none of that category (Toxapex, Hippowdon, Skarmory, Grimmsnarl, Beedrill, Audino, Orthworm,
Scovillain), 7 Choice items with a status move, one Bellibolt and the Staraptor whose
66 points are 27 HP / 7 Atk / 32 Spe. None is in the 144 dated ladder teams (874 to 1017).

**pcsa's named cases.** Bellibolt: 5 sets warned, all Modest with 0 Sp. Atk points and all 66 points in HP and
the defences, 4 of them Leftovers with Sucker Punch and Volt Switch (teams 18, 354, 369, 405), one Red Card
(733): `nature raises an attacking stat with no points`. The other 15 Bellibolt sets (Calm or Bold with no
attacking points, or Modest with 32 Sp. Atk; 2 of them, Calm, in the ladder teams 874 and 953) pass; team 734's Modest Leftovers set with 32 Sp. Atk keeps Sucker
Punch under a lowered Attack, a mixed set's minority move that the check leaves alone. No other species has
Leftovers with Sucker Punch or Volt Switch and no attacking investment under an attacking nature.

**pcsa's dated files of 4 and 5 December, reviewed** (pcsa commit bebd4a0, exports/cg-pool, read only;
`tools/pools/check_export.py`): 144 teams, all accepted, no warning, none a duplicate of a shipped team. They
joined the shipped pool unchanged in 0.9.0.dev11 as dated objects (`source` `pcsa-ladder`), teams 874 to 1017,
and add no warning: the audit of the 874 teams alone lists the same 113 sets. (pcsa's first export of these
days, 131 teams, had 37 rejected for the Item Clause and 24 warnings in 16 teams; pcsa reviewed the builds and
exported again at 1bfb9a1, then corrected that export at bebd4a0: its Mega rule, fixed evidence cards and a
consistency pass. The 1bfb9a1 teams, shipped first, also added no warning.)

## (species, kind) pairs: all 18

| # | species | kind | sets | example (team, set: the set; the warning) |
|---:|---|---|---:|---|
| 1 | garchomp | Choice item with status moves | 35 | team 25, set 4: Garchomp @ Choice Scarf, Rough Skin, Jolly 2/32/0/0/0/32: Earthquake, Outrage, Rock Tomb, Stealth Rock; *garchomp choicescarf: stealthrock* |
| 2 | basculegion | Choice item with status moves | 28 | team 13, set 2: Basculegion @ Choice Scarf, Adaptability, Jolly 2/32/0/0/0/32: Agility, Last Respects, Wave Crash, Phantom Force; *basculegion choicescarf: agility* |
| 3 | umbreon | points in an attacking stat no move uses | 18 | team 542, set 5: Umbreon @ Leftovers, Synchronize, Naive 2/32/0/0/0/32: Foul Play, Protect, Toxic, Wish; *umbreon atk=32: no move uses it (foulplay,protect,toxic,wish)* |
| 4 | bellibolt | nature raises an attacking stat with no points | 5 | team 18, set 0: Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/2/0/32/0: Sucker Punch, Volt Switch, Parabolic Charge, Soak; *bellibolt Modest: spa=0, atk=0, hp+def+spd=66* |
| 5 | espeon | Choice item with status moves | 4 | team 94, set 4: Espeon @ Choice Scarf, Magic Bounce, Timid 32/0/15/0/0/19: Psychic, Yawn, Trick, Wish; *espeon choicescarf: yawn,wish* |
| 6 | rotomheat | Choice item with status moves | 3 | team 153, set 5: Rotom-Heat @ Choice Scarf, Levitate, Timid 2/0/0/32/0/32: Overheat, Thunderbolt, Will-O-Wisp, Volt Switch; *rotomheat choicescarf: willowisp* |
| 7 | grimmsnarl | points in an attacking stat no move uses | 3 | team 594, set 2: Grimmsnarl @ Light Clay, Prankster, Naive 2/32/0/0/0/32: Foul Play, Light Screen, Reflect, Taunt; *grimmsnarl atk=32: no move uses it (foulplay,lightscreen,reflect,taunt)* |
| 8 | sableye | points in an attacking stat no move uses | 3 | team 737, set 5: Sableye @ Sablenite, Keen Eye, Naive 2/32/0/0/0/32: Encore, Foul Play, Recover, Will-O-Wisp; *sableye atk=32: no move uses it (encore,foulplay,recover,willowisp)* |
| 9 | musharna | nature raises an attacking stat no move uses | 2 | team 36, set 1: Musharna @ Pecha Berry, Telepathy, Brave 32/0/2/32/0/0: Yawn, Trick Room, Expanding Force, Psychic Terrain; *musharna Brave: no physical move (yawn,trickroom,expandingforce,psychicterrain)* |
| 10 | toxapex | points in an attacking stat no move uses | 2 | team 550, set 4: Toxapex @ Leftovers, Regenerator, Naive 2/32/0/0/0/32: Baneful Bunker, Light Screen, Recover, Toxic; *toxapex atk=32: no move uses it (banefulbunker,lightscreen,recover,toxic)* |
| 11 | hippowdon | points in an attacking stat no move uses | 2 | team 569, set 5: Hippowdon @ Leftovers, Sand Stream, Naive 2/32/0/0/0/32: Protect, Stealth Rock, Whirlwind, Yawn; *hippowdon atk=32: no move uses it (protect,stealthrock,whirlwind,yawn)* |
| 12 | skarmory | points in an attacking stat no move uses | 2 | team 614, set 4: Skarmory @ Red Card, Sturdy, Naive 2/32/0/0/0/32: Roost, Stealth Rock, Taunt, Whirlwind; *skarmory atk=32: no move uses it (roost,stealthrock,taunt,whirlwind)* |
| 13 | scolipede | nature lowers the only attacking stat | 1 | team 400, set 4: Scolipede @ Focus Sash, Speed Boost, Bold 30/0/30/0/0/6: Rock Slide, Toxic, Protect, Toxic Spikes; *scolipede Bold: lowers atk (rockslide,toxic,protect,toxicspikes)* |
| 14 | staraptor | attacks with no investment | 1 | team 490, set 5: Staraptor @ Staraptite, Intimidate, Jolly 27/7/0/0/0/32: Brave Bird, Final Gambit, Blaze Kick, Close Combat; *staraptor Jolly: atk=7, hp+def+spd=27* |
| 15 | beedrill | points in an attacking stat no move uses | 1 | team 544, set 3: Beedrill @ Beedrillite, Swarm, Naive 2/32/0/0/0/32: Endeavor, String Shot, Toxic, Toxic Spikes; *beedrill atk=32: no move uses it (endeavor,stringshot,toxic,toxicspikes)* |
| 16 | audino | points in an attacking stat no move uses | 1 | team 702, set 4: Audino @ Audinite, Healer, Naive 2/0/0/32/0/32: Healing Wish, Protect, Wish, Yawn; *audino spa=32: no move uses it (healingwish,protect,wish,yawn)* |
| 17 | orthworm | points in an attacking stat no move uses | 1 | team 735, set 0: Orthworm @ Sitrus Berry, Earth Eater, Naive 2/32/0/0/0/32: Body Press, Iron Defense, Shed Tail, Stealth Rock; *orthworm atk=32: no move uses it (bodypress,irondefense,shedtail,stealthrock)* |
| 18 | scovillain | points in an attacking stat no move uses | 1 | team 851, set 5: Scovillain @ Scovillainite, Moody, Naive 2/32/0/0/0/32: Leech Seed, Protect, Substitute, Super Fang; *scovillain atk=32: no move uses it (leechseed,protect,substitute,superfang)* |

## Bellibolt: every set in the pool

| team | set | warned |
|---:|---|---|
| 13 | Bellibolt @ Shuca Berry, Electromorphosis, Bold 32/0/31/0/0/3: Volt Switch, Parabolic Charge, Slack Off, Soak | - |
| 18 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/2/0/32/0: Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points |
| 177 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Soak, Toxic, Parabolic Charge, Slack Off | - |
| 254 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 323 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 353 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 354 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/2/0/32/0: Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points |
| 369 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/2/0/32/0: Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points |
| 405 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/2/0/32/0: Sucker Punch, Volt Switch, Parabolic Charge, Soak | nature raises an attacking stat with no points |
| 545 | Bellibolt @ Leftovers, Electromorphosis, Calm 31/0/4/0/28/3: Parabolic Charge, Thunder Wave, Slack Off, Soak | - |
| 552 | Bellibolt @ Shuca Berry, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 631 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Slack Off, Soak, Toxic, Volt Switch | - |
| 640 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 733 | Bellibolt @ Red Card, Electromorphosis, Modest 32/0/2/0/32/0: Parabolic Charge, Soak, Toxic, Volt Switch | nature raises an attacking stat with no points |
| 734 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Soak, Sucker Punch, Volt Switch | - |
| 781 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Toxic | - |
| 814 | Bellibolt @ Shuca Berry, Electromorphosis, Bold 32/0/31/0/0/3: Soak, Parabolic Charge, Slack Off, Volt Switch | - |
| 830 | Bellibolt @ Leftovers, Electromorphosis, Modest 32/0/0/32/0/2: Parabolic Charge, Slack Off, Soak, Volt Switch | - |
| 874 | Bellibolt @ Leftovers, Electromorphosis, Calm 32/0/2/0/32/0: Parabolic Charge, Volt Switch, Slack Off, Soak | - |
| 953 | Bellibolt @ Leftovers, Electromorphosis, Calm 32/0/2/0/32/0: Parabolic Charge, Volt Switch, Slack Off, Soak | - |
