# Champions Gym user guide

This is the reference manual of Champions Gym (CG) 1.0.0: a simulator of Pokémon Champions ranked
battles, singles and doubles, written in Rust, with a batched Python environment for reinforcement
learning and a live-play interface for both formats. The [README](../README.md) gives the overview
and the installation steps; this guide describes every part of the Python package `champions_gym`
and the command-line tools around it.

- **Singles:** Showdown's `[Gen 9 Champions] BSS Reg M-D`: bring 3 of 6, level 50, Mega Evolution,
  Item Clause.
- **Doubles:** Showdown's `[Gen 9 Champions] VGC 2026 Reg M-D`: bring 4 of 6, two Pokémon active per
  side.

Every random event goes through one outcome source, so a game is reproducible from a seed and can be
forked. In singles, a step can also list every possible outcome with its probability.

Licence: MIT ([LICENSE](../LICENSE)). Third-party notices:
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md). Changes by version:
[CHANGELOG.md](../CHANGELOG.md).

Conventions of this guide:

- File paths are relative to the repository root. Code examples assume `import champions_gym as cg`.
- Array shapes are written `[N, 14]`, with N the number of games in a batch.
- The contracts under `contracts/` are normative. This guide summarises them and refers to their
  sections.

Terms used throughout:

- **Seat:** one of the two players of a game, 0 or 1.
- **State:** the engine's complete battle state, hidden information included.
- **Battle:** what one seat knows of a game, built only from the battle-log events that seat is
  shown.
- **Set:** one Pokémon as brought: species, item, ability, nature, stat points (the `evs` field, at
  most 32 per stat) and moves. A **build** is a set taken as one candidate for an opposing Pokémon
  whose set is not known.
- **Three:** in singles, the three Pokémon a side brings from its six; the **lead** is the one sent
  out first.
- **World:** in the `lookahead` player, one guess of the opponent's three and of their builds.
- **Pool:** a teams file from which games draw their teams.
- **Controller:** in live play, the program that reads the game client and enters the orders. **The
  live-play client** is the separate program that plays ranked battles through a controller and a CG
  Session; the shipped pool's ladder teams come from its battles.

## Contents

