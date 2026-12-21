# Champions Gym

Champions Gym (CG, Python package `champions_gym`) is a simulator of Pokémon Champions ranked
battles, singles and doubles, written in Rust. It comes with a batched Python environment for
reinforcement learning, observation encoders, built-in and search players, and a live-play interface
for both formats.

- **Singles:** Showdown's `[Gen 9 Champions] BSS Reg M-D`: bring 3 of 6, level 50, Mega Evolution,
  Item Clause.
- **Doubles:** Showdown's `[Gen 9 Champions] VGC 2026 Reg M-D`: bring 4 of 6, two Pokémon active per
  side.

Every random event goes through one outcome source, so a game is reproducible from a seed and can be
forked. In singles, a step can also list every possible outcome with its probability.

## Features

- **Rules engine.** The full rules of both formats for every legal Pokémon, move, item and ability
  of Regulation M-D: 414 species, 525 moves, 178 items, 317 abilities and 88 Mega Evolutions. The
  battle state is one plain value of about 3.3 KB that can be copied to fork a game.
- **Batched environment.** `cg.BatchEnv` (singles) and `cg.DoublesEnv` (doubles) step N games
  together with strict turn-taking, legal-action masks, results, snapshot, fork and restore. Worker
  threads are optional, and a seed gives the same games for any thread count.
- **Observations and labels.** Fixed-shape arrays per decision, defined by versioned contracts. A
  player's view holds only what the game has shown that player; an oracle fill with the opponent's
  true sets is available for training.
- **Built-in players.** Eighteen singles players usable by name as opponents (`cg.BUILTIN_PLAYERS`):
  `random`, `max_damage`, `tower`, scripted heuristic players, style pilots, and `lookahead`, a
  search player that plays turns ahead on the engine in several guesses of the opponent's hidden
  team. Doubles has `random`, `max_damage` and `tower`.
- **Search tools.** Outcome enumeration and sampling on forked games in singles (`cg.Game`), tables
  of candidate actions in doubles (`DoublesEnv.expand`), and a scorer interface that lets a caller's
  value model drive `lookahead`.
- **Live play.** `champions_gym.live.Session` (singles) and `cg.DoublesSession` (doubles) build the
  same player's view from a controller's battle-log messages and answer each request with an order.
  `champions_gym.neural` puts a trained model behind the same interface.
- **Team pools.** A shipped singles pool of 2,204 teams and a doubles pool of 2,500 teams, with date
  filters, draw weights, build alternatives and recorded brings.

## Status and supported platform

Version 1.0.0 is the first official release.

- **Prebuilt wheel:** Windows x64, CPython 3.12 (`champions_gym-1.0.0-cp312-cp312-win_amd64.whl`).
  This is the only platform that is built and tested.
- **From source:** needs Windows x64, the Rust `x86_64-pc-windows-gnu` toolchain, llvm-mingw and Git
  Bash. The exact requirements and the build commands are in [docs/guide.md](docs/guide.md)
  ("Requirements" and "Build").
- **Dependencies:** the wheel has no required Python dependency; numpy is optional.
- **Accuracy:** the rules are written from Pokémon Showdown's `champions` mod and compared with it
  by the development rig under `tools/rig/`, which replays recorded Showdown battles with every
  random event forced to Showdown's draw. Where the game is known to differ from Showdown, the game's
  rule is followed; rules not yet confirmed in the game are listed in [PROJECT.md](PROJECT.md)
  section 12. What the doubles replays cover is stated in the guide ("Doubles", "Exactness").

## Installation

