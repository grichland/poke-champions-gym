# Ingest report: teams.json

champions_gym 1.0.1, ruleset `regmd-singles`.

## Counts

- 2204 teams: 780 undated, 1398 pcsa-ladder, 26 opgg
- ladder ids: 66 new, 1321 with changed builds, 11 unchanged, 15 gone

## Ruleset check

- accepted 2204, rejected 0
- warnings: 111 on 105 teams
  - undated: Choice item with status moves: 70
  - undated: Mega's ability, Showdown rewrites it: 25
  - pcsa-ladder: attacks with no investment: 8
  - opgg: nature raises an attacking stat with no points: 3
  - opgg: attacks with no investment: 2
  - opgg: Assault Vest with status moves: 1
  - opgg: Choice item with status moves: 1
  - pcsa-ladder: nature lowers the only attacking stat: 1

Ladder warnings:

- `baxcalibur-charizard-empoleon-garchomp-gyarados-heatran`: nature lowers the only attacking stat: empoleon build 2: empoleon Calm: lowers atk (stealthrock,yawn,flipturn,roar)
- `dondozo-gengar-gliscor-lucario-meowscarada-snorlax`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 1: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=12, hp+def+spd=22
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 1: gengar Timid: spa=12, hp+def+spd=22
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 2: gengar Timid: spa=12, hp+def+spd=22

## Choice items and Assault Vest with a status move

- undated: garchomp with Choice item: 35
- undated: basculegion with Choice item: 28
- undated: espeon with Choice item: 4
- undated: rotomheat with Choice item: 3
- opgg: primarina with Assault Vest: 1
- opgg: rotomwash with Choice item: 1

## Undated teams by origin

`data/pool-sources/undated-origins.json` agrees with the pool (780 undated teams).
- teams 0 to 426 (427): `regmc-ladder`: Reg M-C ladder teams, the rig's pinned tools/rig/data/teams.json in order (three left out)
- teams 427 to 437 (11): `doubles-adapted`: teams adapted to singles from published Reg M-D doubles team sheets; kept because they hold the pool's only builds of Camerupt, Grumpig or Virizion
- teams 438 to 438 (1): `rental`: one published rental team
- teams 439 to 779 (341): `regmc-ladder-opponents`: ladder opponent teams from games under Reg M-C; members never seen in battle carry builds of their species drawn in proportion to how often each was seen (two left out)

## Item shares in the build table

For a member that has shown nothing: undated team 0.1, ladder team 1, each sighting 5, op.gg team its weight. Computed from the file, not drawn.

