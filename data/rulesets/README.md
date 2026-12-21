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
| `tables_hash` | the hash of the base tables the file was made against; the engine refuses a file whose hash is not its compiled `TABLES_HASH` (`generated.rs`) | `common.js` `tablesHash` over the base mod's `generated.rs` |
| `overrides` | every engine-table field this mod changes against the base mod: `{table, id, key, field, base, value}` | `gen_sim_data.js` run on both mods with the same registry |
| `structure_differences` | conditions only in one mod, natures, type chart or move-flag set differing | same |
| `changed_handlers` | handlers of moves, items, abilities and conditions whose Showdown source differs from `data/handlers.json` (the sources the engine's code follows): `"moves/<id> <handler>"`, `(added)` / `(removed)`; the engine refuses a non-empty list unless every entry is in `REVIEWED_HANDLERS` (`env/src/ruleset.rs`) | `gen_sim_data.js` handler hashes |

A rule the generator does not know stops it, so a new regulation cannot drop a rule silently: map it in
`gen_ruleset.js` (`MAPPED`, then a field) and rerun.

## Present files

`regmd-singles.json` (`gen9championsbssregmd`) and `regmd-doubles.json` (`gen9championsvgc2026regmd`) describe
Regulation M-D. Both have 414 legal species (319 team species and 95 battle-only forms, 88 of them Megas), 525
moves, 178 items, 317 abilities, 18,865 learnable pairs and no overrides. They differ only in game type, bring (3 or
4) and Open Team Sheets. Their learnsets equal the observation's table (`obs/src/learnsets.rs`) for all 319 team
species.

Only the regulation the game currently plays has files here. The game retires a regulation when the next one
starts, so the files of an earlier regulation are not kept.

## How a new regulation is added

Showdown keeps the current regulation in mod `champions`. An earlier regulation is not always frozen there. Reg
M-B has its own mod (`championsregmb`), but Showdown's Reg M-C formats (`gen9championsbssregmc`,
`gen9championsvgc2026regmc`) run on mod `champions` with a ban list of M-D's 12 new items and Mega stones, so M-D's
balance changes reach them and all of M-D's new Pokémon are legal in them. Showdown's M-C therefore differs from the
M-C the game played. CG follows the game, where only the current regulation is played. The steps below run from the
repository root with `SHOWDOWN_DIR` set to the Showdown checkout:

1. Update the Showdown checkout to a commit that has the new formats and build it (`node build`). Find the format
   ids: `node -e "const {Dex}=require(process.env.SHOWDOWN_DIR+'/dist/sim');console.log(Dex.formats.all().filter(f=>/champions/.test(f.id)).map(f=>f.id+' '+f.mod).join('\n'))"`.
2. If the new regulation should be the base (recommended: the newest one), set `DEFAULT_FORMAT` in
   `tools/data/common.js` to its singles format id.
3. `node tools/data/gen_sim_data.js --format <new singles format>`: appends the new ids to `data/ids.json`,
   rewrites `engine/src/sim/data/generated.rs` (new rows at the end, the `*_BY_ID` sorted indexes the id
   lookups use, and `TABLES_HASH`) and `tools/rig/data/{plain,stage2,stage3}_moves.json`. It prints
   `handler changed: <table>/<id> <handler>` for every effect whose Showdown handler source differs from the
   record `data/handlers.json`: Showdown changed what that effect does while its name and table row may be
   the same, and the engine still plays the recorded code. Port each listed change to the engine (or check it
   does not matter), then rerun with `--handlers record` to record the new sources; until then the record is
   kept and every ruleset made against it lists the changes in `changed_handlers`.
4. `node tools/data/gen_data.js --format <new singles format>`: `data/species.json`, `moves.json`, `SOURCE.json`.
5. `node tools/data/gen_ruleset.js --format <new singles format>` and `--format <new doubles format>`, then
   rerun it for every older ruleset that is kept, so that its `overrides` are against the new base. Check each
   file's `overrides`, `structure_differences`, `changed_handlers` and `overrides_base.tables_match_committed`
   (true when the base tables equal the committed `generated.rs`). Every ruleset file carries `tables_hash`: after step 3 changed the tables, files
   made before it are refused (`tables_hash ..., the engine's tables are ...`) until regenerated. A
   `changed_handlers` entry that was reviewed against the engine and needs no code goes into
   `REVIEWED_HANDLERS` in `env/src/ruleset.rs`; otherwise the ruleset is refused naming it.
