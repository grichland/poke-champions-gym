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
   rewrites `engine/src/sim/data/generated.rs` (new rows at the end) and `tools/rig/data/{plain,stage2,stage3}_moves.json`.
4. `node tools/data/gen_data.js --format <new singles format>`: `data/species.json`, `moves.json`, `SOURCE.json`.
5. `node tools/data/gen_ruleset.js --format <new singles format>` and `--format <new doubles format>`, then
   rerun it for every older ruleset kept (`--format gen9championsbssregmc`, `--format gen9championsvgc2026regmc`)
   so their `overrides` are against the new base. Check each file's `overrides`, `structure_differences` and
   `overrides_base.tables_match_committed` (true when the base tables equal the committed `generated.rs`).
6. `python tools/obs/gen_learnsets.py`: `obs/src/learnsets.rs` (it reads `data/mods/champions/learnsets.ts`).
7. `node tools/data/damage_fixture.js` when the plain move pool or the mod's damage changed.
8. `python tools/data/check_team.py <each team pool> --ruleset <name>`.
9. Engine side (another step, see the work list): cargo tests, observation vocab sizes, the rig.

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

Nothing in Rust or the Python gym reads these files yet. The engine has one global table set and no legal mask;
teams are accepted when their ids exist. Work list for wiring (found by reading, nothing edited):

1. **Id lookup.** `engine/src/sim/data/mod.rs` `find` binary-searches the tables, which assumes rows sorted by id.
   Appended rows break `SpeciesId::from_id` and the others (the test `lookups_both_ways` catches it). Generate a
   sorted index per table (`gen_sim_data.js`) or build a map once.
2. **Ruleset value.** A Rust `Ruleset` read from `data/rulesets/*.json` (or generated): legal bitsets over table
   ids, team and bring sizes, active per side, clauses, stat point limits, max moves, learnsets, overrides.
3. **Team loading.** `env/src/teams.rs` `mon_spec` / `read_team`: legality, learnsets, Species and Item Clause,
   duplicate moves, the ability being one of the species' abilities, stat points (it accepts 0..255 per stat
   today; the rule is at most 32 per stat and 66 in total), team size (6 is hard-coded, `Team = [MonSpec; 6]`).
   Python `check_teams` (`python/champions_gym/env.py`) should take the ruleset.
4. **Start.** `engine/src/sim/options.rs` `start` (bring `SINGLES_TEAM` = 3, `state.rs`) and
   `engine/src/sim/doubles.rs` `start_doubles` (`DOUBLES_TEAM` = 4): bring size and positions from the ruleset.
   PP overrides apply where PP enters the State: `options.rs` (`mv.data().max_pp` into `MoveSlot`) and
   `movefx.rs` (move slots built in battle). Other overridden fields are read from the static tables where used,
   so they need either one generated table set per mod selected per battle, or an override layer.
5. **Gym arguments.** `BatchEnv` (`python/champions_gym/env.py`, `bindings/src/lib.rs` `new`) and the doubles
   environment: a `ruleset` argument (default `regmc-singles` / `regmc-doubles`); the team pool checked against it.
6. **Observation.** `obs/src/vocab.rs` sizes follow the table lengths (they grow with appended ids);
   `contracts/MODEL.md`, `obs/README.md` and `obs/tests/groups.rs` hard-code 393/516/168/319. The learnset table
   `obs/src/learnsets.rs` (`tools/obs/gen_learnsets.py`, reads `data/mods/champions/learnsets.ts`) is one table for
   all rulesets; per-ruleset learnsets are in the ruleset files.
7. **Generated teams and pools.** `players/src/gen.rs` draws from all `SPECIES` (including the 10 never-legal
   rows); `bench/src/sim_play.rs` uses all moves and items. Pools: `python/champions_gym/data/teams.json`,
   `tools/rig/data/teams.json`, `tools/rig/data/doubles/teams.json` belong to one ruleset each.
8. **Hard-coded counts.** `engine/src/sim/abilities.rs` (`TRIGGERS: [AtomicU32; 320]`, `.min(319)`) and
   `rig/src/protocol.rs` (`i.min(319)`) hard-code the ability count.
9. **Hard-coded formats.** `tools/prob/sd_prob.js`, `tools/prob/sd_tables.js`, `tools/showdown-oracle/oracle.js`
   (singles and doubles; `make_teams.js` takes it from there), `tools/rig/doubles_record.py`,
   `tools/rig/gen/doubles_pool.js`, `tools/obs/gen_learnsets.py` (mod path), and the dumps under
   `docs/investigation/`. They should take `--format` like the generators here.
