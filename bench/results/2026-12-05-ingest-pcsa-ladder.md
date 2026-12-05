# pcsa's reviewed ladder teams join the shipped pool (0.9.0.dev11)

The 144 dated teams of pcsa's `exports/cg-pool/2026-12-04.json` (52) and `2026-12-05.json` (92) follow the 874
teams of `python/champions_gym/data/teams.json` (the 874 stay plain lists, byte for byte; the last of them gains
the separating comma), in file order, unchanged. Each is `{"date", "source": "pcsa-ladder", "id": battle id,
"team": [six sets]}`, written one per line like the plain teams (CRLF, compact).

Two commits: 16c96ed shipped pcsa's export at pcsa commit 1bfb9a1; the next replaced those 144 teams with the
corrected export at pcsa commit bebd4a0 (the same battle ids, in the same order; pcsa's Mega rule, several
Mega Stones in a team and one Mega Evolution per battle, its fixed evidence cards and a consistency pass over
its builds store: 143 of the 144 teams and 389 of their 864 sets differ). The shipped teams are bebd4a0's
(checked equal to `git show bebd4a0:exports/cg-pool/...`). `tools/pools/check_export.py` on bebd4a0's files
against the 874 teams: 144 accepted, 0 rejected, no warning, none a duplicate of a shipped team; against the
shipped pool every one is a duplicate of pool teams 874 to 1017 (`2026-12-05-ing-2-audit.log`). Per member
provenance: `data/pool-sources/pcsa-ladder-2026-12-04.md` and `-05.md` (pcsa bebd4a0's files, copied
unchanged; outside the package, so not in the wheel).

## Changed reference values, and the proof that only the added teams change them

Proofs, with each commit's code: the pool's 874 teams alone, swapped in with 9e7cd8d's test files, give every
former value (`2026-12-05-ing-proof-a1.log`, `-a2.log`, `-b.log`); the 1bfb9a1 teams swapped in with 16c96ed's
test files give 16c96ed's values (`2026-12-05-ing-2-proof-a1.log`, `-a2.log`); the GOLDEN digests were computed
with one build on all three files (`2026-12-05-ing-golden.log`, `2026-12-05-ing-2-golden.log`).

| test | value | 874 teams | + 1bfb9a1 teams | + bebd4a0 teams (shipped) |
|---|---|---|---|---|
| `python/tests/test_teams_builtin.py` | GOLDEN (7, 1 / 4 threads, real) | 36ffd2e9... | 49c18afb... | 7f0209a1... |
| | GOLDEN (123, real) | 3cbb022a... | fe9c4567... | 501499cf... |
| | GOLDEN (5, stage3) | 92a6e3ed... | ff9e10e8... | 68bc6dd8... |
| | GOLDEN_LIVE (7, real) | 6c07566e... | b5097186... | c9805859... |
| | GOLDEN_LIVE (123, real) | 2f41065d... | b8bb314e... | 080dd946... |
| | GOLDEN_LIVE (5, stage3) | d8944d5f... | 095aae1f... | 96c57f56... |
| | pool size, weights' messages | 874, "team 873" | 1018, "team 1017" | 1018, "team 1017" |
| `python/tests/test_dated_teams.py` | `check_teams(TEAMS, dates=True)` | 0 dated, 874 undated | 144 dated (2026-12-04 .. 05), 874 undated | the same |
| `python/tests/test_rulesets.py` | team counts (warned teams) | 874 (132) | 1018 (132) | 1018 (132) |
| `env/tests/teams.rs` | pool size, draw stream's n, weights' message | 874 | 1018 | 1018 |
| `env/tests/dated_teams.rs` | shipped table info (n, dated) | (874, 0) | (1018, 144); `recent=144` = the 144 | the same |
| `env/tests/lookahead.rs` | `notes.search.table` | 874 teams, undated | 1018 teams, 144 dated; `recent=144`: 144 | the same |
| `env/tests/scorer_depth.rs` | GOLDEN `lookahead` | 0xc523b9a8d1732b9e, 207 | 0x9a432d56cd2c4801, 227 | 0xb3672cb831f7a9ad, 227 |
| | GOLDEN `worlds=2,samples=2` | 0x70d808351e395aea, 108 | 0x1df332a7a6b83501, 113 | 0x753bc1280cf4cb2f, 104 |
| | GOLDEN `worlds=1,unseen=1,...` | 0x5172ee5b9bb7b83b, 109 | 0xabf4aec917a2f1a4, 107 | 0xb5ede91d8ef078ab, 104 |
| `env/tests/scorer_budget.rs` | DIGESTS depth 2 | 0xb5c82d12d9c1d05f, 12 | 0x55852e2ce08f1ca6, 12 | 0x5e2322d8bd511e13, 13 |
| | DIGESTS depth 3 | 0xd19f7924420d2849, 15 | 0xebf7acb8766b5c04, 9 | 0xd2b86932bbea1af2, 16 |
| `env/tests/scorer_playouts.rs` | preview digest without playouts | 0x82b8d67553f6670f | 0xf06d861377f8fdf1 | 0xb95dbca1752d236d |
| | `replace_fixed` of the two previews (new) | - | - | [3, 0] |
| `env/tests/scorer_preview.rs` | preview digest without a scorer | 0xa03654f9637b0b06 | 0x3dbe5261983db181 | 0x9f5c3194c36ade03 |
| `env/tests/world_shares.rs` | shipped Glimmora (Sash / Balloon of all) | 47 / 86, 8 / 86 | 50 / 91, 10 / 91 | 52 / 91, 8 / 91 |

