# Changelog

All notable changes to Champions Gym (`champions_gym`) are listed here, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). `champions_gym.__version__` identifies a build.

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
