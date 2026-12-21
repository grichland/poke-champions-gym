# Third-party notices

Champions Gym is released under the MIT licence (`LICENSE`). This file lists the parts of the repository
and of the built package that come from, or are derived from, the work of others, with the notices their
licences require.

## Pokémon Showdown (game data and rules)

CG's game data (`data/`, `engine/src/sim/data/generated.rs`) is generated from Pokémon Showdown's
`champions` mod at commit `8a85dddf9860477b66a2fb5f42389b0469ec6599`
(https://github.com/smogon/pokemon-showdown), and CG's rules were written from its source.

```
The MIT License (MIT)

Copyright (c) 2011-2026 Guangcong Luo and other contributors http://pokemonshowdown.com/

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

The notice above covers every file derived from Pokémon Showdown:

| Files | What they hold | Made by |
|---|---|---|
| `engine/src/sim/data/generated.rs` | the engine tables: species, moves, items, abilities, conditions, natures, type chart | `tools/data/gen_sim_data.js` |
| `data/ids.json`, `data/species.json`, `data/moves.json`, `data/natures.json`, `data/SOURCE.json` | the id registry and the base data of every table row | `tools/data/gen_sim_data.js`, `tools/data/gen_data.js` |
| `data/rulesets/*.json` | the resolved rule table, legal ids and learnsets of each format | `tools/data/gen_ruleset.js` |
| `data/handlers.json` | hashes of Showdown's effect handler sources (no source text) | `tools/data/gen_sim_data.js` |
| `obs/src/learnsets.rs` | the learnset table of the observation | `tools/obs/gen_learnsets.py` |
| `engine/src/sim/` | battle rules written by reading Showdown's simulator source | hand-written |
| `tools/rig/data/`, `tools/rig/results/`, `tools/showdown-oracle/test/results/` | recorded battles, protocol log lines and reference values produced by running Showdown | the rig tools under `tools/rig/` and `tools/showdown-oracle/` |

The development tools under `tools/` (`tools/data`, `tools/rig`, `tools/showdown-oracle`, `tools/prob`)
load a separate Showdown checkout named by `SHOWDOWN_DIR`. No Showdown source file is stored in this
repository, and neither the engine nor the Python package needs Showdown at run time.

## Rust crates compiled into the extension (`_cg`)

| Crate | Version | Licence |
|---|---|---|
| pyo3 | 0.29.3 | MIT OR Apache-2.0 |
| pyo3-ffi | 0.29.3 | MIT OR Apache-2.0 |
| libc | 0.2.155 | MIT OR Apache-2.0 |
| once_cell | 1.21.4 | MIT OR Apache-2.0 |

The Rust standard library (MIT OR Apache-2.0) and llvm-mingw's compiler-rt and libunwind (Apache-2.0 WITH
LLVM-exception) are linked in as well.

## Rust crates used only while building

These crates are in `Cargo.lock` as procedural macros or build-script dependencies of pyo3. They run on
the build machine; their code is not linked into the extension.

| Crate | Version | Licence |
|---|---|---|
| pyo3-macros | 0.29.3 | MIT OR Apache-2.0 |
| pyo3-macros-backend | 0.29.3 | MIT OR Apache-2.0 |
| pyo3-build-config | 0.29.3 | MIT OR Apache-2.0 |
| proc-macro2 | 1.0.86 | MIT OR Apache-2.0 |
| quote | 1.0.45 | MIT OR Apache-2.0 |
| syn | 2.0.76 | MIT OR Apache-2.0 |
| heck | 0.5.0 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.12 | (MIT OR Apache-2.0) AND Unicode-DFS-2016 |
| target-lexicon | 0.13.5 | Apache-2.0 WITH LLVM-exception |

portable-atomic 1.15.0 (Apache-2.0 OR MIT) is also in `Cargo.lock`. pyo3 depends on it only for targets
without 64-bit atomics, so it is not compiled for the x86-64 builds this project ships.

The licences in both tables are the `license` fields of the crates' own `Cargo.toml` files at the listed
versions. Every other package in `Cargo.lock` is a crate of this workspace. The full licence texts ship
with each crate on crates.io.

## Team data

The team pools hold competitive team compositions (species, item, Ability, nature, moves, stat points).
They carry no player name, account, battle id or replay id.

| Data | Source |
|---|---|
| `opgg` teams of the singles pool (`python/champions_gym/data/teams.json`; provenance in `data/pool-sources/opgg-*.md`) | replica teams published at https://op.gg/pokemon-champions/replica-teams, read with `tools/pools/opgg_scrape.py` and converted with `tools/pools/opgg_convert.py` |
| `pcsa-ladder` teams of the singles pool (provenance in `data/pool-sources/pcsa-ladder-*.md`) and the fixture `env/tests/data/seen_teams_o.json` | observations of opposing teams in ranked ladder games of Pokémon Champions; parts a battle did not show are filled from ladder and usage data, as each provenance file records per member |
| undated teams of the singles pool and `tools/rig/data/teams.json` | ladder teams and observed ladder opponents, published doubles team sheets adapted to singles, and one published rental team (`data/rulesets/README.md`, "Team pools under Reg M-D") |
| the doubles pool (`python/champions_gym/data/teams_doubles.json`) | open team sheets of public Pokémon Showdown replays (https://replay.pokemonshowdown.com); stat points, which sheets do not show, come from Smogon's public usage statistics (https://www.smogon.com/stats/) or a written rule (`tools/pools/showdown_sheets.py`) |
| clean replay sets made by `tools/showdown/` | public Pokémon Showdown replays, with names, nicknames, chat and ids removed; the sets are kept outside the repository |

## Trademarks

Pokémon, Pokémon Champions and the names of Pokémon species, moves, items and Abilities are trademarks
of Nintendo, Creatures Inc. and GAME FREAK inc., and are used here only to describe the game the
simulator models. Champions Gym is an independent, unofficial project. It is not affiliated with,
endorsed by or sponsored by Nintendo, Creatures Inc., GAME FREAK inc. or The Pokémon Company, and it
contains no game assets. Pokémon Showdown, Smogon and OP.GG are the names of their respective owners
and are mentioned only to identify data sources.
