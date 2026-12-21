# Contributing to Champions Gym

This file describes how to build and test the project, the style its comments and documents follow, and
the rules a change must keep. `PROJECT.md` describes the design, `docs/guide.md` is the user manual, and
`contracts/*.md` are the interfaces other programs build against.

## Building

The supported build platform is Windows x64 with the `x86_64-pc-windows-gnu` Rust toolchain, llvm-mingw
as the C toolchain and linker, Python 3.12 and Git Bash. `docs/guide.md` ("Requirements") lists them in full.

Every cargo command and every build script runs in a shell that has sourced `tools/build/env.sh`:

```
source tools/build/env.sh
cargo build --offline --release --workspace
```

`env.sh` locates llvm-mingw from `LLVM_MINGW`, else from the untracked file `tools/build/local.env` (one
line, `LLVM_MINGW=/c/path/to/llvm-mingw`), else from `x86_64-w64-mingw32-clang` on `PATH`. It puts cargo
and llvm-mingw on `PATH`, points `RUSTFLAGS` and `RUSTDOCFLAGS` at a link shim in `target/linkshim`, and
sets `PYO3_PYTHON` when it is unset. A build made with another toolchain can link a different C
runtime, whose math functions round differently, and values that tests pin (for example the scorer
digests) then differ.

The commands use `--offline`. On a machine whose cargo cache is empty, run `cargo fetch` once with
network access.

| Script | What it does |
|---|---|
| `tools/build/env.sh` | prepares the shell for cargo; source it, do not execute it |
| `tools/build/python-ext.sh [PYTHON]` | builds the extension `_cg` for one Python interpreter and copies it into `python/champions_gym/`; afterwards `PYTHONPATH=python` imports the package from the source tree |
| `tools/build/wheel.py [OUT_DIR]` | assembles the wheel from `python/champions_gym` and the built extension (default `dist/`); run `python-ext.sh` first with the same Python |
| `tools/build/release.sh [PYTHON]` | builds the wheel for publishing into `dist/public/`, in `target/pub` with local paths remapped so that the extension holds no machine paths |

## Tests

```
source tools/build/env.sh
cargo test --offline --release --workspace
bash tools/build/python-ext.sh
for t in python/tests/*.py; do PYTHONPATH=python "$PYO3_PYTHON" "$t"; done
python -m pytest -p no:cacheprovider -q tools/showdown/tests
```

- The Rust tests cover the engine, the environment, the observation encoders, the players and the
  live-play state. Tests marked `#[ignore]` need external data and say which in their header.
- Each file in `python/tests/` runs as a plain script and under pytest. The tests need no numpy.
  `python/tests/run_tests.ps1` runs them from PowerShell.
- The tests under `tools/showdown/tests` need neither an engine build nor the network.
- The rig (`tools/rig/`, contract in `tools/rig/CONTRACT.md`) compares the engine with Pokémon Showdown
  battle by battle. It needs a Showdown checkout named by `SHOWDOWN_DIR` and Node; run it after any change
  to battle rules.

A change is ready when the whole workspace builds without warnings and every test above passes. A test
that pins a value (a digest, a count, a seed's outcome) is updated only when the change is meant to move
that value; say so in the commit message.

## Rules a change must keep

- **Determinism.** The same seed gives the same games for any thread count. Do not introduce
  iteration over unordered containers, wall-clock time or thread-dependent state into anything that
  affects play, observations or labels.
- **Ids are append-only.** A number in `data/ids.json` always means the same Showdown id
  (`data/README.md`). Never renumber, reuse or remove one.
- **Generated files are regenerated, not edited.** `engine/src/sim/data/generated.rs`, `data/*.json`,
  `data/rulesets/*.json`, `obs/src/layout.rs` and `obs/src/learnsets.rs` are written by the generators
  under `tools/data` and `tools/obs`. Change the generator or its input and rerun it.
- **Contracts change only with a version bump.** The files under `contracts/` fix what other programs
  send and receive: observation layouts, action spaces, message formats. Any change to what a contract
  specifies raises that contract's own version number in the same commit, is listed in `CHANGELOG.md`,
  and ships in a package release with a new `__version__` (`python/champions_gym/__init__.py`, and
  `VERSION` in `tools/build/wheel.py`). Wording fixes that change no behaviour do not need a bump.
  Code and contract must agree in every commit.
- **No personal data.** No player name, account, battle id, replay id, device identifier or personal
  file path enters the repository, in code, data, tests, logs or commit messages (`SECURITY.md`).
- **Line endings and encoding.** Keep each file's existing line endings; `.gitattributes` fixes them for
  sources and scripts. Text files are UTF-8.

## Style of comments and documents

Write for an engineer who knows Rust, Python and competitive Pokémon mechanics and has never seen this
project.

- Say what the thing is, what it guarantees, its units and ranges, and why a choice that is not obvious
  was made. Use the present tense, complete sentences and plain, precise words.
- Keep invariants, `// SAFETY:` notes, determinism guarantees, references to game mechanics and
  references to sections of `contracts/*.md`.
- Leave out development history: which version introduced something, what the code did before, dates of
  decisions, who asked for a change. `CHANGELOG.md` records what each version changed. A historical fact
  that is still needed to understand the code, such as a compatibility guarantee or a deliberately kept
  quirk, is stated as a present-tense fact.
- Do not justify code with measurements that the reader cannot reproduce. Name the test or the tool
  that checks the claim.
- Write unfinished work as a plain `TODO:` note that says what is missing.
- Use Showdown ids for species, moves, items and abilities in code and data (`garchompmegaz`,
  `focussash`) and the game's names in prose.
- Keep the spelling variety a file already uses. Wrap comment and prose lines at about 100 columns.

## Submitting a change

1. Branch from `main`. Keep one topic per pull request.
2. Build and run the tests above. For a change to battle rules, add or extend a test that fails without
   it and name the Showdown source the rule follows.
3. Update the documents the change touches: `docs/guide.md` for behaviour users see, the contract and its
   version for interface changes, `CHANGELOG.md` for everything a user of the package can observe.
4. Open the pull request with a description of what changes and how it was checked.

Report security problems as `SECURITY.md` describes, not in a public issue.
