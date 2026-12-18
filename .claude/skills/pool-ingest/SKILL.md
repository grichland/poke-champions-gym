---
name: pool-ingest
description: Take pcsa's builds sweep into Champions Gym's shipped singles pool (python/champions_gym/data/teams.json), check it, release a wheel and hand the sha256 back to pcsa. Use when pcsa (or the owner) says a sweep or cg-pool export is ready, or when asked to update the pool's pcsa-ladder teams.
---

# Pool ingest (pcsa's builds sweep into CG's pool)

pcsa runs its `builds-sweep` skill after a day of ladder play (`<pcsa>\.claude\skills\builds-sweep\SKILL.md`,
step 9 is the hand-off to this one). CG takes the result into the shipped pool and releases. **Improve this
skill every run**: add what went wrong or worked under "Lessons", and change the steps when a lesson says to.

`<pcsa>` is the pcsa checkout next to this repo (`..\pcsa`). pcsa is read, never edited.

## Who decides what

- pcsa decides which teams and builds go in (its reviewed builds). CG does not second-guess a build; it only
  rejects what fails the ruleset check, and reports coherence warnings back to pcsa.
- CG owns weighting and selection (source weights live 5, op.gg 3, plain 1 since 0.9.0.dev15, `seenweight`,
  `recent`/`since`). Changing them is the owner's call, not part of an ingest.
- Build source priority (owner, 7 Dec): live sightings first, op.gg second, CG's original pool last.

## Inputs from pcsa

| File | What |
|---|---|
| `<pcsa>/network/trainer/data/seen_teams_o.json` | every `pcsa-ladder` team, O format: `id`, `date`, `source`, `battles`, `brings`, `team` of members `{species, builds, confirmed}` (build alternatives with shares). The full set, not a delta. |
| `<pcsa>/exports/cg-pool/YYYY-MM-DD.json` and `.md` | per-day export; the `.md` is the per-member provenance (what the battle confirmed, where the rest came from) |

## Steps

1. **Wait for the hand-off message** naming the pcsa commit. Note the commit in the README section (step 6).
2. **Check pcsa's files first**:
   `PYTHONPATH=python python tools/pools/check_export.py <pcsa>/exports/cg-pool/<days>.json` and
   `python tools/data/check_team.py <pcsa>/network/trainer/data/seen_teams_o.json --ruleset regmd-singles`.
   A rejected team goes back to pcsa with the reason; do not fix pcsa's builds here.