6. `python tools/obs/gen_learnsets.py [--mod <mod>]`: `obs/src/learnsets.rs` (it reads
   `data/mods/<mod>/learnsets.ts`, default `champions`).
7. `node tools/data/damage_fixture.js` when the plain move pool or the mod's damage changed.
8. `python tools/data/check_team.py <each team pool> --ruleset <name>`; the package's checker must agree
   (`CG_EXTRA_RULESETS=<folder of the new files> python python/tests/test_rulesets.py`).
9. Try it: `DoublesEnv(..., ruleset="path/to/<name>.json")`. To build the file into the wheel, add it to
   `EMBEDDED` in `env/src/ruleset.rs`; its name then works as `ruleset="<name>"`. Run the cargo tests and the rig. Play some
   singles games with `BatchEnv(...).unimplemented()` and doubles games with `DoublesEnv(...).counters()['problems']`:
   an effect the engine has no code for is listed there (the singles environment plays it as if absent and only
   counts it; the doubles environment stops that game). The defaults are `DEFAULT_SINGLES` and
   `DEFAULT_DOUBLES` in `env/src/ruleset.rs` (the only place the names are written; Python reads them as
   `cg.DEFAULT_SINGLES_RULESET` / `cg.DEFAULT_DOUBLES_RULESET`) and the packaged pools under
   `python/champions_gym/data/`. For a new regulation, point the defaults at its rulesets and check or replace the
   pools: `DoublesEnv` drops teams that
   fail its ruleset with one warning (`team_errors`), and an older regulation's teams can fail a newer one.