1. Download `champions_gym-1.0.0-cp312-cp312-win_amd64.whl` from the [releases
   page](https://github.com/grichland/poke-champions-gym/releases).
2. Install it into a new virtual environment (Git Bash shown):

   ```
   python -m venv cg-venv
   cg-venv/Scripts/python.exe -m pip install champions_gym-1.0.0-cp312-cp312-win_amd64.whl
   ```

3. Check the installation:

   ```
   cg-venv/Scripts/python.exe -c "import champions_gym as cg; print(cg.__version__)"
   ```

Using the wheel needs no Rust toolchain. To build the extension and the wheel yourself, follow
"Requirements" and "Build" in [docs/guide.md](docs/guide.md).

## Quick start

Two built-in players against each other:

```python
import champions_gym as cg

r = cg.play_games("tower", "max_damage", 2000, seed=7)
print("tower", r.wins[0], "max_damage", r.wins[1], "ties", r.ties, "truncated", r.truncated)
```

Your own actions in 64 singles games stepped together. Each `act` answers one pending decision per
game; a game that ends is reported once by `results()` and restarts with new teams:

```python
import random
import champions_gym as cg

env = cg.BatchEnv(cg.TEAMS, 64, seed=1)  # 64 games, teams drawn from the shipped pool
rng = random.Random(1)
wins = [0, 0]
while env.games_done < 500:
    masks = env.masks()  # [64, 14]: legal actions of each game's pending decision
    env.act([rng.choice([a for a in range(cg.N_ACTIONS) if masks[g, a]]) for g in range(env.games)])
    r = env.results()  # games that ended during this act
    for g in range(env.games):
        if r.done[g] and r.winner[g] >= 0:
            wins[r.winner[g]] += 1
print(env.games_done, "games,", env.decisions, "decisions, wins by seat", wins)
```

`env.observe_tensors()` returns the observation of every game's pending decision and `env.labels()`
the training labels of the decisions the last `act` completed. A doubles example is in
`docs/examples/doubles_quickstart.py`, and the guide's "Examples" and "Doubles" sections continue
from here.

## Documentation

| Document | Contents |
|---|---|
| [docs/guide.md](docs/guide.md) | The user guide: environments, team pools, observations, trees, every built-in player and option, doubles, live play, the neural player, tuning, tests and speed |
| [contracts/](contracts/) | The normative interface definitions: `MODEL.md` (singles observation, actions, labels), `MODEL-DOUBLES.md` and `MODEL-DOUBLES-OPEN.md` (doubles observations), `LIVE.md` and `LIVE-DOUBLES.md` (live-play messages), `SCORER.md` (the scorer interface of `lookahead`) |
| [PROJECT.md](PROJECT.md) | The project's goals, design decisions and status |
| [CHANGELOG.md](CHANGELOG.md) | What each version changed |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to build, test and propose a change |
| [SECURITY.md](SECURITY.md) | How to report a security problem |
| [docs/README.md](docs/README.md) | An index of the other documents under `docs/`: design documents and examples |

## Repository layout

| Path | Contents |
|---|---|
| `engine/` | Rust: the rules, the battle state, the outcome source, the generated data tables |
| `battle/` | Rust: the Battle (one player's view) and its builder from events; legal actions from a Battle |
| `emit/` | Rust: turns the engine's log rows into each seat's events |
| `players/` | Rust: the scripted players and the shared damage estimate |
| `obs/` | Rust: the observation encoders and the learnset table |
| `env/` | Rust: the batched environments, labels, outcome enumeration, team pools, the `lookahead` player, the style pilots and the registry of built-in players |
| `bindings/` | Rust and pyo3: the `_cg` extension module |
| `python/champions_gym/` | the Python package and the shipped team pools |
| `python/tests/` | Python tests |
| `bench/` | benchmarks and long-running checks |
| `rig/`, `tools/` | development only: the Showdown comparison rig, data generators, pool tools, build scripts |
| `data/` | generated game data, rulesets and the pinned Showdown commit |
| `contracts/`, `docs/` | documentation, as listed above |

## Versioning

This is version 1.0.0. `champions_gym.__version__` gives the version of an installed build, and
[CHANGELOG.md](CHANGELOG.md) lists what each version changed. Each contract under `contracts/`
carries its own version, separate from the package version; a model or controller should check the
contract version it was built against.

## Licence

Champions Gym is released under the MIT licence, copyright (c) 2026 grichland. The full text is in
[LICENSE](LICENSE).

## Third-party notices

The game data is generated from Pokémon Showdown's `champions` mod, and the rules were written from
its source. The compiled extension includes third-party Rust crates. Their licences, and the notice
for the team data, are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Pokémon Showdown is used only as a test reference
by the development tools under `tools/`; nothing in the engine or the package needs it at run time.

## Trademarks

Pokémon and Pokémon Champions are trademarks of Nintendo, Creatures Inc. and GAME FREAK inc. Champions
Gym is an unofficial project: it is not affiliated with, endorsed by or sponsored by Nintendo, Creatures
Inc., GAME FREAK inc. or The Pokémon Company, and it contains no game assets.
