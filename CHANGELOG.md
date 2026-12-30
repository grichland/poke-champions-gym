# Changelog

All notable changes to Champions Gym (`champions_gym`) are listed here, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). `champions_gym.__version__` identifies a build.

## [1.3.0] - 2026-12-29

### Changed

- **Pool: 3,356 teams** (2,550 `pcsa-ladder`, 780 plain, 26 `opgg`), all accepted under `regmd-singles`.
  - The ladder teams are the live-play client's export at its commit `b4637ec`, covering 4 to 29
    December: the teams met from 26 to 29 December (350 of the 365 new ids) and the client's builds
    clean of 29 December (incoherent builds, damage misfits and Item Clause clashes corrected). 365
    ladder ids are new, 140 have changed builds, 2,045 are unchanged and one is gone
    (`golisopod-heatran-hippowdon-latios-primarina-salamence`, dropped by the client). The plain and
    `opgg` teams are unchanged.
  - 34 ladder teams already in the pool were seen in further battles; their battles carry new neutral
    tags. The tags of the other 2,151 earlier teams are unchanged. Provenance for 4 to 29 December is
    replaced by the newer export where it changed.
  - Ruleset check: 369 coherence warnings on 247 teams (`data/pool-sources/ingest-report.md`). On ladder
    teams: 267 attacks with no investment (Gengar Timid with 10 or 12 SpA points, Staraptor Jolly with 3
    or 7 Atk points, Glalie Timid with 12 SpA points). None is a Choice item held with a status move.
- `lookahead` weighs builds by recency by default: decay=10 days (a team or sighting 3 days old counts
  74%, 10 days 37%, a month 5%); decay=0 restores the old weights.
- `lookahead` caps live sightings by default: seencap=3, a team counts at most 3 sightings per member,
  so one team met often cannot carry a build; seencap=0 removes the cap. decay=0 seencap=0 gives the
  1.2.0 table.
- The weighed build table is shared across `lookahead` players of a process (per pool, day and
  options) instead of being rebuilt by each player.
- `tools/pools/ingest_report.py` takes `--decay`, `--seencap` and `--day` (defaults 10, 3, today UTC);
  the new `tools/pools/build_shares.py` writes every build's weighted share for the top species
  (`data/pool-sources/build-shares.md`).
- The Rust crates carry version 1.3.0.

## [1.2.0] - 2026-12-26

### Changed

- **Pool: 2,992 teams** (2,186 `pcsa-ladder`, 780 plain, 26 `opgg`), all accepted under `regmd-singles`.
  - The ladder teams are the live-play client's export at its commit `cc22ca0`, covering 4 to 26
    December: the teams met from 18 to 26 December and builds corrected by the client's damage review.
    788 ladder ids are new, 49 have changed builds, 1,349 are unchanged and none is gone. The plain and
    `opgg` teams are unchanged.
  - 38 ladder teams already in the pool were seen in further battles; their battles carry new neutral
    tags. The tags of the other 1,360 earlier teams are unchanged.
  - Ruleset check: 309 coherence warnings on 215 teams (`data/pool-sources/ingest-report.md`). On ladder
    teams: 206 attacks with no investment (Gengar Timid with 10 or 12 SpA points, Staraptor Jolly with 3
    or 7 Atk points, Glalie Timid with 12 SpA points) and one nature lowering the only attacking stat
    (a Calm Empoleon build). None is a Choice item held with a status move.
- The Rust crates carry version 1.2.0.

## [1.1.0] - 2026-12-20

### Added

- **`lookahead@guessweight=G`** (0..1, default 1: no change): the factor on the build table's counts of a
  ladder team's member whose `confirmed` parts name no item, so that a member whose item a battle showed
  can count for more than one whose item is a guess. Items that never show themselves (Choice items,
  Assault Vest) are always guesses, so a low value moves the table toward items that reveal themselves.
- **`tools/pools/ingest_report.py`**: the report handed back after an ingest: counts, warnings by team
  id, Choice items held with a status move, and the build table's item shares per species.
  `data/pool-sources/ingest-report.md` is the report of the shipped pool.
- **`data/pool-sources/undated-origins.json`**: where each undated team of the shipped pool comes from,
  by index range.

### Changed

- The Rust crates carry version 1.1.0. The pool and every default are those of 1.0.1.

## [1.0.1] - 2026-12-20

### Changed

- **Pool: 2,204 teams** (1,398 `pcsa-ladder`, 780 plain, 26 `opgg`), all accepted under `regmd-singles`.
  - The ladder teams of 4 to 18 December are replaced by a corrected export. Items that no battle showed
    follow stated shares per species instead of earlier guesses, guessed status moves on Choice item
    builds are replaced by attacking moves, and no confirmed part changed. 66 ladder teams are new and 15
    are gone.
  - 89 undated teams that were adapted from doubles team sheets are removed: their items and moves came
    from doubles play. The 11 that hold the pool's only builds of Camerupt, Grumpig or Virizion stay.
- **Undated teams count 0.1 in `lookahead`'s build table** (1 before) when the pool also holds ladder
  teams, weighted teams or build alternatives, as the shipped pool does. What was met in play decides an
  unseen opponent's build; the undated teams remain a small prior and remain teams to play against.
  `plainweight=1` gives the old count. A pool of plain teams only is unchanged.
- Documents and source comments no longer carry development history, and the files that recorded it
  are removed from the repository.
- The Rust crates carry version 1.0.1.

### Known issues

- In one position found in the shipped pool's games, the observation's `opp_prior` leaves only entry 0
  live where the opponent then used a move. It affects a training label check, not the search. See
  `PROJECT.md`, section 13.

## [1.0.0] - 2026-12-19

The first official release.

- A simulator of Pokémon Champions ranked battles under Regulation M-D, singles and doubles, with a batched
  training environment, observation encoders, trees of games and built-in players (`docs/guide.md`).
- Live-play sessions for a phone controller, a search player (`lookahead`) with an optional scorer, and a
  shell that runs a model as a player. Their interfaces are the contracts under `contracts/`, each with its
  own version number (`contracts/README.md`).
- A shipped pool of 2,242 teams: 1,347 recorded on the ranked ladder (`pcsa-ladder`), 869 plain and 26
  published on op.gg (`opgg`).
- A Python package, `champions_gym`, built for Windows x64 with Python 3.12.
