# data/

The game data the engine tables, the observation vocabularies and the rulesets are generated from, and
the id registry that ties them together. Everything here is generated from Pokémon Showdown by the tools
under `tools/data`; `SOURCE.json` records the Showdown commit, mod and format.

## Ids are append-only

`ids.json` gives every species, move, item and ability CG knows a number. That number is the row in the
engine tables and the id in the observation vocabularies, learnset tables, team tensors and trained
models. A number, once given, always means the same Showdown id: it is never renumbered, reused or
removed. An id that stops being legal keeps its number and its table row; legality per regulation lives
in `rulesets/`. New ids are appended at the end of their table, sorted by id among the ids added in the
same run. Moves, items and abilities keep 0 for "none" (the id `""`); species have no "none" row.

## Files

| File | Contents | Written by |
|---|---|---|
| `ids.json` | the id registry: per table, Showdown id -> number | the generators below (they append, never edit) |
| `species.json`, `moves.json`, `natures.json`, `SOURCE.json` | species, PP and natures of every table row, and the Showdown source they were read from | `tools/data/gen_data.js` |
| `rulesets/<name>.json` | one regulation and game type: sizes, level, clauses, legal ids, learnsets, data overrides (`rulesets/README.md`) | `tools/data/gen_ruleset.js` |
| `handlers.json` | a hash of the Showdown handler source of each effect the engine's code follows (moves, items, abilities, conditions) | `tools/data/gen_sim_data.js` (when there is no record yet, or with `--handlers record`) |
| `pool-sources/pcsa-ladder-YYYY-MM-DD.md` | provenance of the dated `pcsa-ladder` teams in the shipped singles pool (`python/champions_gym/data/teams.json`): per battle tag, each member's build, what the battle confirmed, the source of every other part and how it was reviewed | the live-play client's export tool; copied here with battle ids replaced by neutral tags |
| `pool-sources/opgg-YYYY-MM-DD.md` | provenance of the pool's `opgg` teams: the source page, the conversion rules and the converter's notes | written by hand from the output of `tools/pools/opgg_scrape.py` and `tools/pools/opgg_convert.py` |

The provenance files are kept here, outside the Python package, so that the wheel does not carry them.

## Generators

The engine tables (`engine/src/sim/data/generated.rs`) come from `tools/data/gen_sim_data.js` and use the
same registry. Every generator takes `--format <Showdown format id>` (default `gen9championsbssregmd`; the
mod is the format's) and `--ids <path>` (default `data/ids.json`), and reads Showdown from
`$SHOWDOWN_DIR`.

A table holds every row of the format's mod that has no `isNonstandard` (plus Struggle and No Ability)
and every row already in the registry. Legal is narrower: it is what Showdown's team validator accepts
under the format. Under Reg M-D, 10 battle-only rows such as Cramorant-Gulping and Meloetta-Pirouette are
in the tables but are never legal, and No Ability is not legal.

## Checking teams

`python tools/data/check_team.py <teams.json> --ruleset regmd-singles` checks a team file against a
ruleset. It reads plain teams, dated teams and the request O format (a team `weight`, members with build
alternatives `{"species", "builds", "confirmed"}`, and `brings`; see `docs/guide.md`, "Weighted teams,
build alternatives and brings"). Each build is checked as a set, the `confirmed` parts are checked
against every build, and Item Clause is checked over the combinations of builds.

`env/tests/data/seen_teams_o.json` is a test fixture in that format: 151 ladder teams. It is not part of
the shipped pool.

## Line endings

The generators write LF. In a checkout made with `core.autocrlf` the JSON files have CRLF, so a
regenerated file can differ from the checked-out one in line endings only. Compare contents, not bytes.