What changes in the repo: `data/ids.json` grows (appended lines only; a diff that changes an existing line is
wrong), new `data/rulesets/*.json`, `generated.rs` tables grow at the end (existing rows can change when the new
mod changes them; those changes are the old rulesets' overrides), `data/*.json` gain keys, `obs/src/learnsets.rs`
gains rows, the observation vocab sizes grow (embedding tables of trained models gain rows; old rows keep their
meaning).

## Worked example: a second regulation on one registry

The procedure was checked by running Reg M-B (`gen9championsbssregmb`, `gen9championsvgc2026regmb`, mod
`championsregmb`) through steps 3 to 5 in a scratch folder against a Reg M-C base. The numbers below are those of
that run and show what the registry and the override mechanism guarantee.

- **Handlers.** `changed_handlers` of `regmb-singles` against the M-C record is empty: M-B differs from M-C only in
  the PP values below. The same check of the plain `gen9` mod (`gen9ou`) against the record lists 32 handlers, among
  them Curse, Disable, Encore, No Retreat and Salt Cure, which the champions mod rewrites.
- **A subset regulation moves no id.** Against the M-C registry no id moved and nothing was appended (species 392,
  moves 516, items 167, abilities 319 rows including "none"). The 35 M-C-only species keep their rows, filled from
  the M-B mod.
- **A larger regulation appends.** With a registry seeded from M-B alone (357 species, 148 items) and M-C generated
  on top, no M-B id moved; 35 species were appended as 357..391 and 18 items as 149..166, sorted by id among
  themselves; no move or ability was appended.

`overrides` of `regmb-singles` against the M-C base (generating in either direction gives the same four):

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

The checker agreed with Showdown's validator team by team: on a 430-team M-C singles pool, `regmb-singles` rejected
381 teams and Showdown's `gen9championsbssregmb` rejected the same 381.

## Team pools under Reg M-D

The package ships one singles pool and one doubles pool.

The singles pool `python/champions_gym/data/teams.json` holds 2,204 teams in three groups, in this order:

| Group | Teams | Contents |
|---|---|---|
| undated | 780 | plain lists of six sets, from four sources (below) |
| `pcsa-ladder` | 1,398 | dated Reg M-D ladder opponents seen by the live-play client from 4 to 18 Dec 2026, with build alternatives, shares and recorded brings; checked by `tools/pools/check_export.py`, provenance in `data/pool-sources/` |
| `opgg` | 26 | dated Reg M-D replica teams published at op.gg, provenance in `data/pool-sources/` |

The undated teams come from four sources: the 430 Reg M-C ladder teams of `tools/rig/data/teams.json` (the rig's
pinned copy), in order; 11 teams adapted to singles from published M-D doubles team sheets (doubles-only moves
replaced), kept because they hold the pool's only builds of Camerupt, Grumpig or Virizion; one published rental team;
and 343 ladder opponent teams from games played under Reg M-C, whose members never seen in battle carry builds of
their species drawn in proportion to how often each was seen. Five of the ladder teams, whose sets were incoherent,
are left out. `data/pool-sources/undated-origins.json` gives the index range of each source. Natures and stat points that contradicted a set's moves are repaired in all of them
(`tools/pools/repair_spreads.py`; species, items, Abilities, moves and genders are unchanged), and members with fewer
than four moves, other than Ditto, are completed from real sets.

The doubles pool `python/champions_gym/data/teams_doubles.json` holds the 2,500 open team sheets described below.
The rig keeps its own 300 generated teams (`tools/rig/data/doubles/teams.json`) for engine checks.

`python tools/data/check_team.py` accepts every team of both singles files (2,204 and 430) under `regmd-singles`,
and every team of `tools/rig/data/doubles/teams.json` (300) and `python/champions_gym/data/teams_doubles.json`
(2,500) under `regmd-doubles`. The package's checker agrees team by team (`python/tests/test_rulesets.py`).
Showdown's validator (`gen9championsbssregmd`, commit `8a85dddf9`) accepts the 430 rig teams; the other singles
teams are checked by CG's two checkers only. The checkers also print set-coherence warnings (a nature, stat points
or item that contradict the set's moves); a warning does not reject a team.

One warning concerns the rules: in 25 singles teams a base Blastoise has Mega Launcher (17 teams) or a base
Charizard has Tough Claws (8 teams), the abilities of the Megas their stones give. Showdown's validator accepts
them only by rewriting the set to the base's first ability (Torrent, Blaze); CG and the rig's Showdown battles,
which do not run the validator, play the ability as written until Mega Evolution.

The rig keeps two files of generated coverage teams for what M-D added (`tools/rig/gen/doubles_teams.py --focus md`,
Showdown `8a85dddf9`; legal sets from the ruleset files, every team accepted by Showdown's validator and by both CG
checkers). They are random sets made to exercise the engine, not real teams, and are not in the package:

| File | Teams | Made with |
|---|---|---|
| `tools/rig/data/coverage_teams.json` | 430 | `--format gen9championsbssregmd --relevance none --teams 430 --seed 1 --focus md --out <file>` |
| `tools/rig/data/doubles/coverage_teams.json` | 300 | `--teams 300 --seed 1 --focus md --commander 45 --out <file>` |

Each team holds two of M-D's 26 new team species (the least used first), so each species is in 38 to 40 singles
teams and 23 or 24 doubles teams (Dondozo 39 and 45). A new species takes one of its new moves 80% of the time and
its new Mega stone half the time; any set takes one of the 8 new items with chance 0.12 (57 or 58 singles teams per
item, 38 to 41 doubles teams; stones: Heatranite 21/16, Latiasite 24/13, Latiosite 27/17, Tatsugirinite 69/41).
45 doubles teams are Commander teams, Dondozo with a Tatsugiri whose Ability is Commander (15 of each form). The
other four Pokémon are drawn as for the 300-team doubles pool (doubles-relevant moves and Abilities first) or, in
singles, at random from the legal species; stat points and natures come from the ladder sets. The sizes equal those
of the rig's team files (430 singles, 300 doubles). Greninja-Bond is legal in Showdown's M-D formats, so it needs no
override; its in-game fixed set is not known, so its sets are ordinary legal sets. Base Greninja's Battle
Bond, which Showdown also allows, is left out of these files.

The packaged doubles pool is 2,500 teams of 256 species, all from open team sheets of public Showdown M-D doubles
games (`gen9championsvgc2026regmd` and its Bo3 format). The first 452 hold one team per distinct six-species lineup
of the regulation's first two days of games, the sheet seen most often. The other 2,048 come from other games of the
same formats, read the same way: teams whose six sets (species, item, Ability, nature,
moves, stat points) are not already a team of the pool, picked one at a time for the most species, then the most
sets, not yet in it. Sheets show item, Ability, moves, nature and gender but no stat points;
`tools/pools/showdown_sheets.py` takes them from Smogon's Reg M-C doubles usage (the most common
spread with the sheet's nature, when it has a clear share) or else from a written rule over nature, moves, item and
base stats (its header). Sheets holding Pokémon, moves or items that are not in CG's tables are left out (for the
first 452, two lineups: Kyogre, Yveltal, Z-crystals, Safety Goggles and others).

## What reads a ruleset, and what does not

