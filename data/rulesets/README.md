# data/rulesets/

One file per regulation and game type, generated from a Showdown format by `tools/data/gen_ruleset.js`. Ids are
numbers of `data/ids.json` (append-only, see `data/README.md`).

| Field | What | Showdown source |
|---|---|---|
| `name`, `format`, `format_name`, `mod`, `showdown_commit` | which format, from which checkout | `Dex.formats.get` |
| `game_type`, `active_per_side` | singles 1, doubles 2 | format `gameType` |
| `team` | `min`/`max` team size, `bring` (picked team size), `max_moves` | rule table numbers |
| `level` | `adjust_level` 50: every Pokémon battles at level 50 whatever its set says | rule table numbers |
| `stat_points` | `total` 66, `per_stat` 32, `ivs` 31 | `evlimit` Auto for champions mods; `validateStats` |
| `clauses` | Species Clause, Item Clause (copies allowed), Nickname Clause, Team Preview, Open Team Sheets, duplicate moves, the sleep/OHKO/evasion clauses (false when absent), obtainability | rule table |
| `mega` | Mega Evolution allowed (`tag:mega` not banned), one per side | `runMegaEvo` clears the side |
| `terastal` | false for champions mods | `sim/pokemon.ts`, `sim/team-validator.ts` |
| `bans`, `rules` | the resolved rule table, each rule with the rule that added it | `getRuleTable` |
| `timer` | for reference | rule table timer |
| `legal` | `species` (team species plus the battle-only forms they reach), `team_species`, `moves`, `items`, `abilities` | `TeamValidator` `checkSpecies`/`checkItem`/`checkMove`/`checkAbility` |
| `required_item` | team species that must hold an item | species `requiredItem` |
| `learnsets.by_species` | legal moves each legal team species can learn | `TeamValidator.checkCanLearn` |
| `overrides` | every engine-table field this mod changes against the base mod: `{table, id, key, field, base, value}` | `gen_sim_data.js` run on both mods with the same registry |
| `structure_differences` | conditions only in one mod, natures, type chart or move-flag set differing | same |

A rule the generator does not know stops it, so a new regulation cannot drop a rule silently: map it in
`gen_ruleset.js` (`MAPPED`, then a field) and rerun.

Present files: `regmc-singles.json` (`gen9championsbssregmc`) and `regmc-doubles.json` (`gen9championsvgc2026regmc`).
Both: 382 legal species (293 team species, 89 battle-only forms incl. 82 Megas), 515 moves, 166 items, 317
abilities, 17,364 learnable pairs, no overrides. They differ only in game type, bring (3 or 4) and Open Team Sheets.
The learnsets equal the observation's table (`obs/src/learnsets.rs`) for all 293 team species.

## How a new regulation is added

Showdown keeps the current regulation in mod `champions` and freezes older ones as `championsregm<x>` (Reg M-B is
`championsregmb` today). Steps, from the repo root with `SHOWDOWN_DIR` set to the Showdown checkout:

1. Update the Showdown checkout to a commit that has the new formats and build it (`node build`). Find the format
   ids: `node -e "const {Dex}=require(process.env.SHOWDOWN_DIR+'/dist/sim');console.log(Dex.formats.all().filter(f=>/champions/.test(f.id)).map(f=>f.id+' '+f.mod).join('\n'))"`.
2. If the new regulation should be the base (recommended: the newest one), set `DEFAULT_FORMAT` in
   `tools/data/common.js` to its singles format id.
3. `node tools/data/gen_sim_data.js --format <new singles format>`: appends the new ids to `data/ids.json`,
   rewrites `engine/src/sim/data/generated.rs` (new rows at the end, and the `*_BY_ID` sorted indexes the id
   lookups use) and `tools/rig/data/{plain,stage2,stage3}_moves.json`.
4. `node tools/data/gen_data.js --format <new singles format>`: `data/species.json`, `moves.json`, `SOURCE.json`.
5. `node tools/data/gen_ruleset.js --format <new singles format>` and `--format <new doubles format>`, then
   rerun it for every older ruleset kept (`--format gen9championsbssregmc`, `--format gen9championsvgc2026regmc`)
   so their `overrides` are against the new base. Check each file's `overrides`, `structure_differences` and
   `overrides_base.tables_match_committed` (true when the base tables equal the committed `generated.rs`).
