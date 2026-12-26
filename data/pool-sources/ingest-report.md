# Ingest report: teams.json

champions_gym 1.2.0, ruleset `regmd-singles`.

## Counts

- 2992 teams: 780 undated, 2186 pcsa-ladder, 26 opgg
- ladder ids: 788 new, 49 with changed builds, 1349 unchanged, 0 gone

## Ruleset check

- accepted 2992, rejected 0
- warnings: 309 on 215 teams
  - pcsa-ladder: attacks with no investment: 206
  - undated: Choice item with status moves: 70
  - undated: Mega's ability, Showdown rewrites it: 25
  - opgg: nature raises an attacking stat with no points: 3
  - opgg: attacks with no investment: 2
  - opgg: Assault Vest with status moves: 1
  - opgg: Choice item with status moves: 1
  - pcsa-ladder: nature lowers the only attacking stat: 1

Ladder warnings:

- `baxcalibur-charizard-empoleon-garchomp-gyarados-heatran`: nature lowers the only attacking stat: empoleon build 2: empoleon Calm: lowers atk (stealthrock,yawn,flipturn,roar)
- `corviknight-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 5: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 7: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-primarina-salamence-umbreon~2`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-hippowdon-primarina-salamence-umbreon`: attacks with no investment: gengar build 7: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-hippowdon-primarina-salamence-umbreon`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-regieleki-zangoose-zoroarkhisui`: attacks with no investment: gengar build 11: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-regieleki-zangoose-zoroarkhisui`: attacks with no investment: gengar build 26: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-gengar-gliscor-lucario-meowscarada-snorlax`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-indeedee-primarina-umbreon`: attacks with no investment: gengar build 1: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-lucario-primarina`: attacks with no investment: gengar build 4: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=12, hp+def+spd=22
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 1: gengar Timid: spa=12, hp+def+spd=22
- `corviknight-garchomp-gengar-milotic-salamence-umbreon`: attacks with no investment: gengar build 2: gengar Timid: spa=12, hp+def+spd=22
- `garchomp-golisopod-meowscarada-primarina-skeledirge-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-golisopod-meowscarada-primarina-skeledirge-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-ditto-gengar-golisopod-hippowdon-rotomwash`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-ditto-gengar-golisopod-hippowdon-rotomwash`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-primarina-rotomheat-starmie-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-primarina-rotomheat-starmie-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-hippowdon-meowscarada-primarina-salamence`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-hippowdon-meowscarada-primarina-salamence`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dragonite-gengar-golisopod-primarina-rillaboom`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dragonite-gengar-golisopod-primarina-rillaboom`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-gliscor-rillaboom-snorlax`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gholdengo-gyarados-kingambit-sneasler-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-gholdengo-gyarados-kingambit-sneasler-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `garchomp-latios-primarina-rotomheat-scizor-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-latios-primarina-rotomheat-scizor-staraptor`: attacks with no investment: staraptor build 23: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-cinderace-dragonite-gengar-metagross-primarina`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dragonite-garchomp-gengar-swampert-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dragonite-garchomp-gengar-swampert-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `clefable-gengar-glimmora-gliscor-regieleki-umbreon`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `clefable-gengar-glimmora-gliscor-regieleki-umbreon`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-ceruledge-ditto-gengar-golisopod-hippowdon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-ceruledge-ditto-gengar-golisopod-hippowdon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `empoleon-kingambit-regieleki-staraptor-victreebel-volcarona`: attacks with no investment: staraptor build 3: staraptor Jolly: atk=3, hp+def+spd=31
- `dragonite-gengar-glalie-hatterene-lopunny-raichu`: attacks with no investment: glalie build 4: glalie Timid: spa=12, hp+def+spd=22
- `corviknight-garchomp-gengar-hippowdon-primarina-zangoose`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-hippowdon-primarina-zangoose`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-latias-rotomwash-skarmory-tyranitar`: attacks with no investment: gengar build 1: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-dondozo-garchomp-golisopod-indeedee-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `basculegion-dondozo-garchomp-golisopod-indeedee-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-corviknight-garchomp-gengar-kangaskhan-primarina`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-corviknight-garchomp-gengar-kangaskhan-primarina`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-greninja-ninetalesalola-slowkinggalar-staraptor-volcarona`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `baxcalibur-greninja-ninetalesalola-slowkinggalar-staraptor-volcarona`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `garchomp-gengar-golisopod-primarina-rotomwash-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-primarina-rotomwash-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-charizard-gengar-steelix-swampert-whimsicott`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-charizard-gengar-steelix-swampert-whimsicott`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `cinderace-gengar-golisopod-indeedee-rillaboom-samurotthisui`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `cinderace-gengar-golisopod-indeedee-rillaboom-samurotthisui`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-ceruledge-gengar-mimikyu-sableye-sinistcha`: attacks with no investment: gengar build 9: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gholdengo-glimmora-meowscarada-samurotthisui-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-gholdengo-glimmora-meowscarada-samurotthisui-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `heatran-latias-primarina-regieleki-rillaboom-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `heatran-latias-primarina-regieleki-rillaboom-staraptor`: attacks with no investment: staraptor build 23: staraptor Jolly: atk=7, hp+def+spd=27
- `gengar-meowscarada-rotomwash-salamence-scizor-swampert`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `gengar-meowscarada-rotomwash-salamence-scizor-swampert`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-primarina-salamence-vanilluxe`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-primarina-salamence-vanilluxe`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-dragonite-gengar-glimmora-gliscor-scizor`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-dragonite-gengar-glimmora-gliscor-scizor`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-charizard-gengar-primarina-rillaboom-scizor`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-charizard-gengar-primarina-rillaboom-scizor`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-basculegion-corviknight-gengar-salamence-umbreon`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-empoleon-gengar-gliscor-incineroar-meowscarada`: attacks with no investment: gengar build 7: gengar Timid: spa=10, hp+def+spd=24
- `aegislash-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `aegislash-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 5: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-corviknight-garchomp-gengar-mimikyu-primarina`: attacks with no investment: gengar build 11: gengar Timid: spa=10, hp+def+spd=24
- `banette-basculegion-kingambit-pawmot-staraptor-victreebel`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `banette-basculegion-kingambit-pawmot-staraptor-victreebel`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-basculegion-kingambit-lopunny-staraptor-victreebel`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `archaludon-basculegion-kingambit-lopunny-staraptor-victreebel`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `garchomp-gengar-gyarados-heatran-lucario-ninetalesalola`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-gyarados-heatran-lucario-ninetalesalola`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-gengar-metagross-rillaboom-rotomheat-snorlax`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-gengar-metagross-rillaboom-rotomheat-snorlax`: attacks with no investment: gengar build 19: gengar Timid: spa=10, hp+def+spd=24
- `annihilape-archaludon-gengar-primarina-salamence-zangoose`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `annihilape-archaludon-gengar-primarina-salamence-zangoose`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-kleavor-pelipper-rotomwash-swampert`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-kleavor-pelipper-rotomwash-swampert`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-primarina-salamence-umbreon~3`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `ampharos-archaludon-dragapult-espeon-polteageist-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `ampharos-archaludon-dragapult-espeon-polteageist-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `dondozo-gengar-golisopod-indeedee-snorlax-tyranitar`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-gliscor-golisopod-primarina-rillaboom`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-gliscor-golisopod-primarina-rillaboom`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-gholdengo-primarina-salamence-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-gholdengo-primarina-salamence-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `delphox-dondozo-garganacl-gengar-gliscor-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `delphox-dondozo-garganacl-gengar-gliscor-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-meowscarada-milotic-rotomheat`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-meowscarada-milotic-rotomheat`: attacks with no investment: gengar build 7: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-azumarill-garchomp-gengar-heatran-staraptor`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-azumarill-garchomp-gengar-heatran-staraptor`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-azumarill-garchomp-gengar-heatran-staraptor`: attacks with no investment: staraptor build 6: staraptor Jolly: atk=3, hp+def+spd=31
- `arboliva-gengar-golisopod-greninja-heatran-hippowdon`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `ceruledge-goodrahisui-hippowdon-meowscarada-primarina-staraptor`: attacks with no investment: staraptor build 2: staraptor Jolly: atk=3, hp+def+spd=31
- `ceruledge-goodrahisui-hippowdon-meowscarada-primarina-staraptor`: attacks with no investment: staraptor build 6: staraptor Jolly: atk=7, hp+def+spd=27
- `cinderace-garchomp-gengar-golisopod-primarina-regieleki`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `cinderace-garchomp-gengar-golisopod-primarina-regieleki`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-metagross-ninetalesalola-samurotthisui`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `dondozo-garchomp-gengar-metagross-ninetalesalola-samurotthisui`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `bellibolt-dragonite-gengar-hippowdon-metagross-primarina`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `bellibolt-dragonite-gengar-hippowdon-metagross-primarina`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-primarina-rotomheat-scizor-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-primarina-rotomheat-scizor-umbreon`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `dragonite-garchomp-gengar-greninja-metagross-samurotthisui`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `dragonite-garchomp-gengar-greninja-metagross-samurotthisui`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `gengar-hippowdon-meowscarada-primarina-salamence-scizor`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `gengar-hippowdon-meowscarada-primarina-salamence-scizor`: attacks with no investment: gengar build 21: gengar Timid: spa=10, hp+def+spd=24
- `aegislash-empoleon-garchomp-gyarados-primarina-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `aegislash-empoleon-garchomp-gyarados-primarina-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `cobalion-garchomp-gengar-gyarados-mimikyu-ninetalesalola`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `cobalion-garchomp-gengar-gyarados-mimikyu-ninetalesalola`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-gengar-golisopod-hippowdon-hydreigon-primarina`: attacks with no investment: gengar build 1: gengar Timid: spa=10, hp+def+spd=24
- `gengar-gliscor-metagross-primarina-rotomheat-umbreon`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-primarina-sceptile-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-primarina-sceptile-umbreon`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-primarina-rotomheat-samurotthisui`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-primarina-rotomheat-samurotthisui`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `charizard-dondozo-gengar-gliscor-meowscarada-primarina`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `charizard-dondozo-gengar-gliscor-meowscarada-primarina`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `delphox-garchomp-gengar-gyarados-mawile-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `delphox-garchomp-gengar-gyarados-mawile-umbreon`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-gengar-gliscor-kingambit-rillaboom-snorlax`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-gengar-gliscor-kingambit-rillaboom-snorlax`: attacks with no investment: gengar build 10: gengar Timid: spa=10, hp+def+spd=24
- `empoleon-garchomp-gholdengo-greninja-staraptor-volcarona`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `empoleon-garchomp-gholdengo-greninja-staraptor-volcarona`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `blaziken-gengar-porygonz-starmie-vanilluxe-whimsicott`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `blaziken-gengar-porygonz-starmie-vanilluxe-whimsicott`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `cinderace-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `cinderace-garchomp-gengar-primarina-salamence-umbreon`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `charizard-corviknight-garchomp-gengar-primarina-umbreon~2`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `charizard-corviknight-garchomp-gengar-primarina-umbreon~2`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `absol-archaludon-glalie-gyarados-staraptor-swampert`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `absol-archaludon-glalie-gyarados-staraptor-swampert`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-glimmora-greninja-mimikyu-rotomheat-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `archaludon-glimmora-greninja-mimikyu-rotomheat-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `garchomp-gengar-metagross-primarina-rotomheat-samurotthisui`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-metagross-primarina-rotomheat-samurotthisui`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-metagross-primarina-rotomwash-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-metagross-primarina-rotomwash-umbreon`: attacks with no investment: gengar build 4: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-corviknight-garchomp-gengar-hippowdon-primarina`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-corviknight-garchomp-gengar-hippowdon-primarina`: attacks with no investment: gengar build 9: gengar Timid: spa=10, hp+def+spd=24
- `ceruledge-meganium-pawmot-pelipper-slowkinggalar-staraptor`: attacks with no investment: staraptor build 2: staraptor Jolly: atk=3, hp+def+spd=31
- `archaludon-basculegion-baxcalibur-hippowdon-lucario-staraptor`: attacks with no investment: staraptor build 5: staraptor Jolly: atk=3, hp+def+spd=31
- `corviknight-garchomp-gengar-golisopod-primarina-regieleki`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-golisopod-primarina-regieleki`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `ceruledge-garchomp-gengar-glalie-golisopod-umbreon`: attacks with no investment: glalie build 7: glalie Timid: spa=12, hp+def+spd=22
- `corviknight-dragonite-gengar-metagross-primarina-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-dragonite-gengar-metagross-primarina-umbreon`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-corviknight-gengar-goodrahisui-salamence-umbreon`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-corviknight-gengar-goodrahisui-salamence-umbreon`: attacks with no investment: gengar build 10: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-gliscor-golisopod-rillaboom-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `blaziken-garchomp-glalie-latios-meowscarada-starmie`: attacks with no investment: glalie build 7: glalie Timid: spa=12, hp+def+spd=22
- `garchomp-gholdengo-glimmora-gyarados-primarina-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-gholdengo-glimmora-gyarados-primarina-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-chimecho-garchomp-gengar-primarina-taurospaldeablaze`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-chimecho-garchomp-gengar-primarina-taurospaldeablaze`: attacks with no investment: gengar build 15: gengar Timid: spa=10, hp+def+spd=24
- `clefable-dondozo-gengar-gliscor-scolipede-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `clefable-dondozo-gengar-gliscor-scolipede-umbreon`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `dragonite-gengar-hippowdon-metagross-primarina-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-garchomp-gengar-glalie-lucario-starmie`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-heatran-primarina-salamence-umbreon`: attacks with no investment: gengar build 5: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-heatran-primarina-salamence-umbreon`: attacks with no investment: gengar build 16: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-gengar-hippowdon-indeedee-primarina-salamence`: attacks with no investment: gengar build 1: gengar Timid: spa=10, hp+def+spd=24
- `gengar-hippowdon-porygonz-primarina-salamence-umbreon`: attacks with no investment: gengar build 2: gengar Timid: spa=10, hp+def+spd=24
- `gengar-gliscor-latios-lopunny-skarmory-snorlax`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `gengar-gliscor-latios-lopunny-skarmory-snorlax`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-basculegion-dondozo-lopunny-skeledirge-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `archaludon-basculegion-dondozo-lopunny-skeledirge-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `basculegion-corviknight-garchomp-gengar-lucario-snorlax`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-corviknight-garchomp-gengar-lucario-snorlax`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-meowscarada-primarina-rotomheat`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-golisopod-meowscarada-primarina-rotomheat`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `basculegion-corviknight-ditto-greninja-pawmot-staraptor`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `basculegion-corviknight-ditto-greninja-pawmot-staraptor`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `archaludon-gengar-gliscor-golisopod-primarina-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-gengar-gliscor-golisopod-primarina-umbreon`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `aegislash-garchomp-glimmora-greninja-staraptor-volcarona`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `aegislash-garchomp-glimmora-greninja-staraptor-volcarona`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `blaziken-corviknight-gengar-latios-starmie-whimsicott`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `blaziken-corviknight-gengar-latios-starmie-whimsicott`: attacks with no investment: gengar build 9: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-gliscor-lucario-umbreon`: attacks with no investment: gengar build 0: gengar Timid: spa=10, hp+def+spd=24
- `corviknight-garchomp-gengar-gliscor-lucario-umbreon`: attacks with no investment: gengar build 4: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-mimikyu-samurotthisui-staraptor-volcarona`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-mimikyu-samurotthisui-staraptor-volcarona`: attacks with no investment: gengar build 9: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-mimikyu-samurotthisui-staraptor-volcarona`: attacks with no investment: staraptor build 7: staraptor Jolly: atk=3, hp+def+spd=31
- `garchomp-gengar-mimikyu-samurotthisui-staraptor-volcarona`: attacks with no investment: staraptor build 24: staraptor Jolly: atk=7, hp+def+spd=27
- `baxcalibur-blaziken-empoleon-gengar-gliscor-samurotthisui`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `baxcalibur-blaziken-empoleon-gengar-gliscor-samurotthisui`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-cinderace-corviknight-floetteeternal-garchomp-gengar`: attacks with no investment: gengar build 3: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-cinderace-corviknight-floetteeternal-garchomp-gengar`: attacks with no investment: gengar build 9: gengar Timid: spa=10, hp+def+spd=24
- `dragonite-gengar-hippowdon-metagross-primarina-snorlax`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `dragonite-gengar-hippowdon-metagross-primarina-snorlax`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `bellibolt-gengar-indeedee-primarina-scovillain-umbreon`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `bellibolt-gengar-indeedee-primarina-scovillain-umbreon`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dondozo-floetteeternal-gengar-gliscor-lucario`: attacks with no investment: gengar build 6: gengar Timid: spa=10, hp+def+spd=24
- `archaludon-dondozo-floetteeternal-gengar-gliscor-lucario`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-indeedee-lucario-primarina-umbreon`: attacks with no investment: gengar build 7: gengar Timid: spa=10, hp+def+spd=24
- `garchomp-gengar-indeedee-lucario-primarina-umbreon`: attacks with no investment: gengar build 13: gengar Timid: spa=10, hp+def+spd=24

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
| Garchomp | Garchompite Z 36%, Sitrus Berry 22%, Rocky Helmet 18%, Focus Sash 18%, Choice Scarf 2%, Chesto Berry 1% | Garchompite Z 35%, Sitrus Berry 22%, Rocky Helmet 18%, Focus Sash 18%, Chesto Berry 1%, Choice Band 1% | item guessed 54%, item shown 43%, opgg 1%, undated 1% |
| Primarina | Assault Vest 57%, Sitrus Berry 20%, Choice Specs 9%, Leftovers 8%, Chesto Berry 3%, Mystic Water 2% | Assault Vest 57%, Sitrus Berry 19%, Choice Specs 9%, Leftovers 8%, Chesto Berry 3%, Mystic Water 2% | item guessed 86%, item shown 12%, opgg 1%, undated 1% |
| Golisopod | Golisopite 99% | Golisopite 99% | item shown 73%, item guessed 25%, opgg 1%, undated 1% |
| Salamence | Salamencite 98%, Life Orb 1%, Choice Specs 1%, Shell Bell 1% | Salamencite 98%, Life Orb 1%, Choice Specs 1%, Shell Bell 1% | item shown 74%, item guessed 25%, undated 1% |
| Archaludon | Red Card 37%, Sitrus Berry 27%, Choice Specs 13%, Leftovers 7%, Assault Vest 5%, Shell Bell 4% | Red Card 38%, Sitrus Berry 27%, Choice Specs 13%, Leftovers 7%, Assault Vest 5%, Shell Bell 4% | item guessed 62%, item shown 37%, undated 1% |
| Hippowdon | Sitrus Berry 49%, Rocky Helmet 31%, Leftovers 19% | Sitrus Berry 49%, Rocky Helmet 31%, Leftovers 19% | item shown 64%, item guessed 34%, undated 1%, opgg 1% |
| Dragonite | Dragoninite 38%, Weakness Policy 35%, Rocky Helmet 13%, Choice Band 10%, Expert Belt 1%, Lum Berry 1% | Dragoninite 37%, Weakness Policy 36%, Rocky Helmet 13%, Choice Band 10%, Expert Belt 1%, Lum Berry 1% | item guessed 53%, item shown 46%, opgg 1%, undated 1% |
| Mimikyu | Life Orb 79%, Rocky Helmet 13%, Lum Berry 3%, Red Card 2%, Scope Lens 1%, Spell Tag 1% | Life Orb 79%, Rocky Helmet 14%, Lum Berry 3%, Red Card 2%, Scope Lens 1%, Sitrus Berry 1% | item shown 51%, item guessed 45%, opgg 2%, undated 1% |
| Basculegion | Choice Scarf 61%, Focus Sash 30%, Life Orb 4%, Sitrus Berry 2%, Mystic Water 1%, Choice Band 1% | Choice Scarf 61%, Focus Sash 31%, Life Orb 3%, Sitrus Berry 2%, Mystic Water 1%, Choice Band 1% | item guessed 93%, item shown 5%, opgg 1%, undated 1% |
| Lucario | Lucarionite Z 72%, Lucarionite 28% | Lucarionite Z 72%, Lucarionite 28% | item shown 66%, item guessed 33%, undated 1% |
| Corviknight | Rocky Helmet 90%, Leftovers 7%, Sitrus Berry 2%, Occa Berry 1% | Rocky Helmet 90%, Leftovers 7%, Sitrus Berry 2%, Occa Berry 1% | item shown 65%, item guessed 34%, undated 1% |
| Gengar | Gengarite 82%, Focus Sash 18% | Gengarite 82%, Focus Sash 18% | item shown 73%, item guessed 27% |
| Greninja | Greninjite 52%, Focus Sash 26%, Life Orb 12%, Choice Specs 6%, Leftovers 3% | Greninjite 52%, Focus Sash 26%, Life Orb 12%, Choice Specs 6%, Leftovers 4% | item guessed 57%, item shown 43%, undated 1% |
| Heatran | Air Balloon 77%, Leftovers 13%, Heatranite 5%, Weakness Policy 1%, Assault Vest 1%, Life Orb 1% | Air Balloon 78%, Leftovers 13%, Heatranite 5%, Weakness Policy 2%, Rocky Helmet 1%, Life Orb 1% | item shown 66%, item guessed 30%, opgg 3% |
| Meowscarada | Choice Scarf 43%, Focus Sash 35%, Life Orb 13%, Choice Band 8%, Sitrus Berry 1% | Choice Scarf 43%, Focus Sash 36%, Life Orb 12%, Choice Band 8%, Sitrus Berry 1% | item guessed 77%, item shown 21%, undated 1%, opgg 1% |
| Gyarados | Gyaradosite 50%, Rocky Helmet 30%, Expert Belt 10%, Assault Vest 3%, Chesto Berry 2%, Leftovers 2% | Gyaradosite 50%, Rocky Helmet 30%, Expert Belt 10%, Assault Vest 3%, Chesto Berry 2%, Leftovers 2% | item guessed 58%, item shown 40%, undated 1%, opgg 1% |
| Charizard | Charizardite Y 67%, Charizardite X 33% | Charizardite Y 67%, Charizardite X 33% | item shown 72%, item guessed 25%, undated 2%, opgg 1% |
| Metagross | Metagrossite 100% | Metagrossite 100% | item shown 70%, item guessed 29%, undated 1% |
| Rillaboom | Choice Band 78%, Assault Vest 10%, Life Orb 8%, Rocky Helmet 1%, Miracle Seed 1%, Focus Sash 1% | Choice Band 80%, Assault Vest 10%, Life Orb 8%, Rocky Helmet 1%, Focus Sash 1% | item guessed 88%, item shown 7%, opgg 3%, undated 1% |
| Umbreon | Leftovers 95%, Sitrus Berry 3%, Rocky Helmet 2% | Leftovers 94%, Sitrus Berry 3%, Rocky Helmet 2% | item shown 83%, item guessed 16%, undated 1% |
| Gholdengo | Choice Specs 30%, Air Balloon 22%, Leftovers 22%, Choice Scarf 16%, Weakness Policy 5%, Shuca Berry 3% | Choice Specs 31%, Leftovers 22%, Air Balloon 22%, Choice Scarf 16%, Weakness Policy 5%, Shuca Berry 3% | item guessed 71%, item shown 27%, undated 2% |
| Aegislash | Weakness Policy 44%, Focus Sash 18%, Leftovers 17%, Spell Tag 17%, Life Orb 3%, Choice Band 2% | Weakness Policy 43%, Focus Sash 18%, Leftovers 17%, Spell Tag 17%, Life Orb 3%, Choice Band 2% | item guessed 70%, item shown 27%, opgg 2%, undated 1% |
| Regieleki | Light Clay 48%, Choice Specs 41%, Life Orb 6%, Magnet 2%, Normal Gem 1%, Leftovers 1% | Light Clay 49%, Choice Specs 41%, Life Orb 6%, Magnet 2%, Normal Gem 1%, Leftovers 1% | item guessed 91%, item shown 8% |
| Mawile | Mawilite 100% | Mawilite 100% | item shown 85%, item guessed 13%, opgg 2% |
| Baxcalibur | Baxcalibrite 44%, Focus Sash 34%, Life Orb 7%, Choice Band 6%, Assault Vest 6%, Leftovers 1% | Baxcalibrite 44%, Focus Sash 34%, Life Orb 7%, Choice Band 6%, Assault Vest 6%, Leftovers 1% | item guessed 79%, item shown 18%, opgg 2%, undated 1% |
| Dondozo | Leftovers 65%, Rocky Helmet 22%, Assault Vest 7%, Sitrus Berry 3%, Chesto Berry 2%, Mirror Herb 1% | Leftovers 65%, Rocky Helmet 22%, Assault Vest 8%, Sitrus Berry 3%, Chesto Berry 1%, Mirror Herb 1% | item shown 73%, item guessed 27%, opgg 1% |
| Rotom-Heat | Rocky Helmet 43%, Leftovers 33%, Sitrus Berry 20%, Choice Specs 3%, Chesto Berry 1% | Rocky Helmet 43%, Leftovers 33%, Sitrus Berry 20%, Choice Specs 3%, Chesto Berry 1% | item shown 56%, item guessed 42%, opgg 1%, undated 1% |
| Cinderace | Life Orb 37%, Focus Sash 35%, Choice Scarf 24%, Assault Vest 1%, Choice Band 1% | Life Orb 37%, Focus Sash 36%, Choice Scarf 24%, Assault Vest 1%, Choice Band 1% | item guessed 70%, item shown 27%, opgg 1%, undated 1% |
| Ninetales-Alola | Light Clay 98%, Choice Specs 2% | Light Clay 98%, Choice Specs 2% | item guessed 98%, opgg 1%, undated 1% |
| Latios | Choice Specs 45%, Life Orb 23%, Choice Scarf 16%, Focus Sash 9%, Latiosite 8% | Choice Specs 43%, Life Orb 24%, Choice Scarf 16%, Focus Sash 9%, Latiosite 7% | item guessed 86%, item shown 10%, opgg 4% |
| Rotom-Wash | Sitrus Berry 36%, Leftovers 31%, Rocky Helmet 17%, Choice Specs 6%, Choice Scarf 5%, Assault Vest 5% | Sitrus Berry 37%, Leftovers 30%, Rocky Helmet 17%, Choice Specs 6%, Assault Vest 5%, Choice Scarf 5% | item guessed 60%, item shown 38%, opgg 1%, undated 1% |
| Clefable | Clefablite 86%, Leftovers 6%, Red Card 3%, Sitrus Berry 2%, Mental Herb 1%, Rocky Helmet 1% | Clefablite 86%, Leftovers 6%, Red Card 3%, Sitrus Berry 2%, Mental Herb 1%, Rocky Helmet 1% | item shown 75%, item guessed 22%, opgg 1%, undated 1% |
| Blaziken | Blazikenite 73%, Life Orb 13%, Psychic Seed 4%, Air Balloon 3%, Sitrus Berry 3%, Weakness Policy 1% | Blazikenite 72%, Life Orb 14%, Psychic Seed 4%, Air Balloon 3%, Sitrus Berry 3%, Weakness Policy 1% | item shown 58%, item guessed 40%, undated 1% |
| Gliscor | Toxic Orb 98%, Choice Band 1% | Toxic Orb 98%, Choice Band 1% | item shown 61%, item guessed 38%, opgg 1% |
| Lopunny | Lopunnite 98%, Sitrus Berry 2% | Lopunnite 98%, Sitrus Berry 2% | item shown 88%, item guessed 11% |
| Kingambit | Black Glasses 35%, Sitrus Berry 29%, Leftovers 21%, Focus Sash 8%, Aspear Berry 4%, Life Orb 2% | Black Glasses 34%, Sitrus Berry 29%, Leftovers 21%, Focus Sash 8%, Aspear Berry 5%, Life Orb 2% | item guessed 88%, item shown 10%, undated 1% |
| Ceruledge | Focus Sash 82%, Weakness Policy 8%, Life Orb 7%, Choice Band 2%, Leftovers 1%, Assault Vest 1% | Focus Sash 83%, Weakness Policy 8%, Life Orb 6%, Choice Band 2%, Assault Vest 1% | item guessed 63%, item shown 36%, undated 1% |
| Latias | Latiasite 54%, Rocky Helmet 21%, Choice Specs 11%, Sitrus Berry 6%, Choice Scarf 3%, Focus Sash 3% | Latiasite 55%, Rocky Helmet 20%, Choice Specs 12%, Sitrus Berry 6%, Choice Scarf 4%, Light Clay 2% | item guessed 73%, item shown 23%, opgg 3% |
| Indeedee | Terrain Extender 46%, Focus Sash 37%, Choice Scarf 14%, Choice Specs 4% | Terrain Extender 46%, Focus Sash 36%, Choice Scarf 14%, Choice Specs 4% | item guessed 81%, item shown 17%, undated 2% |
| Swampert | Swampertite 53%, Sitrus Berry 37%, Leftovers 4%, Rindo Berry 4%, Assault Vest 1% | Swampertite 54%, Sitrus Berry 37%, Leftovers 4%, Rindo Berry 4%, Assault Vest 1% | item shown 56%, item guessed 42%, undated 1%, opgg 1% |