CG reads a ruleset when a team pool loads and when a battle starts, never per turn.

1. **Id lookup.** `SpeciesId::from_id` and the others binary-search a sorted index per table (`SPECIES_BY_ID`,
   ... in `generated.rs`), so rows appended at the end are found. Conditions and natures are generated sorted.
2. **Ruleset value.** `env/src/ruleset.rs` `Ruleset`: name, format, game type, active per side, team and bring
   sizes, max moves, level range, stat points (66 total, 32 per stat), Species, Item and Nickname Clause,
   duplicate moves, legal species / team species / moves / items / abilities as bitsets over table ids,
   learnsets, required items, overrides. `regmd-singles` and `regmd-doubles` are built in (`EMBEDDED`); any other
   ruleset loads from a JSON path. A ruleset the engine cannot play is refused with an error naming the field:
   an override other than move `pp` / `max_pp`, a `pp` override that changes Transform's min(pp, 5), an override
   whose `base` differs from the engine's table, `structure_differences`, ids beyond the tables, a level other
   than 50, Terastallization, not one Mega per side, the sleep/freeze/OHKO/evasion/endless clauses, rosters
   other than six.
3. **Team check.** `Ruleset::check_team` mirrors `tools/data/check_team.py` (same problem kinds; warnings do
   not reject). `TeamPool::read_under` reads each team's sets, then checks it; failing teams go to `errors`
   (the environment's `team_errors` / `strict_teams`), warned ones to `warnings`. Python:
   `check_teams(path, ruleset=...)` (default None: only read), `team_problems(path, ruleset)`; `python/tests/test_rulesets.py` compares
   both checkers team by team on the three pools, on broken teams and on extra ruleset files.
4. **Start.** Move `max_pp` overrides enter the State at the start (`State::start_under`,
   `State::start_doubles_under`, `build_mon_under`); `DoublesEnv` starts its battles under its pool's
   ruleset. Bring size and active count are checked against the engine (`Ruleset::require`: singles brings 3
   with one active, doubles 4 with two); a ruleset of the other game type is refused. The singles `BatchEnv`
   refuses a ruleset with overrides: its Battle (each seat's view) and the observation read PP from the tables.
5. **Environment arguments.** `BatchEnv(..., ruleset=...)` defaults to None: the pool is read without a ruleset
   check, so that synthetic pools and probe teams can be used; `ruleset="regmd-singles"` checks the pool. `DoublesEnv(...,
   ruleset="regmd-doubles")` checks by default. A built-in name or a file path; None only reads the teams.
   `RULESETS` lists the built-in names.
6. **Observation.** Vocabulary sizes and the coverage counters (`abilities.rs` `TRIGGERS`, the rig's coverage
   reply) follow the table lengths. `obs/src/learnsets.rs` stays one table for all rulesets; per-ruleset
   learnsets are in the ruleset files and the team check.
7. **Generated teams.** `players::gen::random_battle_in(rng, preview, &ruleset.allowed())` and
   `sim_play --ruleset <name or path>` draw only from a ruleset's legal sets; without a ruleset the draws
   cover all table rows.
8. **Formats in tools.** `sd_prob.js`, `sd_tables.js`, `doubles_pool.js` and `doubles_record.py` take
   `--format` (default: the current regulation's), `gen_learnsets.py` takes `--mod`.
   `tools/showdown-oracle/oracle.js` names the Reg M-D formats.

What a new regulation still needs by hand:

- When it becomes the base table, every field it changes becomes an override of the older rulesets. Only move
  `pp` / `max_pp` can be applied, so keeping an older regulation playable after another field changes (base
  power, a species' stats, an ability's text) needs an override layer or a second generated table set in the
  engine. Without one, CG refuses that older ruleset and names the field.
- New moves, abilities and items get table rows, but their effects are engine code: a row without an
  implementation makes battles inexact (`State::unimpl`). `DoublesEnv` stops such a game and counts it
  (`counters()['problems']`); the singles `BatchEnv` plays on and counts it (`unimplemented()`).
- A changed Showdown handler with an unchanged row is listed by the generators (`changed_handlers`) but the
  engine code must be changed by hand.
- Singles under a ruleset with overrides needs the Battle and the observation to read the ruleset's PP.
- Bring sizes and active counts other than 3/1 and 4/2, rosters other than six, other levels: engine work.
- Models: vocabulary sizes grow with appended ids (embedding tables gain rows; `neural.py` checks the sizes).
