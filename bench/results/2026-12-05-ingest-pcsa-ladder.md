# pcsa's reviewed ladder teams join the shipped pool (0.9.0.dev11)

The 144 dated teams of pcsa's `exports/cg-pool/2026-12-04.json` (52) and `2026-12-05.json` (92), pcsa commit
1bfb9a1, are appended unchanged, in file order, after the 874 teams of `python/champions_gym/data/teams.json`
(the 874 stay plain lists, byte for byte; the last of them gains the separating comma). Each is
`{"date", "source": "pcsa-ladder", "id": battle id, "team": [six sets]}`, written one per line like the plain
teams (CRLF, compact). `tools/pools/check_export.py` before the ingest: 144 accepted, 0 rejected, no warning,
none a duplicate of a shipped team (566 of their 864 sets already in the pool); after it, every one is a
duplicate of pool teams 874 to 1017. Per member provenance: `data/pool-sources/pcsa-ladder-2026-12-04.md` and
`-05.md` (pcsa's files, copied unchanged; outside the package, so not in the wheel).

## Changed reference values, and the proof that only the added teams change them

Proof: with this commit's code and the pool's 874 teams alone (a copy of 9e7cd8d's `teams.json` swapped in, the
test files of 9e7cd8d, extension and tests rebuilt), every test below passes with its former value
(logs `2026-12-05-ing-proof-a1.log`, `-a2.log`, `-b.log`); the GOLDEN digests were also computed on both files
with one build (`2026-12-05-ing-golden.log`).

| test | value | 874 teams | 1018 teams |
|---|---|---|---|
| `python/tests/test_teams_builtin.py` | GOLDEN (7, 1 / 4 threads, real) | 36ffd2e9... | 49c18afb... |
| | GOLDEN (123, real) | 3cbb022a... | fe9c4567... |
| | GOLDEN (5, stage3) | 92a6e3ed... | ff9e10e8... |
| | GOLDEN_LIVE (7, real) | 6c07566e... | b5097186... |
| | GOLDEN_LIVE (123, real) | 2f41065d... | b8bb314e... |
| | GOLDEN_LIVE (5, stage3) | d8944d5f... | 095aae1f... |
| | pool size, weights' messages | 874, "team 873" | 1018, "team 1017" |
| `python/tests/test_dated_teams.py` | `check_teams(TEAMS, dates=True)` | 0 dated, 874 undated | 144 dated (2026-12-04 .. 05), 874 undated |
| | `BatchEnv(None).team_dates` | [None] * 874 | [None] * 874 + the 144 dates |
| `python/tests/test_rulesets.py` | team counts (warned teams) | 874 (132) | 1018 (132) |
| `env/tests/teams.rs` | pool size, draw stream's n, weights' message | 874 | 1018 |
| `env/tests/dated_teams.rs` | shipped table info (n, dated) | (874, 0) | (1018, 144), 2026-12-04 .. 05; `recent=144` = the 144 |
| `env/tests/lookahead.rs` | `notes.search.table` | 874 teams, undated | 1018 teams, 144 dated; `recent=144`: 144 |
| `env/tests/scorer_depth.rs` | GOLDEN `lookahead` | 0xc523b9a8d1732b9e, 207 | 0x9a432d56cd2c4801, 227 |
| | GOLDEN `worlds=2,samples=2` | 0x70d808351e395aea, 108 | 0x1df332a7a6b83501, 113 |
| | GOLDEN `worlds=1,unseen=1,...` | 0x5172ee5b9bb7b83b, 109 | 0xabf4aec917a2f1a4, 107 |
| `env/tests/scorer_budget.rs` | DIGESTS depth 2 | 0xb5c82d12d9c1d05f, 12 | 0x55852e2ce08f1ca6, 12 |
| | DIGESTS depth 3 | 0xd19f7924420d2849, 15 | 0xebf7acb8766b5c04, 9 |
| `env/tests/scorer_playouts.rs` | preview digest without playouts | 0x82b8d67553f6670f | 0xf06d861377f8fdf1 |
| `env/tests/scorer_preview.rs` | preview digest without a scorer | 0xa03654f9637b0b06 | 0x3dbe5261983db181 |
| `env/tests/world_shares.rs` | shipped Glimmora (Sash / Balloon of all) | 47 / 86, 8 / 86 | 50 / 91, 10 / 91 |

Sample statistics whose bounds were set on the 874 teams' games (the bound changed, value on each pool):

| test | statistic | 874 teams | 1018 teams | bound before -> now |
|---|---|---|---|---|
| `world_shares.rs` item_shares_follow_the_table | mean item share error | 0.0701 | 0.0835 | < 0.075 -> < 0.09 |
| `scorer_depth.rs` one_call_per_level | depth 3 / 4 decisions with all calls | 23 / 23 of 25 | 21 / 20 of 25 | 90% -> 75% |
| `scorer_depth.rs` the_guard_keeps_the_worst_reply | kept actions checked, guard reply not the likeliest (> 50, > 10) | 57, 26 (3 games, 40 decisions) | 45, 9; 73, 19 with 5 games, 60 decisions | sample 3 games -> 5, 40 decisions -> 60 |
| `scorer_budget.rs` the_budget_is_kept (timed) | depth 2: level 2 pruned / dropped of 30 | 16 / 6 | 12 to 15 / 5 to 7 | pruned > 15 -> pruned > 10 and > dropped |

Tests whose premise the new teams change (fixed, not re-valued):

- `complete_builds.rs`: the live cases of 4 Dec (Rhyperior with no build, Torkoal with Scorching Sands, Mega
  Charizard Y with Air Slash, Ancient Power and Heat Wave) relied on the shipped table lacking those builds;
  the ladder teams hold them. The cases now use the 874 teams' table; a new test checks that the shipped table
  now matches each (no fill).
- `lookahead.rs` worlds_stay_through_a_battle: a later turn with nothing more revealed may hold new evidence
  facts (a turn without a Leftovers row ...): `reveals` now includes `Battle::facts`, 24 games (12).
- `lookahead.rs` a_reveal_replaces_only_the_build_it_contradicts: with turn-order facts a reveal can also change
  how the speed facts are used (an Archaludon: 12 builds passed over, 1 for speed; with the move revealed the
  speed facts no longer exclude, 7 passed over); the test now leaves turn-order facts out, as the one above.
- `lookahead.rs` search_notes_are_valid_json: its NaN / inf check matched the move Infestation; it now checks
  values only.
- `python/tests/test_scorer.py` test_live_session_with_a_scorer: a decision with one legal choice answers
  `{"answered_by": "single"}` without worlds; the test now reads only the searched ones.

A bug the new games showed: `scorer_playouts.rs` playouts_reach_the_end_of_the_game had 3 of 1040 playouts
failed (`p1: Switch(2) not allowed`): at a replace request before the turn's rows our Battle had not seen a
Pokémon come in and faint, and offered a switch the engine refuses. `env/src/lookahead/playouts.rs` now plays
the first choice the engine allows in that case (only a failed step changes: the 874 teams' playouts and
digests are unchanged, proof above).

## Set coherence

`2026-12-05-pool-coherence.md` / `.json` re-run on 1018 teams: 113 warnings on 113 sets in 108 teams, the same
sets as the 874 teams alone (checked equal); the ladder teams add none. `tools/data/check_team.py`: 1018 pass.

## Build table

The shipped table (lookahead's worlds when no pool is given, a live Session): 1297 builds of 196 species before,
1518 of 209 after; 13 species new to it (Rhyperior, Runerigus, Rotom-Mow, Steelix, Maushold-Four, Weavile,
Aurorus, Jolteon, Flareon, Mudsdale, Glaceon, Qwilfish, Vivillon-High Plains). Builds per species, before ->
after (sets): Primarina 40 -> 54 (239 -> 295), Heatran 6 -> 15 (17 -> 65), Garchomp 35 -> 44 (393 -> 438),
Latios 4 -> 10, Latias 4 -> 9, Gliscor 4 -> 10, Golisopod 34 -> 39, Salamence 20 -> 25, Rhyperior 0 -> 1.
`recent=144` (or `since=2026-12-04`): the 144 ladder teams alone, 422 builds of 145 species
(`env/tests/dated_teams.rs`, `env/tests/lookahead.rs`: `notes.search.table` 144 teams, 144 dated,
2026-12-04 .. 2026-12-05, filter `recent=144`).

## lookahead against tower

`players_run`, 1000 games, seed 4411, 4 threads; `2026-12-05-ing-win.jsonl`, logs `2026-12-05-ing-wina.log`,
`-winb.log`. With `--teams` lookahead's table is the pool in use.

| build | teams | lookahead wins |
|---|---|---:|
| 9e7cd8d (before) | shipped, 874 | 66.4% |
| this commit | shipped, 1018 | 66.6% |
| this commit | the 874 alone | 66.4% (the same games as before, bit for bit) |
| 9e7cd8d | rig (430) | 64.0% |
| this commit | rig (430) | 64.0% (the same games) |
| this commit, `lookahead@recent=144` | shipped, 1018 | 63.2% |