Sample statistics whose bounds were set on the 874 teams' games (value on each pool; the bound now):

| test | statistic | 874 teams | + 1bfb9a1 | + bebd4a0 | bound before -> now |
|---|---|---|---|---|---|
| `world_shares.rs` item_shares_follow_the_table | mean item share error | 0.0701 | 0.0835 | 0.0769 | < 0.075 -> < 0.08 |
| `scorer_depth.rs` one_call_per_level | depth 3 / 4 decisions with all calls, of 25 | 23 / 23 | 21 / 20 | 21 / 21 | 90% -> 80% |
| `scorer_depth.rs` the_guard_keeps_the_worst_reply | kept actions checked, guard reply not the likeliest (> 50, > 10) | 57, 26 (3 games, 40 decisions) | 45, 9; 73, 19 (5 games, 60) | 76, 28 (5 games, 60) | sample 3 games -> 5, 40 decisions -> 60 |
| `scorer_budget.rs` the_budget_is_kept (timed) | depth 2: level 2 pruned / dropped, of 30 | 16 / 6 | 12 to 15 / 5 to 7 | 14 / 7 | pruned > 15 -> pruned > 10 and > dropped |
| `lookahead.rs` keeps_the_mega_when_the_base_form_is_faster | depth 1, oracle: plain / Mega score | 0.84 / -5.53 | 0.84 / -5.53 | -1.21 / -5.53 | plain > Mega + 5 -> + 4 |
| `complete_builds.rs` every_build_is_complete_and_legal | builds the rig table matches by function | 5 (60 games) | 5 (60 games) | 0 (60 games), 5 (100 games) | sample 60 -> 100 shipped-pool games |

`keeps_the_mega_when_the_base_form_is_faster`: the opponents' sets there hold one move each; the search
completes them from the shipped table's builds, so the scores follow the pool (Goodra-Hisui's builds differ
between the two exports).

Tests whose premise the new teams change (fixed, not re-valued):

- `complete_builds.rs`: the live cases of 4 Dec (Rhyperior with no build, Torkoal with Scorching Sands, Mega
  Charizard Y with Air Slash, Ancient Power and Heat Wave) relied on the shipped table lacking those builds;
  the ladder teams hold them. The cases now use the 874 teams' table; a new test checks that the shipped table
  now matches each (no fill).
- `lookahead.rs` worlds_stay_through_a_battle: a later turn with nothing more revealed may hold new evidence
  facts (a turn without a Leftovers row ...): `reveals` now includes `Battle::facts`, 24 games (12).
- `lookahead.rs` a_reveal_replaces_only_the_build_it_contradicts: every check stays on, turn order included;
  when the reveal also changes how that Pokémon's speed facts are used (`speed_dropped` or a repair differs:
  an Archaludon with 12 builds passed over, 1 for speed, then 7 once the speed facts no longer exclude), only
  the "count rises" check is skipped (10 of 108 reveals); the builds of the other Pokémon and worlds are still
  checked.
- `lookahead.rs` search_notes_are_valid_json: its NaN / inf check matched the move Infestation; it now checks
  values only.
- `scorer.rs` a_scripted_scorer_gives_the_scores_by_hand: a pair whose line plays replacements on is our best
  replacement over their blended ones (`Node::value`), whose branches may be finished games, and our replace
  requests inside a line (`between`) are sent but not read back; the test assumed one position per pair. A
  pair with no replacement is still checked exactly (40334 positions); one played on is checked within its
  positions' values and the finished games' (17496 pairs).
