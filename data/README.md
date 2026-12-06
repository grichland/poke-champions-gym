# data/

**Ids are append-only.** `ids.json` gives every species, move, item and ability CG knows a number (its row in the
engine tables, its id in the observation vocabularies, learnset tables, team tensors and trained models). A number,
once given, always means the same Showdown id: never renumbered, never reused, never removed. An id that stops
being legal keeps its number and its table row; legality per regulation lives in `rulesets/`. New ids are appended
at the end of their table (sorted by id among the ids added in the same run). Moves, items and abilities keep 0 for
"none" (`""`); species have no "none" row.

| File | What | Written by |
|---|---|---|
| `ids.json` | the id registry: per table, Showdown id -> number | the generators below (they append, never edit) |
| `species.json`, `moves.json`, `natures.json`, `SOURCE.json` | species, PP and natures of every table row | `tools/data/gen_data.js` |
| `rulesets/<name>.json` | one regulation and game type: sizes, level, clauses, legal ids, learnsets, data overrides | `tools/data/gen_ruleset.js` |
| `handlers.json` | hashes of each effect's Showdown handler sources that the engine's code follows (moves, items, abilities, conditions) | `tools/data/gen_sim_data.js` (first run, or `--handlers record`) |
| `pool-sources/pcsa-ladder-YYYY-MM-DD.md` | provenance of the dated pcsa-ladder teams in the shipped singles pool (`python/champions_gym/data/teams.json`): per battle id, each member's build, what the battle confirmed, the sources of the rest and its reviewer. Kept here, outside the package, so the wheel does not carry it | pcsa's `tools/builds_export.py` (copied unchanged from pcsa's `exports/cg-pool/` at pcsa commit 61dc7f7, whose exports are those of its commit 0dfcc8e, the 5 Dec evening sweep; bebd4a0's, the corrected export, until 0.9.0.dev13) |

The engine tables (`engine/src/sim/data/generated.rs`) come from `tools/data/gen_sim_data.js` and use the same
registry. Every generator takes `--format <Showdown format id>` (default `gen9championsbssregmd`; the mod is the
format's) and `--ids <path>` (default `data/ids.json`), and reads Showdown from `$SHOWDOWN_DIR`.

A table holds every row of the format's mod that has no `isNonstandard` (plus Struggle and No Ability) and every
row already in the registry. Legal is narrower: what Showdown's team validator accepts under the format (for
Reg M-D, 10 battle-only rows such as Cramorant-Gulping and Meloetta-Pirouette are in the tables but never legal,
and No Ability is not legal).

Checking teams against a ruleset: `python tools/data/check_team.py <teams.json> --ruleset regmd-singles`. It
reads plain and dated teams and pcsa's request O format (a team `weight`, members with build alternatives
`{"species", "builds", "confirmed"}`, `brings`; README "Weighted teams, build alternatives and brings"): each
build is checked as a set, the `confirmed` parts against every build, and Item Clause over the combinations of
builds. `env/tests/data/seen_teams_o.json` is pcsa's export of 5 Dec 2026 in that format (151 ladder teams; a
test fixture, not in the shipped pool).

Line endings: the committed `species.json`, `moves.json`, `natures.json` and `SOURCE.json` are stored with CRLF;
the generator writes LF. The content is otherwise identical.