| Species | Whole table | Ladder block | Weight from |
|---|---|---|---|
| Garchomp | Garchompite Z 37%, Sitrus Berry 24%, Focus Sash 19%, Rocky Helmet 15%, Chesto Berry 2%, Garchompite 1% | Garchompite Z 36%, Sitrus Berry 25%, Focus Sash 19%, Rocky Helmet 15%, Chesto Berry 2%, Garchompite 1% | item guessed 55%, item shown 41%, opgg 2%, undated 2% |
| Primarina | Assault Vest 57%, Sitrus Berry 21%, Leftovers 10%, Choice Specs 6%, Chesto Berry 3%, Mystic Water 1% | Assault Vest 58%, Sitrus Berry 21%, Leftovers 10%, Choice Specs 6%, Chesto Berry 3%, Mystic Water 1% | item guessed 83%, item shown 14%, opgg 2%, undated 1% |
| Golisopod | Golisopite 99% | Golisopite 99% | item shown 73%, item guessed 24%, opgg 2%, undated 1% |
| Salamence | Salamencite 97%, Life Orb 1%, Shell Bell 1% | Salamencite 97%, Life Orb 1%, Shell Bell 1% | item shown 74%, item guessed 25%, undated 1% |
| Archaludon | Red Card 35%, Sitrus Berry 32%, Leftovers 9%, Assault Vest 9%, Shell Bell 6%, Choice Specs 5% | Red Card 36%, Sitrus Berry 32%, Leftovers 9%, Assault Vest 9%, Shell Bell 6%, Choice Specs 6% | item guessed 60%, item shown 37%, undated 2%, opgg 1% |
| Dragonite | Weakness Policy 36%, Dragoninite 33%, Choice Band 13%, Rocky Helmet 12%, Expert Belt 2%, Lum Berry 1% | Weakness Policy 36%, Dragoninite 33%, Choice Band 13%, Rocky Helmet 12%, Expert Belt 2%, Lum Berry 1% | item guessed 59%, item shown 39%, opgg 1%, undated 1% |
| Hippowdon | Sitrus Berry 52%, Rocky Helmet 29%, Leftovers 18% | Sitrus Berry 53%, Rocky Helmet 29%, Leftovers 18% | item shown 63%, item guessed 34%, undated 2%, opgg 1% |
| Heatran | Air Balloon 78%, Leftovers 16%, Heatranite 4%, Weakness Policy 1%, Assault Vest 1% | Air Balloon 80%, Leftovers 16%, Heatranite 3%, Weakness Policy 1% | item shown 66%, item guessed 29%, opgg 5% |
| Corviknight | Rocky Helmet 89%, Leftovers 9%, Sitrus Berry 2%, Occa Berry 1% | Rocky Helmet 89%, Leftovers 9%, Sitrus Berry 2%, Occa Berry 1% | item shown 64%, item guessed 34%, undated 2% |
| Mimikyu | Life Orb 81%, Rocky Helmet 13%, Red Card 2%, Lum Berry 1%, Sitrus Berry 1%, Fairy Feather 1% | Life Orb 81%, Rocky Helmet 14%, Red Card 2%, Lum Berry 1%, Sitrus Berry 1% | item guessed 52%, item shown 42%, opgg 4%, undated 2% |
| Gengar | Gengarite 87%, Focus Sash 13% | Gengarite 87%, Focus Sash 13% | item shown 72%, item guessed 27%, undated 1% |
| Meowscarada | Choice Scarf 49%, Focus Sash 39%, Life Orb 12% | Choice Scarf 49%, Focus Sash 40%, Life Orb 10% | item guessed 78%, item shown 19%, undated 2%, opgg 2% |
| Basculegion | Choice Scarf 60%, Focus Sash 33%, Life Orb 5%, Sitrus Berry 2% | Choice Scarf 61%, Focus Sash 34%, Life Orb 3%, Sitrus Berry 2% | item guessed 88%, item shown 8%, opgg 2%, undated 2% |
| Greninja | Greninjite 54%, Focus Sash 24%, Life Orb 16%, Leftovers 4%, Choice Specs 2% | Greninjite 54%, Focus Sash 24%, Life Orb 15%, Leftovers 4%, Choice Specs 2% | item guessed 62%, item shown 37%, undated 1% |
| Lucario | Lucarionite Z 72%, Lucarionite 28% | Lucarionite Z 72%, Lucarionite 28% | item shown 67%, item guessed 30%, undated 2%, opgg 1% |
| Charizard | Charizardite Y 67%, Charizardite X 33% | Charizardite Y 67%, Charizardite X 33% | item shown 72%, item guessed 25%, undated 3%, opgg 1% |
| Gyarados | Gyaradosite 48%, Rocky Helmet 36%, Expert Belt 8%, Leftovers 3%, Chesto Berry 2%, Assault Vest 1% | Gyaradosite 47%, Rocky Helmet 36%, Expert Belt 8%, Leftovers 3%, Chesto Berry 2%, Assault Vest 1% | item guessed 56%, item shown 42%, undated 1%, opgg 1% |
| Rillaboom | Choice Band 78%, Assault Vest 11%, Life Orb 9%, Miracle Seed 1%, Big Root 1% | Choice Band 81%, Assault Vest 11%, Life Orb 8% | item guessed 86%, item shown 8%, opgg 4%, undated 2% |
| Metagross | Metagrossite 100% | Metagrossite 100% | item shown 68%, item guessed 30%, undated 2%, opgg 1% |
| Regieleki | Light Clay 51%, Choice Specs 45%, Life Orb 3%, Normal Gem 1% | Light Clay 51%, Choice Specs 44%, Life Orb 3%, Normal Gem 1% | item guessed 95%, item shown 4%, opgg 1% |
| Gholdengo | Air Balloon 29%, Choice Specs 25%, Leftovers 23%, Choice Scarf 15%, Weakness Policy 4%, Life Orb 2% | Air Balloon 28%, Choice Specs 25%, Leftovers 23%, Choice Scarf 16%, Weakness Policy 5%, Life Orb 2% | item guessed 68%, item shown 29%, undated 3% |
| Dondozo | Leftovers 64%, Rocky Helmet 24%, Assault Vest 7%, Sitrus Berry 3%, Mirror Herb 1%, Chesto Berry 1% | Leftovers 64%, Rocky Helmet 24%, Assault Vest 7%, Sitrus Berry 3%, Mirror Herb 1%, Shuca Berry 1% | item shown 74%, item guessed 25%, opgg 1% |
| Aegislash | Weakness Policy 44%, Spell Tag 19%, Focus Sash 16%, Leftovers 14%, Life Orb 4%, Choice Band 3% | Weakness Policy 42%, Spell Tag 20%, Focus Sash 16%, Leftovers 15%, Life Orb 4%, Choice Band 3% | item guessed 71%, item shown 25%, opgg 4%, undated 1% |
| Mawile | Mawilite 100% | Mawilite 100% | item shown 83%, item guessed 14%, opgg 2% |
| Umbreon | Leftovers 91%, Sitrus Berry 5%, Rocky Helmet 3% | Leftovers 91%, Sitrus Berry 5%, Rocky Helmet 3% | item shown 82%, item guessed 16%, undated 1%, opgg 1% |
| Latios | Choice Specs 43%, Life Orb 26%, Choice Scarf 14%, Focus Sash 10%, Latiosite 7% | Choice Specs 41%, Life Orb 27%, Choice Scarf 15%, Focus Sash 10%, Latiosite 6% | item guessed 82%, item shown 12%, opgg 5% |
| Baxcalibur | Baxcalibrite 51%, Focus Sash 37%, Life Orb 10%, Assault Vest 1% | Baxcalibrite 51%, Focus Sash 37%, Life Orb 10%, Assault Vest 2% | item guessed 74%, item shown 22%, opgg 3%, undated 2% |
| Rotom-Heat | Rocky Helmet 41%, Leftovers 35%, Sitrus Berry 23%, Choice Specs 2% | Rocky Helmet 40%, Leftovers 35%, Sitrus Berry 22%, Choice Specs 2% | item shown 50%, item guessed 47%, opgg 2%, undated 1% |
| Cinderace | Life Orb 37%, Focus Sash 36%, Choice Scarf 25%, Assault Vest 2% | Life Orb 37%, Focus Sash 36%, Choice Scarf 25%, Assault Vest 2% | item guessed 68%, item shown 28%, opgg 2%, undated 2% |
| Latias | Latiasite 58%, Rocky Helmet 21%, Choice Specs 6%, Sitrus Berry 6%, Choice Scarf 4%, Focus Sash 4% | Latiasite 59%, Rocky Helmet 21%, Choice Specs 7%, Sitrus Berry 6%, Choice Scarf 4%, Focus Sash 2% | item guessed 70%, item shown 26%, opgg 4% |
| Rotom-Wash | Sitrus Berry 40%, Leftovers 35%, Rocky Helmet 17%, Choice Specs 4%, Assault Vest 2%, Choice Scarf 2% | Sitrus Berry 42%, Leftovers 35%, Rocky Helmet 17%, Choice Specs 4%, Assault Vest 2% | item guessed 55%, item shown 40%, opgg 2%, undated 2% |
| Gliscor | Toxic Orb 98%, Choice Band 1%, Choice Scarf 1% | Toxic Orb 98%, Choice Band 1%, Choice Scarf 1% | item shown 54%, item guessed 45%, opgg 1% |
| Blaziken | Blazikenite 71%, Life Orb 18%, Air Balloon 5%, Weakness Policy 2%, Psychic Seed 2%, Leftovers 2% | Blazikenite 70%, Life Orb 19%, Air Balloon 5%, Weakness Policy 2%, Psychic Seed 2%, Leftovers 2% | item shown 64%, item guessed 34%, undated 2% |
| Clefable | Clefablite 86%, Red Card 5%, Leftovers 5%, Mental Herb 1%, Rocky Helmet 1%, Focus Sash 1% | Clefablite 87%, Red Card 5%, Leftovers 3%, Mental Herb 1%, Rocky Helmet 1%, Focus Sash 1% | item shown 74%, item guessed 22%, opgg 2%, undated 2% |
| Kingambit | Black Glasses 45%, Sitrus Berry 31%, Leftovers 21%, Life Orb 2% | Black Glasses 45%, Sitrus Berry 32%, Leftovers 21%, Life Orb 2% | item guessed 82%, item shown 16%, undated 2% |
| Ninetales-Alola | Light Clay 97%, Choice Specs 3% | Light Clay 97%, Choice Specs 3% | item guessed 96%, opgg 2%, undated 2% |
| Lopunny | Lopunnite 98%, Sitrus Berry 2% | Lopunnite 97%, Sitrus Berry 3% | item shown 88%, item guessed 12%, undated 1% |
| Grimmsnarl | Light Clay 92%, Leftovers 8% | Light Clay 92%, Leftovers 8% | item guessed 89%, item shown 8%, opgg 3%, undated 1% |
| Ceruledge | Focus Sash 87%, Weakness Policy 5%, Life Orb 3%, Choice Band 3%, Leftovers 1% | Focus Sash 89%, Weakness Policy 5%, Choice Band 3%, Life Orb 3% | item guessed 62%, item shown 36%, undated 2% |
| Indeedee | Terrain Extender 50%, Focus Sash 36%, Choice Scarf 11%, Choice Specs 3% | Terrain Extender 50%, Focus Sash 36%, Choice Scarf 11%, Choice Specs 3% | item guessed 75%, item shown 21%, undated 4% |