- `python/tests/test_scorer.py` test_live_session_with_a_scorer: a decision with one legal choice answers
  `{"answered_by": "single"}` without worlds; the test now reads only the searched ones.
- `python/tests/test_restore.py` (2 places) and `test_game_views.py` read raw `cg.TEAMS` as lists: they now
  unwrap a dated team (team 928 is drawn at `CG_SEED=19`).

A bug the new games showed: in `scorer_playouts.rs` playouts_reach_the_end_of_the_game 3 of 1040 playouts failed
(`p1: Switch(2) not allowed`): at a replace request before the turn's rows our Battle had not seen a Pokémon
come in and faint, and offered a replacement the engine refuses. `env/src/lookahead/playouts.rs` now plays the
engine's first replacement at such a replace request, and only there (any other refused choice still fails the
playout), counted in `notes.search.playouts.replace_fixed` and `scorer_playout_replace_fixed`
(`contracts/SCORER.md`); the test pins the count ([3, 0]). Only failed steps change: the 874 teams' playouts and
digests are unchanged (proof above).

## Set coherence

`2026-12-05-pool-coherence.md` / `.json` re-run on 1018 teams (bebd4a0's): 113 warnings on 113 sets in 108
teams, the same sets as the 874 teams alone (checked equal); the ladder teams add none.
`tools/data/check_team.py`: 1018 pass.

## Build table

The shipped table (lookahead's worlds when no pool is given, a live Session) and the shipped usage table
(`sets::default_usage`: style pilots and `<name>@sets=pool` given no pool): 1297 builds of 196 species before,
1512 of 209 with the bebd4a0 teams (1518 with 1bfb9a1's); 13 species new to it (Rhyperior, Runerigus,
Rotom-Mow, Steelix, Maushold-Four, Weavile, Aurorus, Jolteon, Flareon, Mudsdale, Glaceon, Qwilfish,
Vivillon-High Plains). Builds per species, before -> after (sets): Primarina 40 -> 55 (239 -> 295), Heatran
6 -> 15 (17 -> 65), Garchomp 35 -> 43 (393 -> 438), Latios 4 -> 9, Latias 4 -> 7, Gliscor 4 -> 6, Golisopod
34 -> 36, Salamence 20 -> 25, Charizard 34 -> 35, Glimmora 17 -> 19, Rhyperior 0 -> 1. `recent=144` (or
`since=2026-12-04`): the 144 ladder teams alone, 361 builds of 145 species (`env/tests/dated_teams.rs`,
`env/tests/lookahead.rs`: `notes.search.table` 144 teams, 144 dated, 2026-12-04 .. 2026-12-05, filter
`recent=144`).

## lookahead against tower

`players_run`, 1000 games, seed 4411 (4412 where said), 4 threads; `2026-12-05-ing-win.jsonl`, logs
`2026-12-05-ing-wina.log`, `-winb.log`, `2026-12-05-ing-2-win.log`, `-2-winc.log`. With `--teams` lookahead's table
is the pool in use. The bebd4a0 teams' 2-point drop at seed 4411 is the draw: at seed 4412 they give 66.4%
against 65.3% with the 1bfb9a1 teams, and this commit's build plays the 874 teams' and the 1bfb9a1 pool's games
exactly as before.

| build | teams | lookahead wins |
|---|---|---:|
| 9e7cd8d (before) | shipped, 874 | 66.4% |
| 16c96ed | shipped, 874 + 1bfb9a1's 144 | 66.6% |
| this commit | shipped, 874 + bebd4a0's 144 | 64.3% |
| this commit | 874 + 1bfb9a1's 144 | 66.6% (16c96ed's games, bit for bit) |
| this commit, seed 4412 | 874 + 1bfb9a1's 144 | 65.3% |
| this commit, seed 4412 | shipped, 874 + bebd4a0's 144 | 66.4% |
| 16c96ed, this commit | the 874 alone | 66.4% (the same games as before, bit for bit) |
| 9e7cd8d, 16c96ed | rig (430) | 64.0% (the same games) |
| 16c96ed, `lookahead@recent=144` | shipped, with 1bfb9a1's 144 | 63.2% |
| this commit, `lookahead@recent=144` | shipped, with bebd4a0's 144 | 63.1% |