- [Quick start](#quick-start)
- [What is in the box](#what-is-in-the-box)
- [Requirements](#requirements)
- [Build](#build)
- [Examples](#examples)
  - [Team preview](#team-preview)
  - [Replace order](#replace-order)
  - [Teams, weights and built-in actions](#teams-weights-and-built-in-actions)
- [Teams and pools](#teams-and-pools)
  - [Dated teams and builds](#dated-teams-and-builds)
  - [Weighted teams, build alternatives and brings](#weighted-teams-build-alternatives-and-brings)
- [Oracle observation and `opp_sets`](#oracle-observation-and-opp_sets)
- [Trees and lookahead](#trees-and-lookahead)
- [Built-in players](#built-in-players)
- [Doubles](#doubles)
- [Live play](#live-play)
- [Neural player](#neural-player)
- [Tuning lookahead with a scorer](#tuning-lookahead-with-a-scorer)
- [Contracts](#contracts)
- [Tests](#tests)
- [Speed](#speed)
- [Layout](#layout)

## Quick start

The prebuilt wheel runs on Windows x64 with CPython 3.12 (x64). Using it needs no Rust toolchain.

1. Download the wheel `champions_gym-1.3.0-cp312-cp312-win_amd64.whl` from the [releases
   page](https://github.com/grichland/poke-champions-gym/releases).
2. Install it into a new virtual environment (Git Bash shown; numpy is optional):

   ```
   python -m venv cg-venv
   cg-venv/Scripts/python.exe -m pip install champions_gym-1.3.0-cp312-cp312-win_amd64.whl
   ```

3. Play two built-in players against each other:

   ```python
   import champions_gym as cg

   r = cg.play_games("tower", "max_damage", 2000, seed=7)
   print("tower", r.wins[0], "max_damage", r.wins[1], "ties", r.ties, "truncated", r.truncated)
   ```

[Examples](#examples) shows how to step many games at once with your own actions.
[Doubles](#doubles) has the doubles example. To build the package from source instead, see
[Requirements](#requirements) and [Build](#build).

## What is in the box

- **Engine** (`engine/`): the full rules of both formats for every legal Pokémon, move, item and
  ability (Reg M-D: 414 species, 525 moves, 178 items, 317 abilities, 88 Megas). The battle state is
  one plain value of about 3.3 KB that can be copied to fork a game.
- **Battle** (`battle/`): what one player knows, built only from battle-log events
  (`contracts/LIVE.md`): its own team in full, and of the opponent only what has been shown. Players
  and the observation read a Battle, never the engine's state.
- **Built-in players** (`players/`): all eighteen (`cg.BUILTIN_PLAYERS`) are usable as opponents by
  name (see [Built-in players](#built-in-players)):
  - `random`, `max_damage` and `tower`;
  - seven scripted heuristic players: `best_matchup_max_damage`, `disciplined`, `endgame`,
    `pilot_encore`, `pilot_weather`, `pilot_hazard`, `pilot_priority`;
  - `lookahead` (`env/src/lookahead.rs`), which searches turns ahead on the engine (two by default,
    in at least five guesses of the opponent's three and builds);
  - seven style pilots (`env/src/style/`): `pilot_stall`, `pilot_pivot`, `pilot_sweeper`,
    `pilot_substitute`, `pilot_status`, `pilot_screens`, `pilot_trickroom`.
- **Batched environment** (`env/`, `bindings/`, `python/champions_gym`): N games stepped together
  with strict turn-taking (each call asks one seat of each game for one decision), legal-action
  masks, results, snapshot and fork, outcome enumeration, and optional worker threads (the same
  games for any thread count).
- **Observation and labels** (`obs/`, `contracts/MODEL.md`, contract 0.7). Per decision:
  - Pokémon rows `[6, 312]` (our three, their three) and ids `[6, 8]`;
  - a field vector `[86]` and the last turn `[45]`;
  - the mask over the 14 shared actions;
  - the opponent's action prior and preview.

  Training labels (the opponent's action, the true hidden sets) are never inputs. Unknown values are
  -1; the oracle (or the caller's `opp_sets`) fills them.
- **Doubles** (`cg.DoublesEnv`, `cg.DoublesSession`): Regulation M-D doubles with its own batched
  environment, observations, built-in players and live session (`contracts/LIVE-DOUBLES.md`); see
  [Doubles](#doubles).

The game data is generated from Pokémon Showdown's `champions` mod at commit `8a85dddf9`
(`data/SOURCE.json`). Showdown is used only as a test reference by the development tools under
`tools/`; nothing in the engine or the package needs it.

## Requirements

These are needed only to build from source.

- Windows x64, the only platform that is built and tested.
- Rust stable for `x86_64-pc-windows-gnu`, installed with rustup (`~/.cargo`, `~/.rustup`).
- [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) (ucrt, x86_64) as the C toolchain and linker.
  `tools/build/env.sh` finds it from `LLVM_MINGW`, else from `tools/build/local.env` (untracked; a
  line `LLVM_MINGW=/c/path/to/llvm-mingw`), else from `x86_64-w64-mingw32-clang` on `PATH`.
- Python 3.12 (x64). numpy is optional.
- Git Bash for the build scripts.
- The crates in `Cargo.lock` (pyo3 and its dependencies) in the cargo cache. The commands below use
  `--offline`; on a machine whose cache is empty, run `cargo fetch` once with network access.

## Build

From the repository root, in Git Bash:

```
source tools/build/env.sh
cargo build --offline --release --workspace
bash tools/build/python-ext.sh
"/c/Program Files/Python312/python.exe" tools/build/wheel.py
```

`python-ext.sh` builds the extension for one Python and copies it into `python/champions_gym/`. It
takes the Python given as its argument, else `$PYO3_PYTHON`, else `C:\Program
Files\Python312\python.exe`. When `PYO3_PYTHON` is not set, `source tools/build/env.sh` sets it: to
the per-user Python 3.12 (`%LOCALAPPDATA%\Programs\Python\Python312\python.exe`) if there is one,
else to `C:\Program Files\Python312\python.exe`. The extension is built for that Python's version.
`wheel.py` writes `dist/champions_gym-1.3.0-cp312-cp312-win_amd64.whl`. Install it into a virtual
environment:

```
"/c/Program Files/Python312/python.exe" -m venv cg-venv
cg-venv/Scripts/python.exe -m pip install --no-index --no-deps dist/champions_gym-1.3.0-cp312-cp312-win_amd64.whl
```

Without installing, `PYTHONPATH=python` also works from the repository root.

`champions_gym.__version__` identifies the build; `CHANGELOG.md` lists what each version changed.

## Examples

Random legal actions in 64 games at once:

```python
import random
import champions_gym as cg

env = cg.BatchEnv(cg.TEAMS, 64, seed=1)  # 64 games, teams drawn from the shipped pool
rng = random.Random(1)
wins = [0, 0]
while env.games_done < 500:
    masks = env.masks()  # [64, 14]: legal actions of each game's pending decision
    env.act([rng.choice([a for a in range(cg.N_ACTIONS) if masks[g, a]]) for g in range(env.games)])
    r = env.results()  # games that ended during this act; they restart with new teams
    for g in range(env.games):
        if r.done[g] and r.winner[g] >= 0:
            wins[r.winner[g]] += 1
print(env.games_done, "games,", env.decisions, "decisions, wins by seat", wins)
```

The built-in players against each other:

```python
import champions_gym as cg

r = cg.play_games("tower", "max_damage", 2000, seed=7)
print("tower", r.wins[0], "max_damage", r.wins[1], "ties", r.ties, "truncated", r.truncated)
```

A learner against a built-in player, with one team drawn 60% of the time for the learner's seat:

```python
import champions_gym as cg

n, errors = cg.check_teams(cg.TEAMS)  # (3356, []): teams accepted, (file index, reason) for each other
w = [1.0] * n
w[0] = 1.5 * (n - 1)  # team 0 carries 60% of the weight
env = cg.BatchEnv(cg.TEAMS, 256, seed=1, team_weights=(w, [1.0] * n), agent_seat=[g % 2 for g in range(256)])
while env.games_done < 200:
    learner = env.builtin_actions("max_damage")  # stands in for the learner's actions
    env.act(learner, opponent="tower")  # games waiting on the other seat take tower's action
print(env.games_done, "games")
```

### Team preview

Team preview is not a decision of the model. Each seat's picker answers it inside the constructor
and every `act`, so `observe_tensors`, `masks` and `act` only see turn (kind 1) and replace (kind 2)
decisions. The picker can be:

- `BatchEnv(..., picker=None)` (the default): three at random, seeded from the env seed, the game
  and the episode (the same for any `threads`);
- `picker="tower"` (any built-in name, or a `BuiltinPlayer`): that player's `teampreview`, in Rust;
- a callable `picker(battle) -> [lead, b, c]` (roster indices, the `Player.teampreview` signature,
  so a Player or its bound method works), called from Python with the seat's Battle at preview;
- a pair `(seat 0's, seat 1's)`, which mixes them.

A callable that raises (or gives picks that are not three different indices 0..5) inside `act` lets
the error propagate once the act's steps are done. The picks it made before are kept, and the games
still at preview are asked again at the start of the next `act`, `observe`, `observe_tensors`,
`masks`, `pending`, `legal_actions` or `builtin_actions*`. So after catching the error the
environment goes on as before. In the constructor the error propagates and no environment is made:

```python
import champions_gym as cg

def last_three(battle):  # the seat's Battle at preview -> three roster indices, lead first
    assert battle.kind == cg.KIND_PREVIEW and len(battle.opponent_preview) == 6
    return [5, 4, 3]

env = cg.BatchEnv(cg.TEAMS, 8, seed=1, picker=(last_three, "tower"))
print(env.picker[1], set(env.pending()[1].tolist()))  # tower {1}: every game waits at a turn
```

### Replace order

By default (`replace_before_rows=False`) each step's rows reach the seats' Battles at once, so a
replace decision sees the turn that led to it. `BatchEnv(..., replace_before_rows=True)` is the live
order. At a replace request the seat's Battle does not yet hold the rows of that turn, as in the
game client, whose battle log can be read on turn screens only. Its rows are applied before its next
turn request (`contracts/MODEL.md` section 1). `players_run` plays in the live order unless given
`--replace-after-rows`.

### Teams, weights and built-in actions

Teams that cannot be read are dropped with one warning and listed in `env.team_errors`
(`strict_teams=True` raises instead). `BatchEnv(..., recent=500)` keeps only the 500 most recent
teams by date, and `since="2026-12-01"` those dated on or after that day ([Dated teams and
builds](#dated-teams-and-builds)).

`team_weights` has one weight per team in the file, for both seats, or two sequences: the learner's
seat (`agent_seat`, per game) and the other. Each `act` still asks one seat per game. With
`opponent`, the games waiting on the learner's seat take its action and the others the built-in
player's, so the learner only needs the rows where `seat == agent_seat`.

- `env.builtin_actions(name)` gives a built-in player's action for every game's pending decision
  (computed in Rust on the worker threads), the same as `cg.BuiltinPlayer` asked game by game.
- `env.builtin_actions(name, games=rows)` computes only the listed games (about `len(rows)/N` of the
  cost, balanced by game over the workers) with the same answers as the full call. It writes only
  those entries of `out` (-1 at the others without `out`).
- `env.builtin_actions_multi(names, player)` gives game g the action of `names[player[g]]` (-1 skips
  it) in one pass, as one `games=` call per name would.

Built-in players keep nothing between decisions, so a game left out of a call is as if that call had
not happened. `act(..., opponent=)` computes only the games waiting on the opponent seat.

## Teams and pools

A team pool is a teams file (teams.json). The shipped singles pool is `cg.TEAMS`. These sections
describe the file format, the date filters, draw weights, build alternatives and recorded brings.

### Dated teams and builds

A teams file (teams.json) is a list of teams. A team is a list of six sets, or an object holding
them under `team` with where it came from:

```json
[
 [{"species": "Garchomp", ...}, ... six sets],
 {"date": "2026-12-05", "source": "pcsa-ladder", "id": "team-slug", "team": [... six sets]}
]
```

`date` is an ISO date (`2026-12-05`) or date-time (`2026-12-05T01:34:08`, a space for the `T`,
seconds, fractions and a zone allowed; compared as written, the day first); `source` and `id` are
free text. `added` (optional, an ISO date) is the day the team joined CG's pool, which `date` (when
it was played or posted) is not; readers ignore it. A team written as a plain list is undated and
counts as the oldest. Every reader of a pool takes both (`BatchEnv`, `DoublesEnv`, `check_teams`,
`team_problems`, the rulesets, `players_run --teams`, a `builds=` file that is a list of teams). A
bad date makes that team not accepted, with the reason. A tool reading the file itself takes a
team's sets as `t["team"] if isinstance(t, dict) else t`.

The shipped pool has 3,356 teams:

- **780 plain lists, undated.** Reg M-C ladder teams (games of 8 Nov to 1 Dec 2026, not dated one by
  one), then 11 teams adapted from doubles team sheets, kept because they hold the pool's only builds
  of Camerupt, Grumpig or Virizion.
- **2,550 dated objects, `source` `pcsa-ladder`.** Reg M-D ladder teams that the live-play client
  met from 4 to 29 Dec 2026, taken from that client's O-format export. `id` is the team's six species ids in alphabetical order,
  joined by hyphens. Each member carries its build alternatives with shares and `confirmed` parts, and
  each team the battles it was seen in (`brings`, each battle named by a neutral tag such as `b0007`). The same six met again is one team. Every one carries `added`.
- **26 dated objects, `source` `opgg`, `"weight": 3`.** The op.gg "replica teams" (singles) posted
  from 2 to 7 Dec 2026 with complete sets. `date` is the day posted; `id` is `opgg-` and op.gg's
  team code. A Mega form posted as such is its base species holding its stone, with the ability the
  pool gives that species most often. The gender is M where the species may be either.

Draw weights follow the order op.gg 3, every other team 1. In `lookahead`'s build table the order is
live sighting 5, op.gg team 3, ladder team 1, plain team 0.1: the op.gg teams have weight 3,
`seenweight` (default 5) counts each live sighting of a `pcsa-ladder` team on top of its own count,
and a plain team counts 0.1 because the pool also holds teams met in play ([Weighted teams, build alternatives and
brings](#weighted-teams-build-alternatives-and-brings)). Provenance of every dated team (per member,
what the battle confirmed and where the rest came from; the op.gg scraper and converter) is in
`data/pool-sources/`, kept out of the wheel.

A builds file (`lookahead@builds=FILE`) of species may date each set's sightings:

```json
{"Glimmora": [
  {"item": "Focus Sash", ..., "dates": ["2026-12-03", "2026-12-04T20:11:05"]},
  {"item": "Glimmoranite", ..., "count": 10, "dates": ["2026-12-05"]},
  {"item": "Air Balloon", ..., "count": 6, "first": "2026-11-01", "last": "2026-11-30"},
  {"item": "Focus Sash", ..., "count": 47}
]}
```

`dates` has one date per sighting; `count` then defaults to their number, and a `count` given is
spread over them (above, one sighting worth 10). `first` and `last` with `count`: that many
sightings spread evenly over the days from first to last. A set with neither has `count` undated
sightings (default 1).

`recent=N` keeps the N most recent teams (by date, the latest first; ties in file order; undated
last) or, in a builds file of species, the N most recent sightings over the whole file, a set's
count in proportion to its sightings kept (at least 1 when one is). `since="YYYY-MM-DD"` keeps the
teams or sightings dated on or after that day (undated ones are left out); both: `since`, then the N
most recent of those. They are arguments of `BatchEnv`, `DoublesEnv`, `play_games`,
`neural.evaluate` and `check_teams`, and lookahead options (`lookahead@recent=500`, with `builds=`
too):

```python
import champions_gym as cg

n, errors, dates = cg.check_teams("my_teams.json", dates=True)
# dates: {"dated": 812, "undated": 874, "first": "2026-12-02", "last": "2026-12-05T01:34:08", "filtered": 0}
env = cg.BatchEnv("my_teams.json", 256, seed=1, recent=500)  # the 500 most recent teams
print(env.team_count, env.team_filtered, env.team_dates[:3])
```

Pool indices number the teams kept (`team_file_index` gives each one's index in the file) and
`team_weights` stay one per team in the file. A filter that leaves fewer than two teams is refused.
Without `recent` and `since` every pool and file is read whole.

To check a dated file before it joins the pool (for example a dated export of the live-play client),
run `PYTHONPATH=python python tools/pools/check_export.py FILE... [--json summary.json]`. It reads
each file (plain or dated teams), changes nothing, and reports:

- the teams accepted and rejected with their reasons (`check_teams(ruleset="regmd-singles",
  dates=True)` and the errors of `team_problems`);
- the warnings by kind with team and set, the set coherence warnings of `env/src/coherence.rs` among
  them;
- the duplicates of the shipped pool: a team with the same six sets in any order, and the sets
  already in it, compared by species, item, ability, nature, stat points and moves in any order;
- the teams repeated across the files;
- the date range and the sources.

The exit status is 1 when a team is rejected.

### Weighted teams, build alternatives and brings

A team object may carry three more fields. A file without them reads, draws and plays as plain teams
do.

```json
{"date": "2026-12-04", "source": "pcsa-ladder", "id": "bellibolt-gyarados-...", "weight": 3,
 "brings": [{"battle": "b0001", "brought": [0, 5, 3], "lead": 0}],
 "team": [
  {"species": "Ninetales-Alola",
   "builds": [{"species": "Ninetales-Alola", "item": "Light Clay", ..., "share": 0.6},
              {"species": "Ninetales-Alola", "item": "Light Clay", ..., "share": 0.4}],
   "confirmed": {"moves": ["Aurora Veil", "Ice Beam"], "item": null, "ability": "Snow Warning"}},
  {"species": "Rhyperior", "item": "Assault Vest", ...},
  ... six members
 ]}
```

- `weight`: a number >= 0 (default 1). Without `team_weights` every reader that draws teams
  (`BatchEnv`, `DoublesEnv`, `play_games`, `neural.evaluate`) draws in proportion to it over the
  teams `recent`/`since` keep (filters first). `team_weights` replaces the file's weights (no
  product). Weight 0: kept in the pool, never drawn. When the weights kept are all equal the draw is
  uniform, the same stream as a file without them. Weights kept that sum to 0, or leave one team
  only, are refused with a message. `team_file_weights` gives them. A weight is set when a team
  joins the shipped pool; the live-play client's exports carry none.
- A member is a plain set or `{"species", "builds": [...], "confirmed": {...}}`. Each build is a
  full set with a `share` (>= 0; default 1; normalised per member; 0 kept, never drawn); a build
  without `species` takes the member's, one of another species is an error. `confirmed` (`moves`,
  `item`, `ability`; null or absent parts ignored) must be held by every build: otherwise the team
  is not accepted. Each game draws one build per member jointly: every combination whose held items
  are distinct (no item never clashes) is weighted by the product of its shares; up to 16384 such
  combinations are listed when the team is read and a game takes one by a single uniform, past that
  the six are redrawn by share until the items are distinct (the same distribution). A team with no
  such combination is not accepted. The draws come from the game's episode seed after the two teams
  (a team of one combination draws nothing): the same for any thread count. The pool's team
  (`TeamPool.teams`, what a built-in player's pool table reads) holds the most probable combination.
- `brings`: the battles the team was seen in: `battle` (an id), `brought` (slots 0..5 in member
  order, at most three; fewer when not all were seen) and `lead` (a slot among them, or null).

Reporting: `env.team_builds()` (int8 [games, 2, 6]: per seat the index into each member's `builds`
drawn, -1 a plain set), `env.team_ids_str()` (per game the two teams' `id`, None without one),
`env.team_id_list` (per pool index) and `env.ended_teams()` (the teams of the games that ended in
the last `act`, as played: a game restarts with new teams at once). `play_games`' `GameRecord` has
`team_ids`, `team_names`, `team_builds`; `neural.evaluate(record=True)` returns `teams` (one entry
per counted game) and its `log_dir` lines carry `team_names` and `team_builds`. `labels()` does not
carry them (its layout, contracts/MODEL.md, is unchanged): a decision's teams are those of
`team_ids()`/`team_builds()` when it was asked, or of `ended_teams()` for the decisions of a game
that ended in that `act`.

`picker="observed"`: the seat brings its team as the real player did: one recorded battle drawn
uniformly (a three and its lead come as often as they were seen); that battle's three, when seen
short, is completed from the fallback's picks in their order, and when that battle's lead is null
(not known) the lead is the fallback's first pick among the three (never another battle's lead). A
team without `brings` takes the fallback's picks exactly. The fallback is seeded random picks, or a
built-in player's with `"observed:NAME"` (`picker=("observed:tower", "random")`). `play_games(...,
picker=...)` takes it too.

A built-in player used as a preview picker (`picker="NAME"`, or the fallback of `"observed:NAME"`)
reads the environment's pool with its dates and alternatives, as any built-in player reading the
pool does, not the bare sets. So a `lookahead@recent=N` or `@since=` picker on a dated pool builds
its table from the teams those keep.

A member lists at most 127 builds (its drawn index is an int8); more is an error.

`check_teams(path, details=True)` adds `{"weighted", "alternatives", "brings"}`; `team_problems` and
`tools/data/check_team.py` check each build as a set ("SPECIES build K: ..."), its species (`build
species`), the `confirmed` parts (`confirmed`, an error) and Item Clause over the combinations;
`tools/pools/check_export.py` reports them with the counts.

lookahead's table and `seenweight`: drawn from the pool in use (or the shipped pool), a team counts
by its `weight` (default 1): a plain member's set that many times, a member with builds each build
at its share times that. A weight-3 team's sets count 3 times; weight 0 leaves only its sightings. A
team whose `source` is `pcsa-ladder` adds, per battle in its `brings`, `seenweight` (default 5)
times each brought member's build shares (a plain set: W x 1). Members never brought add nothing,
and a ladder team without `brings` counts by its weight alone. When a weight is not whole the counts
are the weights x 1000. With `builds=` the file is the table and `seenweight` is ignored (a builds
file that is a list of O-format teams counts each once, builds at their shares, its brings ignored).
Notes `table` carry `seenweight` (null with `builds=`) and `seen` (brought members counted).

## Oracle observation and `opp_sets`

The observation has two fills of one layout (`contracts/MODEL.md` sections 2 and 10). The player's
view knows only what was shown: every float that is unknown, or worked out from something unknown,
is -1 (the opponent's stats, so every damage value, KO flag, incoming hit, speed relation and
turn-order flag; their moves' real type and priority until their ability is shown; chance to hit and
effectiveness until the abilities and items they read are shown; their grounded flag until their
item and ability are; in the field, the opposing trap, their Mega left and the turns left of
weather, terrain and screens while the item or ability they read is not shown), unknown ids are 0,
and a brought opponent not yet seen is an empty row (all 0). `cg.FEATURES[id].missing` says which
features can be -1.

For training (a critic, a teacher, stage 2 of a two-stage model): `env.observe_tensors(oracle=mask)`
(`mask` True, bool[N] for each game's pending seat, or bool[N, 2] by seat), `Game.tensors(seat,
oracle=True)` and `cg.game_tensors(games, seats, oracle=True or bool[N])` observe the chosen seats
with the opponent's three brought sets as the truth: their rows 3..5 (their active, then the seen
ones, then the unseen ones, each in preview order) hold the set's moves (revealed ones in their
slots, the rest in the empty slots, as `opp_true_moves`), item, ability and stats from the nature
and stat points; every -1 is filled; damage, speed and turn order use the true stats; `opp_prior` is
exact. What the Battle has shown always wins (a used-up or knocked-off item, Trace, a Mega form's
ability). HP (a whole percent), status, boosts, volatiles, the field (but for its -1 columns), the
last turn and `mask` stay the Battle's. Nothing is kept: later observations, built-in players, Game
views and restore are untouched. A Game from `game_from_battle` does not know the opposing team and
raises CGError.

`opp_sets=` gives the same fill from the caller's sets instead of the game's truth (stage 1's
prediction, or a heuristic's guess: stage 2 takes a build from any source, contracts/MODEL.md
section 10, and scores with two heads of 14, ours and the opponent's predicted action):
`cg.OppSets(slot, moves, item, ability, nature, points)` arrays indexed by their token row (index 0
= row 3), with a leading N in a batch (`cg.new_opp_sets(N)` makes empty ones, slot -1 = the player's
view; `cg.NATURES` gives the nature order). Revealed facts always win; an illegal value, or one that
contradicts what was shown, falls back (revealed moves only, the item shown or none, the ability
shown or the species' first, neutral nature, no points) and is counted in
`env.last_opp_sets_fallbacks` (int32[N]); the exact rules, with the Illusion, calling-move and
moved-item exceptions, are in `contracts/MODEL.md` section 10. The labels' `opp_true_*` have the
same form, and fed back they give exactly the oracle arrays, except `opp_prior` (with `oracle=True`
it is the engine's options; with `opp_sets` it is worked out from the Battle and the sets, and never
rules out a choice the game allows):

```python
import champions_gym as cg

ahead, env = (cg.BatchEnv(cg.TEAMS, 16, seed=3) for _ in range(2))  # twins: same seed, same actions
fed = same = fallbacks = 0
for _ in range(50):
    seats = env.pending()[0].tolist()
    oracle = env.observe_tensors(oracle=True).rows.copy()
    acts = ahead.builtin_actions("tower")
    ahead.act(acts)  # one step ahead: its labels are the truth of env's pending decisions
    lab = ahead.labels()
    t = env.observe_tensors(opp_sets=lab.opp_sets(seats))  # games without a label get the player's view
    for g in range(16):
        if lab.valid[g, seats[g]] and not lab.refused[g, seats[g]]:
            fed += 1
            same += bool((t.rows[g] == oracle[g]).all())
    fallbacks += int(env.last_opp_sets_fallbacks.sum())
    env.act(acts)
print(fed, "decisions fed their true sets,", same, "equal to the oracle,", fallbacks, "fallbacks")
```

Cost of the oracle (0.7 layout, one thread, `obs_speed`): about 2.8 µs per Battle for the player's
fill and 9.2 µs with the truth.

## Trees and lookahead

`env.snapshot(g)` and `env.fork(g, seed)` copy one game into a `cg.Game`: both seats choose together
(`Game.step(a0, a1)`, None for a seat with no decision, `Game.masks()` the State's legal actions),
`Game.outcomes(a0, a1)` enumerates every outcome of a step with its probability and forced path
(`Game.step_forced`), and `Game.sample(a0, a1, n, seed)` draws `n` outcomes with the engine's
probabilities when enumeration is too large (weight 1/n per draw, equal States merged).
`Game.readout()` gives the State's HP fractions, faints, statuses and active slots of both sides.

With `views=True` the Game also carries each seat's Battle: `Game.battle(seat)` and
`Game.tensors(seat)` are what `BatchEnv` would show that seat had it played the same actions with
the same random outcomes (the env's `replace_before_rows` order included; on a fresh fork exactly
`observe_tensors` for the pending seat). A seat with no open request (not deciding, locked, already
answered, the game over) shows its Battle as it last saw it with `kind == cg.KIND_NONE`, decision -1
and an empty mask. Forks, steps and outcome children keep the views at no cost; the rows are emitted
the first time a view is read. `cg.game_tensors(games, seats, out=None, threads=1)` writes many
Games' observations into one [N, ...] batch. Views cost a copy of both Battles (a few microseconds)
at `env.fork`, so they are asked for.

`env.restore(slot, game, seed)` puts a copy of `env.snapshot(g, views=True)` (not stepped since; it
can be restored again, into any number of slots) back into the batch as an ordinary game, waiting on
its pending turn or replace decision, its luck from then on drawn from `seed` alone (as
`game.fork(seed)`), so the same snapshot and seed give the same game in any slot for any `threads`.
Both Battles, decision ids, the label records, `team_ids` and `agent_seat` come with it; no preview
is asked and no start reported; its turn count and step cap count from the original game's first
turn, and `results()` reports it once, under the slot's episode number, before the slot restarts as
usual. It goes only into a slot whose game has not started (just ended, as `results()` shows, or a
new environment), from an environment with the same rule, team mode, `replace_before_rows` and
teams; anything else raises CGError. About 2 microseconds (10 from another environment, whose teams
are compared); the snapshot with views costs about 1.5 more for it.

```python
import champions_gym as cg

env = cg.BatchEnv(cg.TEAMS, 64, seed=1)
saved = []
while env.games_done < 200:
    env.act(env.builtin_actions("tower"))
    kind = env.pending()[1].tolist()
    if kind[0] == cg.KIND_TURN and len(saved) < 8:
        saved.append(env.snapshot(0, views=True))
    for g, done in enumerate(env.results().done.tolist()):
        if done and saved:
            env.restore(g, saved[g % len(saved)], seed=g)  # another continuation of a saved position
```

A Game can also start from a live battle: `Session.game(opponent)` (or `cg.game_from_battle(battle,
opponent)`) builds the engine State from the Session's Battle at its open request plus the caller's
guesses for the opponent's three brought (unseen moves, item, ability, nature, stat points). CG only
checks the guesses (learnset, ability, Mega Stone, stat point limits, nothing the Battle revealed is
contradicted) and returns the ones it could not use with the reason; `cg.env.UNKNOWN` lists what the
Battle cannot tell and the rule used. Our seat's views are the live Battle, continued with the rows
of each step; the opponent's Battle is not known.

```python
import champions_gym as cg

def lookahead(session, opponent, a1_choices, n=50):
    """Mean HP fraction we keep after one turn, per our action, against a guessed opponent action set."""
    game, rejected = session.game(opponent)        # opponent: [{"slot": 2, "moves": [...], ...}, ...]
    mine = [a for a in range(cg.N_TURN_ACTIONS) if game.battle(0).mask[a]]
    value = {}
    for a0 in mine:
        total = 0.0
        for a1 in a1_choices:
            for o in game.sample(a0, a1, n, seed=1).outcomes:
                total += o.p * sum(o.game.readout().hp[0]) / 3
        value[a0] = total / len(a1_choices)
    return value
```

## Built-in players

`cg.BUILTIN_PLAYERS` lists them; each name works in `cg.builtin_player(name)`, `cg.play_games(name,
...)`, `env.builtin_actions(name)`, `env.act(..., opponent=name)` and `players_run --a/--b name`.
Each sees only its own Battle; unknown opposing stats, items, abilities and moves follow one fixed
rule (neutral nature, no stat points, no item, revealed moves and abilities only), with no build
catalogs except a static table counted from a team pool where an option asks for one (`sets=pool`,
`lookahead@worlds=N`).

| Name | What it does |
|---|---|
| `random` | uniform over the legal actions |
| `max_damage` | the move with the highest damage estimate; switches only when forced |
| `tower` | the Battle Tower trainer AI: KOs (priority first), then a random pick among sensible moves |
| `best_matchup_max_damage` | max damage, plus a voluntary switch out of a really bad type and speed matchup |
| `disciplined` | max damage plus switching, anti-setup, recovery and "ahead: attack only" rules |
| `endgame` | disciplined until both sides have two or fewer left, then a 1v1 duel chain picks stay, switch or send |
| `pilot_encore`, `pilot_weather`, `pilot_hazard`, `pilot_priority` | tower plus one signature rule taken 85% of the time when it applies; bring their gimmick members first |
| `pilot_stall`, `pilot_pivot`, `pilot_sweeper`, `pilot_substitute`, `pilot_status`, `pilot_screens`, `pilot_trickroom` | a common core (free KOs, no Pokémon thrown away, no move that does nothing, Protect only with a reason, an endgame search) then a style playbook taken with probability `p_style`, then tower; team preview by style role |
| `lookahead` | a search of `depth` turns (default 2, in at least 5 worlds: guesses of the opponent's three and their builds, one per possible three at least) on an engine State built from its Battle: every legal action (a move both plain and with Mega Evolution when both are legal) against every opposing action, outcomes sampled, each line scored by its rewards (Pokémon standing and their HP, the game's result); keeps the action whose worst replies are best, as the worlds' weighted mean (`worlds`, `brings`). Preview: the three with the best worst-case matchup |

`lookahead` builds the State from complete opposing builds: in every world each opposing Pokémon has
four moves (fewer only when its species has fewer legal moves), an item, an ability, a nature and
stat points, none against what it revealed: a build of the table, one matched by function
(`movefix`), or one the fill makes from the table's usage of the species and public species data
(its placeholders: a STAB move per type and one coverage move; `env/src/complete.rs`). A position is
worth, per side, for each Pokémon not fainted, its HP fraction plus a standing value 10 x (share +
(1 - share) x sqrt(HP fraction)), ours less theirs, and +100 or -100 once the game is won or lost;
unshown opposing Pokémon stand at full HP. A turn's reward is the change of that value over the
turn; a line scores the sum of its rewards, a gain at turn t multiplied by discount^(t-1), a loss in
full, and then, unless the game is over, less what our active would lose to the opposing active's
strongest attack next turn (the shared damage estimate on the line's last State, times its
accuracy). Options follow the name after `@`, separated by commas
(`lookahead@depth=3,width=3,discount=0.8,worlds=3`):

| Option | Range (default) | What it does |
|---|---|---|
| `depth` | 1..6 (2) | turns searched; deeper, the best `width` actions of the one-turn search, each against its `width` worst replies, are searched again one turn shorter from each drawn position (one draw per pair), recursively. With a scorer: 1..4 (1), see `rootkeep` to `budget_ms` below and SCORER.md section 2.1 |
| `width` | 1..11 (3) | actions, and replies of each, searched deeper |
| `samples` | 1..16 (4) | outcome draws per pair of actions at the first turn |
| `replies` | 1..11 (2) | worst opposing replies averaged (1: maximin) |
| `share` | 0..1 (0.25) | part of the standing value lost only at the faint (1: 10 per Pokémon standing, whatever its HP); with a scorer used only by the pruning's guard and fallback ranking (depth 3 and up) |
| `discount` | above 0 to 1 (0.9) | factor per turn on gains; 1 scores the last position less the first |
| `onehit` | 0, 1 (1) | the strongest next hit taken at the end of each line |
| `worlds` | 1..64 (5) | 1: one world, every build the caller does not give made by the fill above, the unseen brought Pokémon the lowest unseen preview indices and no opposing switch to one it has not shown; N: the search runs in max(N, possible threes) worlds, at least one per possible three (those entered plus a choice of unseen preview members: 10 once only the lead is out, 4 after a second, 1 after the third), the rest shared by the threes' weights (`brings`); in each world a build for each opposing Pokémon whose build is unknown, from the builds that agree with what it revealed (moves, item, ability, Mega; a form the table has no builds of, such as Vivillon-Pokeball, takes its base species' builds when its stats, types and abilities are the same), in proportion to count and stratified over the worlds (a build's share of the worlds' weight is its count share within about one world's weight), no item another of theirs holds, had or was drawn (`clause`); any number of Mega Stone holders, of which the engine lets one Mega Evolve per side (after their first, the others keep their stones in their base forms; `theirmega` weights the worlds by their holders); when none agrees with the revealed moves, those that agree by function (`movefix`); a species with none gets the fill's complete build. The opponent switches only to those that have entered (`unseen`). Action scores are the worlds' weighted mean. A world keeps its builds through a battle (drawn from the battle's key, see below) until a reveal or check excludes one, or an opposing Pokémon enters (the draws are made again over the worlds left). The search notes give each opposing Pokémon's item shares across the worlds next to the table's (`item_shares`) |
| `brings` | a file path without commas (none) | bring rates weighting the possible threes: a JSON object of species id to a rate 0..1 (`{"garchomp": 0.8, "rotomwash": 0.35}`); a three weighs the product of rate for its unseen members and 1 - rate for the unseen ones left out, normalised; a species missing from the file has 0.5. Without it all threes weigh the same. Needs `worlds` 2 or more |
| `leads` | a file path without commas (none) | corrects the item odds of the opposing Pokémon that led, for the whole battle: a JSON object of species id to `{"all": {item id: count}, "lead": {item id: count}}`, `all` including the leads (N and n their totals). Expected = n x all / N, factor = (lead + 3) / (expected + 3), held within 1/4 to 4, exactly 1 for an item in neither count; each of its candidate builds counts times its item's factor in the draws. What a reveal or check excludes stays excluded; every other Pokémon and a species the file lacks are unchanged. At team preview the factor, over its mean across the lead's builds, acts on the weight of each (world, lead). The `item_shares` notes keep the table's own share beside the worlds'. Needs `worlds` 2 or more; without it nothing changes |
| `builds` | a file path without commas (none) | the table `worlds` draws from: a JSON object of species names, each a list of sets in teams.json's format with an optional `count` (`{"Garchomp": [{"count": 12, "item": "Choice Scarf", "ability": "Rough Skin", "moves": [...], "nature": "Jolly", "evs": {...}}]}`) and dates (`dates`, or `first` and `last`: see [Dated teams and builds](#dated-teams-and-builds)), or a plain teams.json (each distinct set counted by how often it appears). Counts are followed as written, large ones included. Without it: the pool in use (`players_run --teams`, `BatchEnv`, `play_games(teams=)`), else the shipped pool (a live Session). Needs `worlds` 2 or more |
| `recent` | 1..100000000 (none) | the table keeps only the N most recent teams (the pool in use, the shipped pool, a builds file that is a list of teams) or sightings (a builds file of species, over the whole file), by date, the latest first, ties in file order, undated last; a set's count in proportion to its sightings kept |
| `seenweight` | 0..1000 (5) | the live sightings in the table of the pool in use or the shipped pool: each `pcsa-ladder` team adds, per battle in its `brings`, this many times each brought member's build shares on top of its own count (see [Weighted teams, build alternatives and brings](#weighted-teams-build-alternatives-and-brings)); 0: none. Ignored with `builds` |
| `teammates` | 0..100 (0) | per battle, a `pcsa-ladder` or op.gg team's counts for a member (its own and its sightings) times 1 + W x the species of that team, other than the member's own, in the opponent's preview six (`sets::Weigh`); the table is then made for each battle from the pool in use (or the shipped pool). 0: off. Ignored with `builds`. |
| `decay` | 0..1000 (10) | per battle, D in days: a dated team's own count times exp(-age / D) (its age: today, UTC, less its latest sighting, else its date) and each live sighting times exp(-its age / D); undated teams unchanged. 0: off. Ignored with `builds`. |
| `seencap` | 0..1000 (3) | per battle, C: a ladder team's member counts at most its C largest live sightings (with `decay`, its C most recent; counts alone: at most C), so one team met often cannot carry a build. 0: no cap. Ignored with `builds`. |
| `opggweight` | 0..100 (the team's `weight`) | the own count of a team that gives a `weight` and is not a `pcsa-ladder` team (op.gg's 3), per battle as `teammates`. Ignored with `builds` |
| `ladderweight` | 0..100 (the team's `weight`, else 1) | the own count of a `pcsa-ladder` team (its sightings still count `seenweight` each), per battle as `teammates`. Ignored with `builds`. |
| `plainweight` | 0..100 (0.1) | the own count of a team that is neither a `pcsa-ladder` team nor gives a `weight` (the plain, undated teams of the shipped pool), per battle as `teammates`. Ignored with `builds` |
| `guessweight` | 0..1 (1) | the factor on the counts of a `pcsa-ladder` team's member whose `confirmed` parts name no item, so that a member whose item a battle showed counts for more than one whose item is a guess. Items that never show themselves (Choice items, Assault Vest) are always guesses, so a low value moves the table toward items that reveal themselves. Per battle as `teammates`. Ignored with `builds` |
| `backoff` | 0..1 (off) | L: the table backed off to its builds' parts (`sets::BuildTable::backoff`): per species each build at L times its share, and 1 - L to builds made from one with one part changed (a third each: its item, to an item the species or, smoothed, all species of the build's attacking class hold; its ability; one move, to a move the species holds or may learn, by co-occurrence with the three kept). Made per battle as `teammates`. Ignored with `builds`. |
| `backoffk` | 0..1000000 (0) | with `backoff`: above 0, L per species is N / (N + K), N the species' weight in teams |
| `since` | `YYYY-MM-DD` (none) | the table keeps only the teams or sightings dated on or after that day (undated ones are left out); with `recent`, the N most recent of those. A builds file left with no build is refused; the notes' `table` says what was kept |
| `unseen` | 0, 1 (0) | with `worlds` 2 or more: 0, the opponent in the search switches only to those that have entered (its forced replacement still offers the unseen ones when nothing else is left, as with one world); 1, to any member of its world. The default is 0 because the built-in reward judges replies by the worst ones, and an unseen full-HP switch-in in every world makes the player 3 to 4 points weaker against three built-in opponents; `unseen=1` is for callers whose scoring weighs replies by likelihood |
| `onemega` | 0, 1 (0) | team preview: only threes with exactly one Mega Stone holder (our set's item is a Mega Stone of its species) are compared, when our team has one and such a three exists; with no opposing preview shown, max damage's picks are adjusted the same way |
| `theirmega` | 0..1 (0.3) | with `worlds` 2 or more, in the turn search and at team preview with a scorer: a world whose three does not hold exactly one Mega Stone holder (a member that Mega Evolved, or whose item shown, else whose drawn build, is a Mega Stone of its species, as `onemega` tests ours) weighs W times as much, the worlds' weights renormalised to their sum; 0 leaves those worlds out unless none would be left; nothing changes when no world, or every world, holds exactly one. It is a weight, not a mask: in 121 recorded Reg M-D ladder battles with all three opposing Pokémon seen, the three held one holder in 80%, none in 15% and two in 5%. The default 0.3 is fitted on those battles: the log-likelihood of the real three is best at W = 0.45 (95% interval 0.24 to 0.79) and flat within 1 nat from 0.30 to 0.65, and best at 0.26 with the holders known; W = 0 rules out 11 of the 121 real threes. At team preview W acts on the weighted mean only: the worst term counts every world kept in full, whatever its weight (so 0, which leaves them out, is a different rule from a small W), and with `previewms` the lightest worlds are the first not built. The builds are drawn first, so below 1 the worlds' item shares (`item_shares`) do not follow the table's counts for a species seen with and without its stone, and the effective bring rates do not follow `brings`; the weight acts on the builds drawn, so when a stone build is rare the few worlds that drew it take the weight; a world weighted down costs the search as much as another. Below 1 each world of `notes.search` (turns and team preview) gains `holders` and `theirmega` (true: weighted; false: only renormalised; null: the rule did not act on its worlds), and the rule count `theirmega` counts the decisions searched in worlds and the team previews with a scorer where it acted. 1 is off (`worlds::THEIRMEGA_DEFAULT` holds the default); it does not act with `worlds` 1, whose single world and per-three fill it leaves alone |
| `lead` | species ids joined by `+` (none) | team preview: the first listed species (as brought, so a Mega by its base species) that is among the three chosen leads; the three are unchanged. An unknown id is refused |
| `theirlead` | species ids joined by `+`, or `none` (`grimmsnarl+ninetales+ninetalesalola`) | team preview with a scorer, their side: when one of their six (as shown at preview) is listed, their worlds keep only the (world, lead) entries led by a listed species present (any of them when several are), the rest left out; nothing changes when none is listed among their six, or when it would leave nothing. Applied before `previewmega`; the turn search is not changed. Notes `theirlead` (`{"leads", "removed"}`, null when it removed nothing), rule count `theirlead`. `none`: off. An unknown id is refused |
| `previewmega` | 0, 1 (1) | team preview with a scorer, their side: their (world, lead) entries whose three holds no Mega Stone holder (as `theirmega` counts them) are left out, unless that would leave nothing; threes with two or more stay. With `previewdraws` every draw, with `worlds` 1 the fill's threes too. The weights kept are not renormalised (the weighted mean divides by their sum); the worst term sees only the entries kept. Notes `previewmega` (entries removed, null when none), rule count `previewmega` |
| `seed` | any (0) | mixed into the draws |
| `fill` | 1, 2 (2) | the placeholders the fill tries after the species' moves in the table: 2 a STAB move per type and a coverage move, 1 without the coverage move; either way the fill completes four moves |
| `megaonly` | 0, 1 (0) | 0: with Mega Evolution offered, each move is searched both plain and with Mega Evolution (an exact tie goes to the Mega one); 1: at the first turn the Mega variants only |
| `checks` | 0, 1 (1) | with worlds: builds are also excluded by what the battle showed without a reveal (`battle/src/facts.rs`), recorded only while the battle has had no gap, unread row or anomaly (from the first one on, nothing for the rest of the battle); 0 turns every evidence check off; when no build passes every fact, the fewest facts that leave one are dropped and named in `notes.search` (`dropped`), except the item-effect facts (`leftovers`, `life_orb`, `rocky_helmet`, `sitrus_berry`, `focus_sash`), which are never dropped: the build is drawn as usual and its item replaced by one that agrees with every fact, as Item Clause does (`replaced`, its `why` the fact) |
| `choice_lock` | 0, 1 (1) | it chose two different moves in one stay: no Choice item (a Klutz build passes); overrides `checks` in any order |
| `entry` | 0, 1 (1) | it came in without the announcement its ability or item would make then (Intimidate, Pressure, Mold Breaker, Slow Start, Supreme Overlord, Frisk, the weather and Grassy or Psychic terrain setters, Air Balloon, Grassy or Psychic Seed), where the engine writes it and the game's battle log carries it; overrides `checks` |
| `leftovers` | 0, 1 (1) | it ended a turn on the field below full HP with no Leftovers row: no Leftovers (a Klutz build passes; silent under Magic Room, Heal Block, an ability change, when it fainted or entered late); overrides `checks` |
| `life_orb` | 0, 1 (1) | its damaging move hit ours with no Life Orb row after it: no Life Orb (Magic Guard and Klutz builds pass, Sheer Force on a move with a secondary effect; silent for status moves, Struggle, a called move whose row names its caller, a hit into our Substitute, a user that fainted, a Red Card row, Magic Room); overrides `checks` |
| `rocky_helmet` | 0, 1 (1) | our contact move hit it with no Rocky Helmet row: no Rocky Helmet (a Klutz build passes; silent when either fainted, with Long Reach or Magic Guard on ours, a hit into a Substitute); overrides `checks` |
| `berry` | 0, 1 (1) | it was on the field from one action row (or the turn's start) to the next action row or the turn's end and ended it at 48% HP or less (above 0, its HP known) with no Sitrus Berry row: no Sitrus Berry (a Klutz build passes; silent when it left, fainted or entered in that span, with our Unnerve or As One on the field, Heal Block, Embargo or Magic Room, an ability change or Transform, its item shown or gone); overrides `checks` |
| `sash` | 0, 1 (1) | our damaging move's first HP row took it from surely full HP (no HP lost row of it in the battle) to 0 and it fainted with no Focus Sash row: no Focus Sash (a Klutz build passes; only a critical hit, effectiveness, hit count or our own ability and type rows may come before that row, so a multi-hit move's first hit must be the KO; silent for called moves, Struggle, future moves, under Magic Room or Embargo, a hit into a Substitute); overrides `checks` |
| `speed` | 0, 1 (1) | turn order against speed: it moved first while every speed the build can have there is below ours, or second while every one is above (`battle/src/speed.rs`); a tie never excludes alone: a build that explains a fact only by a speed tie has its share of the draws halved per such fact, and when every build has three or more ties all won (or all lost), the ties count as a contradiction (`speedfix` repairs the Speed); recorded only when both sides' first action is a plain move of the same priority, and never under Trick Room, Encore that turn, a Quick Claw or Quick Draw row, Transform, a possible Illusion, after Speed Swap, with an order-changing ability or item on our side, a Mega Evolution that turn from an order-changing ability (Stall, Prankster, ...: the order was fixed before it), a status a silent Natural Cure may have ended, or after any gap, unread row or anomaly in the battle; overrides `checks` |
| `speedfix` | 0, 1 (1) | with `speed`: when every build that passes the other tests fails the speed facts, the build drawn gets the nearest nature and Speed points that fit them (item, ability and moves kept; points taken from stats its moves do not use), marked `repaired` in `notes.search`; when nothing fits, the speed facts are dropped and named in `dropped`; overrides `checks` |
| `speed_one` | 0, 1 (1) | with `speed`: one-sided turn-order facts too: their first action was a plain move and ours, whose recorded choice was a plain move of the same priority, was stopped before acting (it fainted in their move's rows, or flinched, was fully paralysed, asleep, frozen or infatuated after their move row): they were faster. The same silences as `speed`; none when a row of ours corrected our recorded choice that turn (LIVE.md rule 31), and none unless every move of ours has at least their move's priority (a stopped turn shows no move of ours, so a mis-recorded choice cannot be put right: whatever we chose then either moved first, which its row would show, or tied); "we KO'd them first" gives nothing. Kept apart from the two-sided facts (two per Pokemon). Overrides `checks` |
| `scarf` | 0, 1 (1) | with `speedfix`: when no nature and points fit the speed facts, a build drawn whose item was not shown, with four damaging moves, of a species the table shows with a Choice item, and with no Choice Scarf known on another of theirs (Item Clause), is given a Choice Scarf (then repaired by nature and points if still needed) before the speed facts are dropped; `notes.search` member `repaired` gains `item_before` and `item`. Overrides `checks` |
| `speedhp` | 0, 1 (1) | with `speedfix`: the points a repair frees (fewer Speed points than before) go to HP, then Def, then SpD (32 at most each), so the build keeps its total. Overrides `checks` |
| `damage` | 0, 1 (1) | damage facts (`battle/src/facts_damage.rs`, `env/src/damage.rs`): each damaging hit between the actives (its first HP row; ours exact, theirs in percent within one point) with its context (forms, types, stages, abilities and items shown, status, HP, screens including Aurora Veil, weather, terrain, Gravity, Wonder and Magic Room), the newest four per Pokemon; a candidate build that cannot deal or take it by CG's damage estimate over the whole roll range has its count in the draws multiplied by 0.05 per hit it fails (a KO or an endured hit is a lower bound). No verdict for a critical hit, moves with power rules the estimate does not follow, abilities and items it does not follow (Parental Bond, Disguise, the Ruin abilities, Protosynthesis, Champions' Aura Guard, Eviolite, ...; an attacker's ability that acts on some hits only where it acts: Liquid Voice on a sound move not already Water, Steely Spirit on a Steel move, Fire Mane on a Fire move, Electromorphosis and Wind Power on an Electric one, Piercing Drill on a contact move, Merciless into a poisoned target; Sniper, Battery, Power Spot, Plus and Minus nowhere, as they change no singles hit without a crit), Mold Breaker (the target's ability left out), a target whose last move was Glaive Rush, that roosted that turn, is charging a two-turn move or Minimized, types set by a row, a pinch ability near its threshold, Knock Off into an item that does not act, raised evasion against a move that doubles on Minimize, our Pokemon in a Mega form whose nature and points were not read, a status a silent Natural Cure may have ended; nothing recorded while an Illusion is possible. When no candidate that passes the other checks explains every hit, `dropped` names `damage` (the factor still counts the hits each fails). Overrides `checks` |
| `damage_hard` | 0, 1 (0) | with `damage`: a build that fails a damage fact is excluded (`reasons.damage`) instead of down-weighted, while another passes them all. Not touched by `checks` |
| `likelihood` | 0, 1 (0) | with `damage` (soft): a build's count in the draws is multiplied, per damage fact with a verdict, by the share of the 16 damage rolls (laid evenly between the estimate's lowest and highest) that give the hit, at least 0.05 (a hit it cannot give counts 0.05, as without the option); 0: 1 per hit it gives, 0.05 per hit it fails. Not touched by `checks` |
| `cover` | 0..1 (0) | with `worlds` 2 or more: coverage draws. Per preview index the worlds draw from a proposal flatter than the counts (item shares, and each item's build counts, raised to this power) and each world's weight is multiplied by its builds' count share over proposal share (importance weights), all then scaled to sum as before. More distinct builds are drawn; low-weight worlds cost the search as much as any other. 0: off. Not touched by `checks` |
| `coverfloor` | 0..1 (0) | with `cover`: an item of at least this count share gets at least one world's share of the proposal |
| `choices` | 0..10 (0) | with `worlds` 2 or more: their choices as evidence. Each world's weight is multiplied, per member drawn from the table, by how well its build explains the moves it chose (`damage::choice_likelihood`: at each recorded hit of theirs, a softmax with `choicebeta` over its build's moves' damage share), at least 0.05, to this power; all then scaled to sum as before. A stand-in for an opponent policy. 0: off. Not touched by `checks` |
| `choicebeta` | 0..1000 (8) | with `choices`: the softmax's sharpness |
| `archetype` | 0, 1 (0) | with `worlds` 2 or more: within an item, the strata order the builds by the attacking class of their moves (no damaging move, physical, special, both), then by move set, each group by its summed count, then the spreads by count, so that the worlds' evenly spaced points reach the move sets before the spreads; each build's expected share of the worlds stays its count share. Not touched by `checks` |
| `movefix` | 0, 1 (1) | when no build of the table agrees with the revealed moves: 1, the builds that agree by function (a damaging move for a damaging move of its type, a non-damaging move for a non-damaging one; each revealed move in its own slot of that function, the rest kept; item, ability and Mega must agree), marked `build: "matched"` with the swaps in `movefix` in `notes.search`; 0, the fill's complete build instead (never an incomplete one). Not touched by `checks` |
| `clause` | 0, 1 (1) | Item Clause without exception, in every world: no member holds an item another of theirs holds or had (shown, used up, knocked off, its Mega Stone) while items cannot have changed hands (its holder holds it in every world; once items may have moved, that part is dropped when it leaves nothing), nor one a teammate drew in that world (always: the draws are the team as brought); when every build that passes the checks breaks it, the build drawn keeps its moves, ability (unless only its Mega form has it), nature and points and its item is replaced by the fill's next choice that agrees with the evidence and speed facts (a speed repair is made again for the new item; when none fits, the speed facts are dropped) (`notes.search` member `replaced`); 0, Item Clause only while it leaves a build that passes (dropped when it leaves nothing). Not touched by `checks` |
| `blend` | 0..1 (0.8) | with a scorer: the share of an action's score taken from its values weighted by the opponent's odds; the rest is its worst value |
| `innerblend` | 0..1 (`blend`) | with a scorer at depth 2 and up: the blend of the values backed up below the root (the second turn on: each position of ours searched further, and the opponent's replacements in its lines); the root keeps `blend`. Above `blend` it keeps the root's caution without applying the worst-case term again at every turn; it changes no position asked, so it costs nothing (SCORER.md section 2.1 step 6) |
| `rewardmix` | 0..1 (0.1) | with a scorer: the share W of the built-in reward in each line end's value, (1 − W) × the scorer's value + W × f(R), R the line's built-in reward from the root (`share`, `discount`, `onehit`), f(R) = mid + half × tanh(R / `rewardscale`) on the scorer's scale; 0: the scorer's value alone, 1: the reward alone on the scorer's tree; the notes then carry `score_scorer` and `score_reward` (contracts/SCORER.md section 2.1 step 6) |
| `rewardscale` | above 0 to 1000 (11) | with `rewardmix` above 0: the reward that maps to tanh(1) of the scorer's half range (11: one full Pokémon) |
| `rootkeep` | 1..11 (3) | with a scorer at depth 3 and up: the root actions searched deeper, the best by their one-turn score; only they can be chosen (the others keep their one-turn score in `notes.search`, for information: it is not compared with the deeper scores) |
| `rootmargin` | 0..1000 (0) | with a scorer where the root is pruned: besides the best `rootkeep`, every root action whose one-turn score is within this of the best one-turn score (on the scorer's scale) is searched deeper too and can be chosen, the best first, up to `rootmax` in all; `notes.search` counts them (`root_margin_added`); 0: the best `rootkeep` alone (SCORER.md section 2.1 step 5) |
| `rootmax` | 1..11 (6) | with `rootmargin`: at most this many root actions searched deeper in all (never fewer than `rootkeep`) |
| `keeptheirs` | 1..14 (3) | with a scorer at depth 3 and up: at most this many opposing choices kept at each position searched further, likeliest first by that position's odds ... |
| `mass` | above 0 to 1 (0.9) | ... until their odds reach this share; plus, per action of ours kept, its worst reply by the built-in reward one step ahead (the guard, which uses `share`) |
| `keepours` | 1..11 (2) | with a scorer at depth 3 and up: our actions kept at each position below the root, the best by the scorer's odds of our actions (`ours`); without them, by the built-in one-turn worst case |
| `keepswitches` | 0, 1 (0) | with a scorer, at every pruned position (depth 3 and up, depth 2's level 2 when the budget prunes it; the root included): every switch of the opponent is kept besides the replies `keeptheirs`, `mass` and the guard keep, each with its own odds in the blend; 0: switches pruned as moves. 1 costs about 2.8 times the positions at depth 3 with the live-play client's options (3.3 at depth 4), and no measurement shows a gain that pays for it, so the default is 0 |
| `keepourswitches` | 0, 1 (0) | with a scorer, at pruned positions below the root: our switches are kept besides our `keepours` best actions |
| `memory_mb` | 0..1048576 (`CG_LOOKAHEAD_MEMORY_MB` when set, else 4096) | with a scorer: the memory a decision's turn search may take, in MiB, its scorer's calls included (the scorer's `memory_per_position`, else 160 KiB a position for a Python scorer): estimated before each call and checked while a level is built, a level that would not fit is pruned (depth 2) or dropped as the time budget does, a first call that would not fit leaves out its lowest-weight worlds; `notes.search.budget` says so (`cut_reason` "memory"), `scorer_memory` counts it; team preview and its playouts are not covered (SCORER.md section 2.1 step 10); 0 no limit |
| `threads` | 1..64 (`CG_LOOKAHEAD_THREADS` when set, else the machine's threads less one, at most 8) | with a scorer: threads building the turn search's positions, the worlds side by side (the same search on any number); 1 builds on the calling thread; pass 1 (or set `CG_LOOKAHEAD_THREADS=1`) when many players run side by side, as in a tuning sweep |
| `cache` | 0, 1 (0) | with a scorer: 1, a position reached again in a world within one call of a decision, on the same line of `between` positions (`prev`) and from the same parent, is asked once and searched once (the same scores; fewer positions, `notes.search.cache`); for scorers that read only the arrays and the windows (history, `prev`, `parent`), not a position's per-line fields (`ours`, `our_action`, ...) |
| `budget_ms` | 0..3600000 (7000) | with a scorer: a decision's time limit, kept by predicting the scorer's time from its earlier calls (per position and per call) with a margin (a tenth, at least 100 ms, at most half): a turn predicted not to fit is not searched (depth 2 first prunes its second turn as depth 3 does), the first call is always made, and `notes.search.budget` says what was cut (SCORER.md section 2.1 step 7); 7000 is for live play: pass 50 to 200 in training and simulation; 0 no limit, the only setting that makes a deeper search repeatable for a seed (with a budget the depth reached depends on the machine) |
| `previewscorer` | 0, 1 (1) | with a scorer: 1, team preview by the scorer (every three and lead of ours against every three and lead of theirs at our first turn request, one call, the `blend` rule; SCORER.md section 2.2); 0, the matchup preview, as without a scorer |
| `previewms` | 0..3600000 (5000) | with a scorer at team preview: past this many ms building the positions, no further world is added (the heaviest are built first) and the scorer is asked about those built; 0 no limit (the only setting that makes the preview repeatable whatever the machine's speed). Live, keep it below the controller's preview deadline less the scorer's time on 3,600 positions. With `previewplayouts=1` it bounds the whole preview, the scorer's time included (SCORER.md section 2.3 step 6; the live-play client uses 25000) |
| `previewdraws` | 1..8 (1) | with a scorer and `worlds` 2 or more, at team preview: independent build draws of their worlds, each at 1/N of its weight (positions grow N-fold; turns are not affected; SCORER.md section 2.2 step 6a) |
| `previewplayouts` | 0, 1 (0) | with a scorer at team preview: 1, after the one-call preview our options are played out against their worlds by the scorer's odds on both sides (no search; one call per playout turn for every playout in flight), with successive halving of our options within `previewms`, and chosen by the `blend` rule over the results (SCORER.md section 2.3); 0, the one-call preview alone |
| `previewturns` | 1..200 (40) | with `previewplayouts=1`: a playout is cut after this many turns and takes the scorer's value of its position |
| `rowsfirst` | 0, 1 (0) | with a scorer: the order in which the environment shows a replace request, for the replace requests inside a searched line: 0 before its turn's rows (the live order, `BatchEnv(replace_before_rows=True)`, `players_run`), 1 after them (`BatchEnv`'s default `replace_before_rows=False`, so also `play_games`) |
| `rules` | 0, 1 (0) | 1: every rule mask below, the limits at 3 and `mirrors=primarina`; a single rule's option overrides it, in any order (`lookahead@rules=1,maxsame=4`) |
| `maxsame` | 0..255 (0) | the same move of the same Pokémon used this many turns in a row against the same opposing Pokémon is closed while another move is open and that Pokémon is still in (0: no limit) |
| `maxswitches` | 0..255 (0) | after our active has left the field by our own choice or effect this many turns in a row, switching is closed while a move is open: a switch by choice, a move that switched the user out (in Reg M-D U-turn, Volt Switch, Flip Turn, Parting Shot, Chilly Reception, Shed Tail, Baton Pass), Emergency Exit or Wimp Out, Eject Button or Eject Pack; a drag or a faint's replacement is not counted (`track.leave_run`) |
| `maxboosts` | 0..255 (0) | after this many setup moves by the same Pokémon in a row, its setup moves are closed |
| `maxheals` | 0..255 (0) | after this many recovery moves (a status move that heals or drains) by the same Pokémon in a row, they are closed |
| `nonull` | 0, 1 (0) | closes damaging moves that do nothing to their active: no damage by the estimate (type chart, shown ability, known item), a Ground move into a Levitate that is shown or the form's only ability, an Air Balloon or Magnet Rise, a priority move into Psychic Terrain on a grounded foe |
| `noboostko` | 0, 1 (0) | closes setup, other than moves raising only Defense, Sp. Def or evasion, while their active's best shown move (fixed roll x accuracy x hits) takes our current HP |
| `nofailstatus` | 0, 1 (0) | closes status moves that cannot land: type and ability immunities (shown or the form's only ability), a Pokémon already statused, Safeguard, Misty or Electric Terrain, a Substitute, Leech Seed or Yawn already on it, Good as Gold, Prankster into Dark |
| `noredundant` | 0, 1 (0) | closes hazards at their maximum on their side, a weather move whose weather (or a strong weather) is up, a terrain move whose terrain is up |
| `nodoubleprotect` | 0, 1 (0) | closes Protect, Detect, King's Shield, Spiky Shield and Baneful Bunker when the same Pokémon used one last turn |
| `nowasted` | 0, 1 (0) | closes recovery at full HP, setup whose every raised stat is at +6, Belly Drum at half HP or less, Substitute behind a Substitute or at a quarter HP or less |
| `mirrors` | species joined by `+` (none) | when our active and theirs show the same listed form, our status moves are closed; an unknown species is refused |

The build table is static (no belief updated from play). The draws are stable instead of remembered:
they are a function of the battle's key (`Battle.key`, from the `battle` tag of `battle_start`, so a
live battle restarted from its messages keeps it; in training the tag carries the game's seed), the
`seed` option, the worlds (their threes and draw numbers) and the table. Per opposing Pokémon its
worlds are laid on [0, 1) by weight (in an order of their own) and its builds by count, grouped by
item; a world takes the build under the middle of its length, and when that build fails a check, the
place inside that build's interval is read on [0, 1) again, until one passes. So a build's share of
the worlds' weight is its count share among the builds that pass, within about one world's weight. A
world's id is `c<three preview indices>-d<draw>-r<builds passed over>` (then `-s` and four hex
digits after a speed repair, `-m` and four after a function match): it changes exactly when a reveal
replaces one of its builds.

In a live Session each reply `lookahead` answers carries its search in `notes.search` (worlds with
their builds and weights, the opponent's choices, the one-turn matrix, the scores; contracts/LIVE.md
section 3).

How the defaults resolve: plain `lookahead` is `depth=2,worlds=5`; `sets=pool` or `sets=fixed`
(below) given, or `oracle=1`, selects one world unless `worlds` is also given (`lookahead@sets=pool`
is depth 2 with the single most common build; `worlds` 2 or more given with `sets=pool` is refused);
`oracle=1` uses the true builds, one world, where the caller has them. A one-turn search in a single
world is `lookahead@depth=1,worlds=1`. A bad option is refused with the option and what it takes.
The player is deterministic for a seed.

In a live Session: `Session(player="lookahead@builds=C:/data/builds.json")` or
`Session(player="lookahead", player_args={"builds": "C:/data/builds.json"})` (`brings` the same
way); without a file, plain `lookahead` draws from the shipped pool's builds.

Time per decision on one thread, on the shipped pool, in one world: about 0.37 ms at depth 1, 1.9 ms
at depth 2, 10 ms at depth 3, 0.3 s at depth 5. With worlds, at least one per possible three (10
while only their lead is out): the default takes about 23 ms, `worlds=10` 31 ms and `worlds=20` 61
ms at depth 2.

A caller's scorer can replace the built-in reward (`contracts/SCORER.md`;
`champions_gym.scorer.ScorerPlayer` in Python, `Session(player="lookahead", player_args={"scorer":
"module:attr", "scorer_args": {...}})` live, `LookaheadPlayer::with_scorer` in Rust): one turn deep
by default, every pending replacement played on to our next turn request; per world the history the
scorer asks for, the root and every leaf go to the scorer in one batch as MODEL.md arrays with the
world's builds as the opponent's sets; it returns a value per position and the odds of the
opponent's 14 actions; an action's score in a world is `blend` (default 0.8) x its values weighted
by the root's odds + the rest x its worst value.

With `depth` 2 to 4 the leaves that are positions of ours are searched further the same way, one
call per level, each with its own odds; depth 2 unpruned, from depth 3 pruned by `rootkeep`,
`keeptheirs`, `mass`, a worst-reply guard, `keepswitches` (every opposing switch kept, off by
default) and `keepours` (with the scorer's optional odds of our own actions), built on `threads`
threads with an optional transposition cache (`cache`), and `budget_ms` (default 7000 for live play:
pass 50 to 200 in simulation, 0 for a repeatable search) bounds the time (SCORER.md section 2.1).

With a scorer the team preview is the scorer's too (SCORER.md section 2.2): every three and lead of
ours against every three and lead of theirs (weighted by `brings`, builds as the search draws them),
each pairing our first turn request, one call, the same `blend`; `previewms` bounds its building,
`previewscorer=0` keeps the matchup preview, and its reply carries `notes.search` with `"preview":
true`. `previewplayouts=1` then plays the options out to the end of the game with the scorer as both
sides' policy and keeps the better half round by round within `previewms` (SCORER.md section 2.3).

Rule masks (`rules=1` and the single rules above, `env/src/masks.rs`; all off by default): at a turn
request the actions they close are not searched and cannot be chosen; when the search fails and the
fallback (max damage) answers with a closed action, max damage's best open action is played. Only
the root is masked: our later turns and the opponent's choices inside the search are not. Only turn
requests are masked; a rule closes its actions only while another action stays open (`maxsame`:
another move); a move and its Mega copy close together. The rules read the player's own Battle and
keep nothing: the runs (`maxsame`, `maxboosts`, `maxheals`) are counters in the Battle's `track`,
kept by the builder from the turns' records (a move by a Pokémon counts, a switch by choice ends
them, a turn our side did not act in and a replacement after a faint leave them), and `maxswitches`
reads `track.leave_run`, so they are the same in training, live and after a restart. Each rule
counts the decisions it closed something at in the player's rule counts (`mask_same_move`,
`mask_null_move`, ...), and `notes.search` lists the closed actions (`closed`: `{action, rule}`).
`cg.rule_mask(battle, kind=None, options="rules=1")` gives the open actions and the closed ones for
any Battle. Where these rules differ from the same rules read from observation features: the runs
count what the game shows a Pokémon did, not the choices made (a turn it could not act in, by
paralysis, flinch or sleep, leaves a run; the later turns of a locked or charging move count), and a
Pokémon is its team index, so Mega Evolution does not start a new run; Protect twice reads the last
turn's record, so a Protect chosen but not used does not count; their best hit and the damage of our
moves are `players::estimate` on the Battle's view of the two actives (their shown moves only), and
the mirror rule compares the forms the Battle shows.

The style pilots (`env/src/style/`: the core in `mod.rs`, the shared reads in `look.rs`, one
playbook per file) take options after `@`:
`pilot_stall@p_style=1.0,endgame=0,samples=2,seed=7,sets=fixed,oracle=1` (`p_style` 0..1, default
0.9; `endgame` 0 off, 1 or 2 turns of `lookahead`'s search when both sides have two or fewer left,
default 2; `samples` draws per pair in that search, default 4; `seed`; `sets`, `oracle` below). The
endgame search is their only costly part: 0.6 to 1.8 ms per decision on average with `endgame=2`
(depending on the style and on `sets`), under 0.012 ms with `endgame=0`; for comparison,
`lookahead@depth=1,worlds=1` takes about 0.36 ms and `lookahead@depth=2,worlds=1` about 2.3 ms.
Building a pool's usage table takes 0.4 ms for 430 teams and 1 ms for 2,310, once per pool. Pools
that fit them: `bench/data/pools/pilot_<style>.json` (picked from `tools/rig/data/teams.json` by
`tools/pools/style_pools.py`). `pilots_audit --a pilot_stall --b tower --games 2000` counts how
often each rule fires and checks what the rules promise; `--log FILE --log-games 5` writes games as
readable text.

Two options work on every built-in name (`sets::Derived`, `env/src/sets.rs`). With either, the
Player reads a filled-in copy of its Battle; what may be chosen still comes from the real Battle.
- `sets=pool`: the opponent's unrevealed moves (to four), item, ability, nature and stat points come
  from a usage table counted from the team pool in use, per species: its most common moves and its
  most common build. What the Battle has revealed always wins, and a revealed item or ability that
  differs from the common build drops it (a Mega form's own ability, shown since it Mega Evolved, is
  not the one it was brought with and drops nothing). Species the pool lacks keep the fixed rule.
  The table is static per pool (no belief updated from play) and built at run time from the pool
  `players_run --teams`, `BatchEnv` (`builtin_actions`, `act(opponent=)`) or `play_games(teams=)`
  uses; without a pool (a bare `builtin_player`, a live Session) the shipped pool's table is used.
  Default for the style pilots, off for every other name.
- `oracle=1`: the opponent's true brought sets (the game's truth, as `observe_tensors(oracle=...)`
  reveals them), where the caller has the truth: `players_run`, `builtin_actions`, `act(opponent=)`,
  and `play_games` and `BuiltinPlayer` on a `BatchEnv` Battle. Training only. Where there is no
  truth (a live Session, a Battle built by hand, `Game` views) it falls back silently to `sets`. Off
  by default.

Their rules, thresholds and sources are in each module's header under `players/src/` and
`env/src/lookahead.rs`. Team pools that fit the pilots are in `bench/data/pools/pilot_<style>.json`
(converted with `tools/pools/showdown_to_cg.py`); `players_run --teams-a FILE` gives player A its
own pool.

A Player of your own subclasses `cg.Player` and implements `teampreview(battle)` (three roster
indices, lead first) and `choose_move(battle)` (an action 0..10 from `battle.legal_actions()`);
`play_games` accepts it in place of a name. `env.observe_tensors()` returns every game's observation
for its pending seat and `env.labels()` the labels of the decisions the last `act` completed; both
are described in `contracts/MODEL.md` and in the docstrings of `champions_gym.obs` and
`champions_gym.env`.

The action space has 14 actions for every decision, the same for both players (`cg.N_ACTIONS`): 0-3
a move, 4-7 the same move with Mega Evolution, 8-10 a switch to the first, second or third pick
(rows 0-2 of the observation; the active one is never legal), 11-13 never legal. Team preview is not
an action: it is `teampreview` (a Player) or the env's `picker`. A seat locked into a move,
charging, recharging or left with Struggle only is not asked.

## Doubles

`cg.DoublesEnv(teams=None, games=1, seed=0, threads=1, max_steps=1000, strict_teams=False,
stop_on_unimplemented=True, ruleset="regmd-doubles", recent=None, since=None, per_seat=False,
picker=None)` runs N doubles games of Regulation M-D (Showdown `[Gen 9 Champions] VGC 2026 Reg M-D`:
bring 4 of 6, two leads, level 50, one Mega Evolution per side; `teams` None: `cg.DOUBLES_TEAMS`,
2,500 legal doubles teams of 256 species, all open team sheets from Showdown's M-D doubles games
with stat points chosen by `tools/pools/showdown_sheets.py`; the rig keeps its own 300 generated
teams for engine checks), with the same guarantees as `BatchEnv`: one pending decision per game,
seeded, the same games for any thread count, a finished game reported by `results()` and restarted
from the pool.

The built-in tower player against max damage, with the observation a model would read
(`docs/examples/doubles_quickstart.py`):

```python
import champions_gym as cg

env = cg.DoublesEnv(games=256, seed=1, threads=4)  # ruleset "regmd-doubles", the shipped 2,500-team pool
wins = done = 0
while done < 1000:
    seat, kind, pos = env.pending()  # who is asked: seat, 0 preview / 1 turn / 2 replace, 0 left / 1 right
    masks = env.masks()  # [256, 90] legal actions of each pending decision
    obs = env.observe()  # what a model would read (contracts/MODEL-DOUBLES.md)
    tower, max_damage = env.builtin_actions("tower"), env.builtin_actions("max_damage")
    actions = [tower[g] if seat[g] == 0 else max_damage[g] for g in range(env.games)]
    assert all(masks[g, actions[g]] for g in range(env.games))
    env.act(actions)
    r = env.results()  # games that ended in this act; they restart with new teams
    for g in range(env.games):
        if r.done[g]:
            done += 1
            wins += r.winner[g] == 0
print("tower vs max_damage: %d games, tower won %.1f%%" % (done, 100.0 * wins / done))
```

**Ruleset.** `ruleset` is a built-in name (`regmd-doubles`, compiled into the package) or the path
of a ruleset file; None only reads the teams. The pool's teams are checked against it (legal
species, moves, items and abilities, learnsets, clauses, stat points); a team that fails is dropped
and listed in `team_errors` (`strict_teams=True` refuses the pool instead), and battles start under
its PP changes. A singles ruleset is refused. A new regulation arrives as data: its ruleset file is
generated from the Showdown format and passed by path (or compiled in); `data/rulesets/README.md`
("How a new regulation is added") lists the steps and what still needs work by hand (new effects,
overrides other than PP).

**Decisions and masks.**

- `pending()` gives (seat, kind, position): kind 0 preview, 1 turn, 2 replace; position 0 left, 1
  right. A seat with two Pokémon to command is asked twice in a row, left first; seat 0's positions
  come before seat 1's. A position with nothing to decide (fainted with no replacement, locked into
  a move or recharging, the one choice a replace leaves) is filled by the environment.
- `masks()` is bool[N, 90]. Turn and replace use 45 actions: `m * 5 + t` move slot m at target t (t
  = 0..4: locations -2, -1, 0, +1, +2), 20..39 the same with Mega Evolution, 40..43 switch to
  brought slot 0..3, 44 pass; Struggle or a move outside the slots (recharge) is action 2. Preview
  uses all 90: `lead_pair * 6 + back_pair` (`cg.doubles_preview_picks`, `cg.doubles_preview_action`,
  `cg.doubles_describe_action`). The second position's mask already excludes the same switch target,
  a second Mega and a wrong number of switches. Masks follow Showdown's request: a hidden trap or
  Imprison is offered, then refused, and the seat is asked again (`counters()['refusals']`).
- `results()` adds `stop` to the singles fields: why a truncated game stopped (step cap, or an
  engine panic, error or effect not implemented, which end the game instead of the environment;
  `counters()['problems']`).
- `view(g, seat)` is what that seat knows, as a dict: its own side in full; the opponent's six
  species, the Pokémon seen, their moves, items and abilities as far as the game has shown them,
  form, HP percent, status, boosts, shown volatiles and positions; field, side and slot conditions
  with the turn they were seen to start; what each Pokémon did last turn. No belief tracking;
  unknown opposing stats use the fixed rule. `cg.doubles_twin_check()` checks it against twins that
  differ only in what the seat was not shown.

**Observation.** `observe()` gives every pending decision's observation as fixed-shape arrays,
defined by its own contract, `contracts/MODEL-DOUBLES.md` (separate from the singles `MODEL.md`):
Pokémon rows in roster order, ids, field, positions, last turn, the decision with the left
position's choice when the right one is asked (as the engine plays it: a locked move at its slot,
recharge as pass), and per-action damage estimates and move facts for the 45 turn actions.
`cg.doubles_obs_spec()` names every column and gives the contract version. `labels()` gives the
decision each `act` answered and whether the game refused it. An opposing Illusion user is shown as
the Pokémon it imitates.

**Built-in players** (`builtin_actions(name, seed=None)`, `cg.DOUBLES_BUILTIN_PLAYERS`), each from
its seat's view only:

- `random`: uniform over the mask.
- `max_damage`: per position the move and target with the highest estimated damage on the foes, with
  the doubles screen and spread modifiers; never a damaging move at its ally; Mega when offered;
  replacement by strongest attack; preview the four with the highest summed scores, the two best
  leading.
- `tower`: rules in order after the singles tower (`players/src/doubles/tower.rs`, DT-1..DT-15):
  Fake Out on the first turn out, Protect against expected lethal hits, KOs counting the partner's
  chosen damage, speed control, redirection, Helping Hand, Wide / Quick Guard, support, status and
  setup at high HP, else the best attack by expected damage share; preview and replacements by
  matchup.

Measured with `doubles_run` (20,000 games each, seats alternated): tower beats max_damage 57–58% and
random 99%; max_damage beats random 96%.

**Snapshots.** `snapshot(g)` and `fork(g, seed)` copy a game at its pending decision (any kind, a
seat's half-made choice included) as a `cg.DoublesSnapshot`; `restore(slot, game, seed=None)` puts
it into a slot whose game has not started, of this or another environment with the same settings and
teams. With `seed` None a snapshot plays on exactly as the original game given the same actions; a
seed draws all luck from then on from it.

**Per-seat mode.** Everything above describes the default per-position mode. `per_seat=True` selects
the per-seat mode of `docs/doubles-interface.md` (the interface the doubles network is built
against):

- One decision per seat. `pending()` gives (seat, kind): kind 1 turn or 2 replace, never 0. The
  action is a pair `left * 45 + right`, 0..2024, of the two positions' single actions above
  (`cg.doubles_pair(left, right)`, `cg.doubles_unpair(pair)`). The legal pairs come from the
  engine's true options: nothing is offered and then refused (`counters()['refusals']` stays 0). A
  seat is asked only when it has two or more legal pairs; a seat with one is filled, and a step in
  which no seat has a choice is played without asking. `legal_actions(g)` and
  `DoublesSnapshot.legal_actions()` give pair numbers; `builtin_actions(name)` gives each pending
  seat's pair.
- Team preview is answered by the environment: `picker` is a built-in player's name for both seats,
  or a pair of names (seat 0, seat 1); None means `"random"`. A game's first decision is on turn 1,
  and a game that ends before any decision is asked is counted in `counters()['unasked']` (and
  `'games'`) while the slot draws the next one. `picker` without `per_seat=True` is refused.
- `observe()` and `masks()` are per-position only and raise `CGError` here; the per-seat observation
  is `observe_open()` and the legal pairs `legal_actions(g)`. `labels()` gives the decision id
  answered (counted per game from 0) and refused 0.
- `observe_open(seat=None, out=None, threads=None)` gives the open (perfect-information) observation
  of `contracts/MODEL-DOUBLES-OPEN.md` (interface D2) as a `cg.DoublesOpenObs` of [N, ...] arrays:
  both team sheets in full, of the other side's four only those that have stood on the field,
  `context` (turn, replace at the end of a turn, replace in the middle of one), `actions` for both
  own positions and the seat's `pair_mask` [45, 45], with the batch entries `seat, kind, slot,
  episode, decision, turn, pending, has_decision`. `seat` None is each game's pending seat; 0 or 1
  that seat in every game, pending or not (`pending` 0). `out` from `cg.new_doubles_open_obs(N)` is
  written into. The same for any thread count; the call changes nothing in the environment.
  `cg.doubles_open_spec()` gives the arrays, columns, id columns, vocabularies, type and volatile
  orders and their `hash`; `cg.doubles_open_check(obs)` checks a batch against the contract and
  raises `CGError` naming the first array that fails. `snapshot`, `fork` and `restore` work as
  above; a save restores only into an environment of its own mode, in per-seat mode into a slot
  whose game has not been acted on since it started.
- `doubles_run --per-seat [--picker own|random]` plays the built-in players in this mode (`own`:
  each player answers its own seat's preview; two environments with the same seed, A in seat 0 in
  one and in seat 1 in the other). `doubles_seat_check --games N --seed S` plays random legal pairs,
  checks every seat decision's 2,025 pairs against the engine, and compares each game with the
  per-position mode fed the same picks and actions. A game kept after its end (the Rust-side
  `set_keep_end`, which the check tools use) gives `kind` 255 and zeros. After a `CGError` the
  contents of `out` are undefined. `doubles_open_twin --games N --seed S` plays each game beside
  three twins whose unseen back members of the other side are exchanged for ones it did not bring
  (both back slots, or one of them), and compares the checked seat's open observation at every
  decision until an exchanged member is seen; it also answers seat 0 with up to six legal pairs and
  compares seat 1's observation, and edits the other side's queued moves in a copy. Which members
  have entered it records itself from the rows played; every open view and observation must show
  exactly those as brought.
- `doubles_collect_speed` (Rust) and `bench/python/doubles_collect_speed.py` time a training
  collection with no network: each step `observe_open` of every game's pending seat into reused
  arrays, a random legal pair per game drawn from `pair_mask` (the same seeded draw in both, so both
  play the same games), `act` and `results()`. Each cell prints one `key=value` line (asked
  decisions, games per second, seconds for 9,000 games, time per decision and share of each section,
  bytes written, peak working set, machine load); `--sweep` runs a grid of games in flight and
  threads within `--max-minutes`. The Python tool's `--variant copy` adds a store's copy of every
  array and `gather` also the asked games' rows gathered for a network. The sections tile the
  counted loop by construction, so their shares add up to one by design; the draw runs on one thread
  and is the tool's own cost.
- `DoublesEnv.expand(pairs0, pairs1, seed)` (per-seat mode, `docs/doubles-interface.md` section 6.1)
  plays a table of candidate pairs: int32 [N, K0] and [N, K1], -1 padding, a row all -1 skips the
  game. Each (i, j) of a game at a turn becomes a cell of a `DoublesCells`, numbered by game, then
  i, then j: a copy of the game with the turn played with both pairs, stopped at its next asked
  decision (a replace, or the next turn) or finished. All cells of a game share the luck
  `doubles_cell_seed(seed, slot, episode, decision)` of the game's `observe_open` entries; a cell
  numbers its decisions as the game would have. The cells have `origin`, `done`, `winner`,
  `pending()`, `observe_open` (a finished cell all zero with `kind` 255), `act` (answer replaces; -1
  leaves a cell as it is) and `expand` one level deeper. The environment is unchanged; everything is
  checked before anything is played; the cells' memory is limited to 4 GiB a call. The cells are
  played on the environment's worker threads, the same cells for any thread count.
  `doubles_expand_check --games N --seed S` plays random games and expands every third turn decision
  with random candidate lists; it compares every cell with the same turn played by hand (the
  per-seat calls) and its first step with the bare engine, plays depth 2 the same way, and prints
  decisions by numbering case, cells by how they stopped and mismatches (exit 1 on any).
  `doubles_expand_speed` times the copy, the play and one seat's observation per cell for K x K
  tables (K = 4, 8, 16) and depth 2, with the bytes per cell.

**Exactness.** The doubles rules were checked against Showdown by replaying recorded Showdown
battles with every random event forced to Showdown's draw. Under Reg M-C, 4,637 doubles battles
replay identically (200 ladder-team and 400 doubles-pool battles, 37 scripted scenarios, held-out
batches of 1,000, 1,000 and 2,000 battles), as `tools/rig/results/doubles-heldout.md` records. Under
Reg M-D, 500 more battles on generated coverage teams (M-D's new Pokémon, items and Megas, Commander
teams among them) replay identically too. Six sets (2,137 battles) are kept, compressed, in
`tools/rig/data/doubles/`: the five Reg M-C sets that were kept (1,637 battles), recorded again
under Reg M-D with the same commands and seeds, and `tapes-regmd-pool` (500 battles). Every kept
tape replays identically. The other batches are made again by the commands in `doubles-heldout.md`;
the kept sets are listed in `tools/rig/data/doubles/README.md`. To rerun the kept sets: `python
tools/rig/doubles_unpack.py` (unpacks them into `target/`), then `cargo test --offline --release
--workspace` (the tape test replays them) or `./target/release/rig_doubles.exe target/doubles-<set>
--quiet` for one set. Exactness is claimed only for what the tapes cover.

**Not in doubles.**

- Live doubles play goes through `cg.DoublesSession` and its own contract,
  `contracts/LIVE-DOUBLES.md` (version 0.1); the singles `Battle`, live session and `LIVE.md` are
  not used for doubles.
- No lookahead player or style pilots for doubles. Trees (`DoublesEnv.expand`, `DoublesCells`) and
  snapshots with their own views (`DoublesSnapshot.view`, `.fork`) are above.
- No opponent labels in the doubles observation (the singles `opp_action`, `opp_prior` and truth
  labels).
- Propeller Tail, Dancer, Lunar Dance and Eject Pack are written after Showdown but not checked by
  any tape: no legal team in the tape sets holds them. Costar and Storm Drain come up in the
  `tapes-regmd-pool` set.

`./target/release/doubles_run.exe --a max_damage --b random --games 20000 --threads 16` prints a
one-line summary (win rates by seat, turns, truncations by cause, refusals, battles/s, decisions/s);
`--ruleset NAME|PATH|none` (default `regmd-doubles`) as in Python; `--per-seat [--picker
own|random]` plays the per-seat mode.

## Live play

`champions_gym.live.Session` plays a live battle for a controller, the program that reads the game
client and enters the orders (`contracts/LIVE.md`). It takes the controller's messages in order,
builds the Battle with the same Builder as training, and answers team preview with picks and each
decision request with an order.

Every argument is a keyword that a configuration can pass:

- `player` is a built-in name (`champions_gym.live.builtin_names()`: the eighteen of
  `cg.BUILTIN_PLAYERS`), a `"module:attr"` path to a class or factory (called with `player_args`, a
  dict), or any object with `choose_move(battle)` and optionally `teampreview(battle)` (three roster
  indices; it gets the same `Battle` as `cg.Player`). An unknown player fails when the Session is
  made.
- `fallback` is the built-in player that answers team preview when the player cannot (default
  "tower"; `fallback=None`: the first three roster indices). A preview request goes to the player
  first: a built-in player answers with its own `teampreview`; another Player's
  `teampreview(battle)` is asked, and the fallback answers only when the Player has no
  `teampreview`, raises in it, or returns picks that are not three different indices 0..5 (the
  failure is listed in `anomalies`).
- `seed` seeds the built-in players.
- `log_dir` keeps every message and reply as JSON lines per battle, closed at `battle_end`.

What a Session guarantees:

- **Bad input.** It never raises on bad input: it answers `{"error": ...}`.
- **Restart.** After a restart the controller sends the battle again with the picks in
  `battle_start.picks` and each answered request marked with the order the game took (`"played"`):
  the Player is not asked again (LIVE.md section 2, "Restart").
- **Threads.** A Session may be made on one thread and used from any other, one call at a time;
  calls from several threads at once wait for each other (a lock held for the whole call).
  `BatchEnv` may also be used from any thread, one call at a time; a call while another thread's
  call is under way raises `RuntimeError`.
- **Notes and status.** Every picks or order reply carries `notes.anomalies` and `notes.corrections`
  (running counts), and an order `lookahead` answered after a search also `notes.search` (what the
  search saw, LIVE.md section 3). The message `{"type": "status"}` is answered with what the Session
  holds (`Session.status()`; LIVE.md section 3), in process or over stdin and stdout.

```python
import json
from champions_gym.live import Session

s = Session(player="tower")    # or Session(player="mypkg.net:NetPlayer", player_args={"ckpt": "a.pt"})
for line in open("python/tests/data/live-phone-battle.jsonl", encoding="utf-8"):  # one recorded live battle
    reply = s.handle(json.loads(line))
    if reply: print(reply.get("picks") or reply["order"])
```

As a separate process: `python -m champions_gym.live --player tower [--player-args JSON] [--seed N]
[--log-dir D]` reads one message per line on stdin and writes one reply line per input line on
stdout (`null` when there is none).

## Neural player

`champions_gym.neural` puts a model behind the Player interface. The model supplies a small policy
(`decide(arrays, slots, battles)` returning scores over the 14 actions, or 11, an `info` dict naming
the contract and layout it was trained on, optionally `reset(slots)` and `observe(arrays, slots,
actions)` for a model with memory), and CG's shell does the rest: the arrays of
`cg.tensors(battle)`, the legal mask, argmax or seeded sampling, a built-in fallback when the policy
fails or is too slow, scores reused after a refused choice, a check of `info` against this build
when the player is made, a warm-up, and a JSON-lines decision log (`<log_dir>/<battle
tag>.neural.jsonl`). Under a Session it is told when a battle starts, is resent or ends, and is
shown every request answered without asking it, so a model with memory answers the same after a
restart; replies carry `notes.model` (fallback, ms, reused) and the `status` answer `player_status`
(LIVE.md section 3).

The controller selects it with `player: "champions_gym.neural:load"` and `player_args: {policy:
"pkg.mod:Factory", checkpoint: ..., device: "cpu"}`.

`champions_gym.neural.evaluate(policy, opponent="tower", games=2000)` plays the same choice code
over a `BatchEnv`. Team preview is never the model's: a NeuralPlayer's `teampreview` gives its
fallback player's picks, and `evaluate` uses the env's picker. Neither needs numpy or torch; the
policy may. The protocol, the guarantees, the log format and the checklist before a model plays live
are in `docs/neural-player.md`; an adapter for an external transformer policy is
`docs/examples/pcsa_former_policy.py`.

## Tuning lookahead with a scorer

`bench/python/tune_lookahead.py` plays `lookahead` option strings against each other in simulation
with one scorer for both (by default the live-play client's network, read from a checkout of that
client), so `depth`, `blend`, `rootkeep`, `keeptheirs`, `mass`, `keepours`, `keepswitches`, `worlds`
and `budget_ms` can be chosen by measured strength. Each team pair is played twice, seats and teams
swapped, with one battle seed; every config of a sweep plays the same pairs. One JSON line per game
is appended to `--out` (a rerun skips finished games), and a summary table (A's score with a 95%
interval over the pairs, ms per decision per side, decisions past the scaled live timeout,
fallbacks, the depth reached and the budget's cuts) goes to `<out>.summary.md` and `.summary.json`:

```
PY=/c/path/to/live-client/.venv/Scripts/python.exe  # an interpreter with torch; used read-only
bash tools/build/python-ext.sh $PY                          # this repo's extension for that interpreter
export PYTHONPATH="python;C:/path/to/live-client/src"
$PY bench/python/tune_lookahead.py compare --a pcsa+depth=2 --b pcsa --anchors --pairs 200 --budgets 4000 --out bench/results/d2.jsonl
$PY bench/python/tune_lookahead.py sweep --grid "blend=0.2,0.8;keeptheirs=2,4" --baseline pcsa --pairs 200 --budgets 4000 --out bench/results/sweep.jsonl
$PY bench/python/tune_lookahead.py summary --out bench/results/sweep.jsonl
```

The config name `pcsa` is the live-play client's player with the harness's `budget_ms` (`--budgets`,
a list plays each budget), `previewplayouts=0` and `previewms` (`--previewms`, 1500); `pcsa+K=V,...`
changes options; `tower`, `plain` (lookahead without a scorer) and `builtin:NAME` are anchors.
`--teams pcsa` uses the live-play client's teams file, `--pcsa-files` its `builds=`/`brings=` files,
`--scorer material` CG's toy scorer (no torch). It runs `--workers` processes (default 2) of
`--torch-threads` (default 1) at below-normal priority; even so, running it beside a live session
slows the live session down. Every scorer player it builds gets `threads=1` (and the workers
`CG_LOOKAHEAD_THREADS=1`): players run side by side must not build their positions on several
threads each (`contracts/SCORER.md`). A small budget reaches less depth than live play, so results
may not transfer.

`rewardmix` is tuned the same way, e.g. `sweep --grid "rewardmix=0,0.1,0.2,0.3"`: it adds no
position, so the budget reaches the same depth at every W, and only the values change (from depth 3
also which root actions are searched deeper). Each decision's notes say which part decided
(`score_scorer` and `score_reward` per action); a W that helps in replays of lost live battles
should still be checked here against W = 0, since the reward alone is known to err (`CHANGELOG.md`).

## Contracts

The contracts are the normative definitions of CG's interfaces; where this guide and a contract
differ, the contract is right.

- [`contracts/MODEL.md`](../contracts/MODEL.md): the singles observation, the action space and the
  labels: everything a model needs.
- [`contracts/LIVE.md`](../contracts/LIVE.md): the battle-log events a Battle is built from, in
  training (emitted by the engine) and live (sent by a controller), and the Session's replies.
- [`contracts/SCORER.md`](../contracts/SCORER.md): what `lookahead` asks a caller's scorer and what
  the scorer returns.
- [`contracts/MODEL-DOUBLES.md`](../contracts/MODEL-DOUBLES.md),
  [`contracts/MODEL-DOUBLES-OPEN.md`](../contracts/MODEL-DOUBLES-OPEN.md): the doubles observations,
  per position and per seat (open).
- [`contracts/LIVE-DOUBLES.md`](../contracts/LIVE-DOUBLES.md): the messages and replies of a live
  doubles session (`cg.DoublesSession`).

## Tests

```
source tools/build/env.sh
cargo test --offline --release --workspace
for t in python/tests/*.py; do PYTHONPATH=python "/c/Program Files/Python312/python.exe" $t; done
```

The Python tests also run under pytest and need no numpy. Against an installed wheel, run them from
a virtual environment without `PYTHONPATH`. They include 100,000 random decisions all inside the
legal mask, same seed giving the same games for any thread count, and enumerated outcomes summing to
one.

Longer checks (the built-in players with every Battle checked against the engine's state; numbers
are printed as counters that must be zero):

```
./target/release/players_run.exe --a tower --b max_damage --games 20000 --seed 5512 --threads 8 --cap 300
```

## Speed

Singles, measured on a 24-thread x86-64 CPU with 4,096 games in one `BatchEnv`, through Python:

| Threads | Decisions/s without observations | Decisions/s with observations |
|---|---|---|
| 1 | 81,000 | 41,000 |
| 24 | 484,000 | 353,000 |

## Layout

| Path | What |
|---|---|
| `engine/` | Rust: the rules, the battle state, the outcome source, the generated data tables |
| `battle/` | Rust: the Battle and its builder from events; legal actions from a Battle |
| `emit/` | Rust: turns the engine's log rows into each seat's events |
| `players/` | Rust: the scripted singles players (random, max damage, tower, best matchup, disciplined, endgame and the four strategy pilots in `pilots.rs`) and the shared damage estimate; `players/src/doubles/` the doubles random, max damage and tower |
| `obs/` | Rust: the observation and the learnset table |
| `env/` | Rust: the batched environment, labels, outcome enumeration, team pool; the `lookahead` player (`lookahead.rs`, `lookahead/`), the seven style pilots (`style/`), the doubles environment (`doubles/`) and the by-name registry of every built-in (`env/src/builtin.rs`) |
| `bindings/` | Rust + pyo3: the `_cg` extension |
| `python/champions_gym/` | the Python package; `data/teams.json` is the shipped singles pool of 3,356 teams, all legal in Reg M-D: 780 undated teams (Reg M-C ladder teams, then 11 teams adapted from published doubles team sheets that hold the pool's only builds of three species, a published rental team and ladder opponent teams whose members never seen in battle carry builds of their species drawn in proportion to how often each was seen), 2,550 dated Reg M-D ladder teams of 4 to 29 Dec 2026 from the live-play client with build alternatives and brings, and 26 dated op.gg teams of 2 to 7 Dec 2026 at weight 3 (provenance in `data/pool-sources/`); `data/teams_doubles.json` is the shipped doubles pool of 2,500 open team sheets |
| `python/tests/` | Python tests |
| `bench/` | benchmarks and long checks, with recorded results |
| `rig/`, `tools/` | development only: the Showdown comparison rig, data generators, build scripts |
| `data/` | generated game data and the pinned Showdown commit |
| `contracts/` | the model, scorer and live contracts |
| `docs/` | this guide, design documents and examples |
| `PROJECT.md` | the project's goals, decisions and status |
| `CHANGELOG.md` | what each version changed |