3. **Copy the provenance** (after step 4, with the tag map): each new `exports/cg-pool/YYYY-MM-DD.md` to `data/pool-sources/pcsa-ladder-YYYY-MM-DD.md`
   (replace a day already there with pcsa's newer one).
4. **Rebuild the ladder teams** in `python/champions_gym/data/teams.json`:
   - Keep every non-`pcsa-ladder` entry (plain lists, `opgg`) as it is and in order.
   - Replace all `pcsa-ladder` entries with pcsa's file, entries copied unchanged, in pcsa's order, in the ladder
     block's place (between the plain and the `opgg` teams).
   - Add `added`: the old value for an `id` already in the pool, today's date for a new one.
   - Both: `python tools/pools/ingest_ladder.py python/champions_gym/data/teams.json <pcsa>/network/trainer/data/seen_teams_o.json <today>`.
   - **Privacy**: pcsa's file has real battle ids, outcomes, our team name and rating; the pool keeps neutral tags
     (`b0001`...) and nulls. Run `tools/pools/neutral_battles.py` (old pool from `git show HEAD:...`, map in and
     out `C:/Users/grich/Data/cg-private/battle-map.json`, which holds real ids and never enters a repo), and put
     the same tags into the `.md` copies of step 3. Afterwards grep the pool and the `.md` copies for
     `2026\d{4}T\d{6}-` and `"win"`/`"loss"`: none may be left.
   - File format: a JSON array, one team per line, compact separators (`,` `:`), `ensure_ascii=False`, CRLF.
     Diff a few lines against the old file to be sure only the ladder block changed.
5. **Check the pool**: every team accepted by `champions_gym.check_teams` / `team_problems` with
   `ruleset="regmd-singles"`; count by source (plain, `pcsa-ladder`, `opgg`) and new / updated / dropped ladder
   ids. If the check flags plain teams with incoherent sets, list them for the owner before dropping any
   (0.9.0.dev17 dropped five, with the owner's OK).
6. **Docs**: a `CHANGELOG.md` section for the version (counts, pcsa commit, dates covered), and the pool counts
   in `README.md` (the `check_teams` example, "The shipped pool has N teams", the `data/teams.json` row of the
   layout table). Bench logs committed under `bench/results/` must be UTF-8 (PowerShell's `>` writes UTF-16).
7. **Release first, re-pin after** (owner's preference): bump `tools/build/wheel.py` `VERSION` and
   `python/champions_gym/__init__.py` `__version__`, build the wheel (every cargo or build script starts with
   `source tools/build/env.sh`; on this machine `tools/build/local.env` sets `LLVM_MINGW`), publish the GitHub
   release, copy the wheel into `dist/`, smoke-test it (version, team count, a few games, no refusals).
8. **Hand back to pcsa**: version, release URL, sha256, counts. pcsa installs it between battles when the owner
   says so; never mid-battle.
9. **Then re-pin** the tests that read the pool: `env/tests/world_quality.rs`, `memory.rs`, `world_shares.rs`,
   the `scorer_*` digests, `lookahead.rs`, `teams.rs`, `dated_teams.rs`, `request_o.rs`, `python/tests/test_rulesets.py` / `test_neural.py` and other Python team tests. Only
   expected values move; a test failing for another reason is a finding, not a re-pin. Commit on main, push.

Running cargo: one run at a time, `CARGO_BUILD_JOBS=3`, `--test-threads=2`, below-normal priority, at most
10 minutes a run, and keep the load low while pcsa plays on the phone. No phone or adb from this repo.

## Lessons

- 0.9.0.dev15 (7 Dec): first O-format ingest; `added` introduced so a team's join date is kept apart from `date`.
- 0.9.0.dev17 (9 Dec): 490 ladder teams (138 new, 4 updated) of the 7-9 Dec sweep, 1,385 in all. The new pool
  exposed test-design flaws (seat pairing, memory fit depending on threads, topped worlds), fixed in the tests
  after the release. Editing CRLF files with `sed -i` from Git Bash strips the CR (harmless: git stores LF),
  but a Python replace that assumes CRLF then fails; read the file's line endings first.
- 0.9.0.dev19 (9 Dec): `tools/build/env.sh` lost its machine default; set `LLVM_MINGW` in the ignored
  `tools/build/local.env`.
- 0.9.0.dev20 (11 Dec): the first ingest after the privacy pass; pcsa's export brought real battle ids back, so
  the tagging step was added. The op.gg teams sit after the ladder block, so the block is replaced in place.
  Also check plausibility, not only legality (owner, 11 Dec): odd spreads, a move, item or nature never seen on
  the species before, new species, builds at the 0.05 Mega floor; report them to pcsa, do not edit builds.
- 0.9.0.dev21 (14 Dec): the dev20 re-pin was left unfinished in the working tree (uncommitted test edits) when
  the next sweep came; finish and commit each re-pin before the next ingest. pcsa's session address changes:
  use ListAgents and send to the name `pcsa`.
- 0.9.0.dev21+leads3 (18 Dec): pcsa asked for a local wheel only (live ran leads2, built on dev20, so the
  dev21 pool never reached it). Branch `leads3` in `.claude/worktrees/leads`: merge main, ingest there, bump to
  `+leadsN`, build, no release. The sweep was uncommitted in pcsa (read in place); `seen_teams_o.json` was
  updated with the day files. Tag the `.md` copies from the same map after `neutral_battles.py`. A check_team
  warning was a real review error on pcsa's side (Timid Swords Dance Garchomp): keep reporting them.