6. `python tools/obs/gen_learnsets.py [--mod <mod>]`: `obs/src/learnsets.rs` (it reads
   `data/mods/<mod>/learnsets.ts`, default `champions`).
7. `node tools/data/damage_fixture.js` when the plain move pool or the mod's damage changed.
8. `python tools/data/check_team.py <each team pool> --ruleset <name>`; the gym's checker must agree
   (`CG_EXTRA_RULESETS=<folder of the new files> python python/tests/test_rulesets.py`).
9. Try it: `DoublesEnv(..., ruleset="path/to/regmd-doubles.json")`. To build it into the wheel, add the file to
   `EMBEDDED` in `env/src/ruleset.rs` (then `ruleset="regmd-doubles"`). Then cargo tests and the rig.

What changes in the repo: `data/ids.json` grows (appended lines only; a diff that changes an existing line is
wrong), new `data/rulesets/*.json`, `generated.rs` tables grow at the end (existing rows can change when the new
mod changes them; those changes are the old rulesets' overrides), `data/*.json` gain keys, `obs/src/learnsets.rs`
gains rows, the observation vocab sizes grow (embedding tables of trained models gain rows; old rows keep their
meaning).

## Second regulation, proved with Reg M-B as the stand-in

Reg M-B (`gen9championsbssregmb`, `gen9championsvgc2026regmb`, mod `championsregmb`) was run through steps 3 to 5
in a scratch folder.

Against the M-C registry (M-B is a subset): no id moved, nothing appended (species 392, moves 516, items 167,
abilities 319 rows including "none"). The 35 M-C-only species keep their rows, filled from the M-B mod.

Forward, the way a larger regulation arrives: a registry seeded from M-B alone (357 species, 148 items), then M-C
generated on top: no M-B id moved; 35 species appended as 357..391 and 18 items as 149..166, sorted by id among
themselves; no move or ability appended.

`overrides` of regmb against the M-C base (both directions identical):

| table | id | key | field | base (M-C) | M-B |
|---|---|---|---|---|---|
| moves | 433 | strengthsap | pp | 5 | 10 |
| moves | 433 | strengthsap | max_pp | 8 | 12 |
| moves | 506 | wish | pp | 5 | 10 |
| moves | 506 | wish | max_pp | 8 | 12 |

Legal sets, M-C minus M-B (nothing is legal in M-B only): species 35 (29 team species: arboliva baxcalibur
cinderace farfetchd gogoat golisopod grapploct indeedee indeedeef inteleon mabosstiff mrmime pawmot perrserker
persian persianalola pincurchin rillaboom salamence sirfetchd squawkabilly squawkabillyblue squawkabillywhite
squawkabillyyellow swalot thievul toxtricity toxtricitylowkey wigglytuff; Megas absolmegaz baxcaliburmega
garchompmegaz golisopodmega lucariomegaz salamencemega); items 18 (absolitez airballoon baxcalibrite bindingband
ejectbutton electricseed garchompitez golisopite grassyseed leek lucarionitez mistyseed normalgem psychicseed
redcard rockyhelmet salamencite terrainextender); moves and abilities the same. Learnsets: one species differs,
Archaludon learns Metal Burst and Mirror Coat in M-B and Slash in M-C.

The checker agrees with Showdown's validator team by team: on the 430-team singles pool, `regmb-singles` rejects
381 teams and Showdown's `gen9championsbssregmb` rejects the same 381.

## Team pools under Reg M-C

`python tools/data/check_team.py`: `python/champions_gym/data/teams.json` and `tools/rig/data/teams.json` (430
teams each) all pass `regmc-singles`; `tools/rig/data/doubles/teams.json` (300 teams) all pass `regmc-doubles`.
Showdown's validator accepts the same teams. One warning, 25 singles teams: base Blastoise with Mega Launcher (17)
and base Charizard with Tough Claws (8), the abilities of the Megas their stones give. Showdown's validator accepts
them only by rewriting the set to the base's first ability (Torrent, Blaze); CG and the rig's Showdown battles,
which do not run the validator, play the ability as written before Mega Evolution.

## What reads a ruleset today, and what does not

The gym reads rulesets when a team pool loads and when a battle starts, never per turn.

1. **Id lookup.** `SpeciesId::from_id` and the others binary-search a sorted index per table (`SPECIES_BY_ID`,
   ... in `generated.rs`), so rows appended at the end are found. Conditions and natures are generated sorted.
2. **Ruleset value.** `env/src/ruleset.rs` `Ruleset`: name, format, game type, active per side, team and bring
   sizes, max moves, level range, stat points (66 total, 32 per stat), Species, Item and Nickname Clause,
   duplicate moves, legal species / team species / moves / items / abilities as bitsets over table ids,
   learnsets, required items, overrides. `regmc-singles` and `regmc-doubles` are built in (`EMBEDDED`); any other
   ruleset loads from a JSON path. A ruleset the engine cannot play is refused with an error naming the field:
   an override other than move `pp` / `max_pp`, a `pp` override that changes Transform's min(pp, 5), an override
   whose `base` differs from the engine's table, `structure_differences`, ids beyond the tables, a level other
   than 50, Terastallization, not one Mega per side, the sleep/freeze/OHKO/evasion/endless clauses, rosters
   other than six.
3. **Team check.** `Ruleset::check_team` mirrors `tools/data/check_team.py` (same problem kinds; warnings do
   not reject). `TeamPool::read_under` reads each team's sets, then checks it; failing teams go to `errors`
   (the gym's `team_errors` / `strict_teams`), warned ones to `warnings` (the 25 Mega-ability teams). Python:
   `check_teams(path, ruleset=...)` (default None: only read), `team_problems(path, ruleset)`; `python/tests/test_rulesets.py` compares
   both checkers team by team on the three pools, on broken teams and on extra ruleset files.
4. **Start.** Move `max_pp` overrides enter the State at the start (`State::start_under`,
   `State::start_doubles_under`, `build_mon_under`); `DoublesEnv` starts its battles under its pool's
   ruleset. Bring size and active count are checked against the engine (`Ruleset::require`: singles brings 3
   with one active, doubles 4 with two); a ruleset of the other game type is refused. The singles `BatchEnv`
   refuses a ruleset with overrides: its Battle (each seat's view) and the observation read PP from the tables.
5. **Gym arguments.** `BatchEnv(..., ruleset=...)` defaults to None (no ruleset check, as before: synthetic
   pools and probe teams keep working); `ruleset="regmc-singles"` checks the pool. `DoublesEnv(...,
   ruleset="regmc-doubles")` checks by default. A built-in name or a file path; None only reads the teams.
   `RULESETS` lists the built-in names.
6. **Observation.** Vocabulary sizes and the coverage counters (`abilities.rs` `TRIGGERS`, the rig's coverage
   reply) follow the table lengths. `obs/src/learnsets.rs` stays one table for all rulesets; per-ruleset
   learnsets are in the ruleset files and the team check.
7. **Generated teams.** `players::gen::random_battle_in(rng, preview, &ruleset.allowed())` and
   `sim_play --ruleset <name or path>` draw only from a ruleset's legal sets; without them the draws are the
   same as before (all table rows).
8. **Formats in tools.** `sd_prob.js`, `sd_tables.js`, `doubles_pool.js` and `doubles_record.py` take
   `--format` (default today's), `gen_learnsets.py` takes `--mod`. `tools/showdown-oracle/oracle.js` and the
   dumps under `docs/investigation/` still name Reg M-C.

What a new regulation still needs by hand:

- When it becomes the base table, every field it changes becomes an override of the older rulesets. Only move
  `pp` / `max_pp` can be applied, so keeping an older regulation playable after another field changes (base
  power, a species' stats, an ability's text) needs an override layer or a second generated table set in the
  engine; until then CG refuses that older ruleset by name of the field.
- New moves, abilities and items get table rows, but their effects are engine code: a row without an
  implementation makes battles inexact (`s.unimpl`), as today.
- Singles under a ruleset with overrides needs the Battle and the observation to read the ruleset's PP.
- Bring sizes and active counts other than 3/1 and 4/2, rosters other than six, other levels: engine work.
- Models: vocabulary sizes grow with appended ids (embedding tables gain rows; `neural.py` checks the sizes).
