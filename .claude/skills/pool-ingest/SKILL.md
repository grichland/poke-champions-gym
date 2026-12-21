---
name: pool-ingest
description: Take the live-play client's reviewed builds export into Champions Gym's shipped singles pool (python/champions_gym/data/teams.json), check it, release a wheel and hand the sha256 back to the client. Use when a builds sweep or cg-pool export is ready, or when asked to update the pool's `pcsa-ladder` teams.
---

# Pool ingest (the live-play client's ladder teams into the shipped pool)

This is a maintainer procedure. The live-play client records the opposing teams it meets on the ranked
ladder, reviews their builds and exports them. Champions Gym (CG) takes each export into the shipped
singles pool as the teams whose `source` is `pcsa-ladder`, and releases a wheel. Keep this file current:
when a run shows a step to be wrong or incomplete, change the step and add the reason under "Notes".

`<client>` is the live-play client's checkout. It is read, never edited. `$CG_PRIVATE_DIR` is a private
directory outside every work tree; it holds the files that carry real battle ids and never enter a
repository.

## Who decides what

- The client decides which teams and builds go in. CG does not second-guess a reviewed build: it rejects
  only what fails the ruleset check, and reports coherence warnings back to the client.
- CG owns weighting and selection: the source weights (live sightings 5, `opgg` 3, a ladder team 1, undated teams 0.1 in the build table),
  `seenweight`, and `recent` / `since`. Changing them is not part of an ingest.
- Build sources rank in this order: live sightings first, op.gg second, the undated pool last.

## Inputs from the client

| File | Contents |
|---|---|
| `<client>/network/trainer/data/seen_teams_o.json` | every `pcsa-ladder` team in request O format: `id`, `date`, `source`, `battles`, `brings`, `team` of members `{species, builds, confirmed}` (build alternatives with shares). It is the full set, not a delta. |
| `<client>/exports/cg-pool/YYYY-MM-DD.json` and `.md` | the export of one day; the `.md` is the per-member provenance (what the battle confirmed and where the rest came from) |

## Steps

1. **Start from a named client commit.** The hand-off names the commit that holds the export; record it
   in the `CHANGELOG.md` entry (step 6). If the export is uncommitted, read it in place and say so in
   the entry.
2. **Check the client's files first:**
   `PYTHONPATH=python python tools/pools/check_export.py <client>/exports/cg-pool/<days>.json` and
   `python tools/data/check_team.py <client>/network/trainer/data/seen_teams_o.json --ruleset regmd-singles`.
   A rejected team goes back to the client with the reason. Do not repair the client's builds here.
   Check plausibility as well as legality: odd stat spreads, a move, item or nature never seen on the
   species before, a species new to the pool, builds at the 0.05 Mega share floor. Report these to the
   client; do not edit builds.
3. **Rebuild the ladder teams** in `python/champions_gym/data/teams.json`:
   `python tools/pools/ingest_ladder.py python/champions_gym/data/teams.json <client>/network/trainer/data/seen_teams_o.json <today>`.
   - Every entry that is not `pcsa-ladder` (undated lists, `opgg`) stays as it is and in order.
   - All `pcsa-ladder` entries are replaced by the client's file, copied unchanged and in its order, in
     the ladder block's place (between the undated and the `opgg` teams).
   - `added` is the old value for an `id` already in the pool and today's date for a new one, so the day
     a team joined the pool stays separate from its `date`.
4. **Remove private data.** The client's file holds real battle ids, outcomes, the client's own team
   name and rating. The pool keeps neutral tags (`b0001`, ...) and nulls. Run
   `python tools/pools/neutral_battles.py <pool before> python/champions_gym/data/teams.json $CG_PRIVATE_DIR/battle-map.json $CG_PRIVATE_DIR/battle-map.json`
   with the pool before the ingest taken from `git show HEAD:python/champions_gym/data/teams.json`. The
   map (real id to tag) holds real ids and stays in `$CG_PRIVATE_DIR`.
5. **Copy the provenance.** Copy each new `exports/cg-pool/YYYY-MM-DD.md` to
   `data/pool-sources/pcsa-ladder-YYYY-MM-DD.md`, replacing a day already there with the newer export,
   and replace its battle ids with the tags of the same map. Then search the pool and the `.md` copies
   for `2026\d{4}T\d{6}-` and for `"win"` / `"loss"`: nothing may be left.
6. **Check the pool.** Every team must be accepted by `champions_gym.check_teams` / `team_problems` with
   `ruleset="regmd-singles"`. Count the teams by source (undated, `pcsa-ladder`, `opgg`) and the new,
   updated and dropped ladder ids. If the check flags undated teams with incoherent sets, list them for
   the maintainer's decision before dropping any. Diff a few lines against the old file to confirm that
   only the ladder block changed. File format: a JSON array, one team per line, compact separators
   (`,` and `:`), `ensure_ascii=False`, CRLF.
7. **Update the documents:** a `CHANGELOG.md` section for the version (counts, client commit, dates
   covered) and the pool counts in `docs/guide.md` and `data/rulesets/README.md`. Logs committed under
   `bench/results/` must be UTF-8 (PowerShell's `>` writes UTF-16).
8. **Release, then re-pin.** Bump `VERSION` in `tools/build/wheel.py` and `__version__` in
   `python/champions_gym/__init__.py`, build the wheel (every cargo command and build script starts with
   `source tools/build/env.sh`; the untracked `tools/build/local.env` may set `LLVM_MINGW`), publish the
   GitHub release, copy the wheel into `dist/` and smoke-test it: version, team count, a few games, no
   refused teams. When only a local wheel is wanted, do the same on a branch with a local version
   suffix and skip the release.
9. **Hand back to the client:** version, release URL, sha256 of the wheel, and the report of
   `PYTHONPATH=python python tools/pools/ingest_report.py --before <pool before> --out data/pool-sources/ingest-report.md`
   (counts, every ladder warning by team id, Choice items held with a status move, and the build
   table's item shares per species). Commit the report with the ingest and send the client its path. The client
   installs a new wheel between battles, never during one.
10. **Re-pin the tests that read the pool:** `env/tests/world_quality.rs`, `memory.rs`,
    `world_shares.rs`, the `scorer_*` digests, `lookahead.rs`, `teams.rs`, `dated_teams.rs`,
    `request_o.rs`, and the Python team tests (`python/tests/test_rulesets.py`, `test_neural.py` and the
    others that load the pool). Only expected values move. A test that fails for another reason is a
    finding, not a re-pin. Finish and commit the re-pin before the next ingest starts.

Run one cargo command at a time, with `CARGO_BUILD_JOBS=3` and `--test-threads=2` at below-normal
priority, so that a live-play session on the same machine is not slowed. This repository never drives a
device.

## Notes

- A team's `added` date is the day it joined the pool; `date` is the day it was seen.
- The `opgg` teams sit after the ladder block, so the block is replaced in place, not appended.
- A larger pool can expose tests that depend on pool order or size (seat pairing, a memory fit that
  depends on thread count). Fix the test design; do not weaken the check.
- Editing a CRLF file with `sed -i` from Git Bash strips the CR. Git stores LF, so the commit is
  unaffected, but a script that assumes CRLF then fails. Read a file's line endings before editing it.
- Tag the `.md` copies from the same map that `neutral_battles.py` wrote, after it has run.
- A `check_team.py` coherence warning can be a real review error in the export (for example a nature
  that lowers the only attacking stat of a set). Keep reporting them to the client.
