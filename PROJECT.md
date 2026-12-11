# champions-gym: a standalone gym simulator for Pokémon Champions

The single document to read. Last updated 17 Nov 2026. The numbered list of every known difference between
the engine and the real rules is `gaps/INDEX.md`. Everything under `docs/investigation/` is evidence.

## 1. Goal

A standalone gym simulator for the Pokémon Champions game, Ranked Singles (Showdown format
`[Gen 9 Champions] BSS Reg M-D` since 2 Dec 2026, section 12; Reg M-C before: bring 3 of 6, level 50, Megas, Item Clause). A Rust engine that plays the
game by the real rules, with a Python gym interface on top. It began from poke-engine's code (commit
`f7b147f`); that code was replaced by a resolver written from Showdown's source and deleted on 18 Nov.

**First milestone:** tower vs max damage playing full games on the engine. A training plan is made after
that, separately.

Why: the bot's ladder strength is below the target tier. Training on Showdown plus
poke-env runs at about 12 games a second per machine. The strongest known bot in the format trained on about
330 million self-play games on a custom Rust engine.

## 2. What "standalone gym simulator" requires

| Id | Requirement |
|---|---|
| G1 | Self-contained. The repo builds and runs with nothing from `pcsa`, `research`, poke-env or Showdown present. Those are read during development as references only; nothing imports them. |
| G2 | The game's data (species, moves, items, abilities, Megas, type chart, legality) is generated once from Showdown's Champions data and committed in the repo. |
| G3 | Showdown is a development-time test reference only, kept in `tools/`, which the simulator does not depend on, and removable at the end. |
| G4 | A gym interface in Python: `reset`, `step`, observation, legal-action mask, reward, done; many battles per call; both seats, for self-play; and a single-agent form where the other seat is a built-in player. |
| G5 | Built-in players ship in the repo: random, max damage, tower. |
| G6 | Installable as a Python package (Rust core, Python bindings), with a README, its own tests, and the third-party notices that apply (see D17). |
| G7 | Laid out as a simulator: engine, bindings, Python package, tests, tools, docs. Investigation and audit files are development evidence under `docs/`. |

## 3. Decisions (the user's, 16 and 17 Nov)

| Id | Decision |
|---|---|
| D1 | The engine replaces both training and inference for `pcsa`. Showdown is eliminated by the end. |
| D2 | Until then Showdown is the reference: every rule is tested against it. Model evaluation happens on the engine, not on Showdown. |
| D3 | Damage is exact for the roll that is drawn or forced: one calculation per hit, not all 16 rolls. |
| D4 | Only two players are built: tower and max damage. No belief tracker and no guessing of hidden sets of any kind: no build catalogs, no probabilities over sets, no damage ranges. The simplest version. No other scripted players. Extended 19 Nov (user): seven more scripted players ported from pcsa and research on the same terms (a Battle only, CG's fixed rule for unknowns, no catalogs): `best_matchup_max_damage`, `disciplined`, `endgame`, `pilot_encore`, `pilot_weather`, `pilot_hazard`, `pilot_priority`. Round robin and latency: `bench/results/2026-11-19-ports-tables.txt`. Added 19 Nov (the training agent's request): `lookahead` and `lookahead2`, a one- or two-turn search on an engine State built from the player's own Battle by `from_battle`'s fixed rule plus placeholder moves from species data (no belief, no masks, no network), in `env/src/lookahead.rs` because it needs the environment; `env/src/builtin.rs` is now the by-name registry every entry point uses. Results against tower, max damage, disciplined and endgame: `bench/results/2026-11-19-lookahead-results.log` (depth 1 55.5 to 57.7%, depth 2 57.0 to 59.2%, 4,000 games each); speed `2026-11-19-lookahead-speed.txt`. Added 22 Nov (the training agent's request): seven style pilots (`env/src/style/`, `pilot_stall` to `pilot_trickroom`) on the same terms, with one exception by the user's decision of 22 Nov: they fill the opponent's unrevealed sets from a usage table counted at run time from the team pool in use (static per pool and species, no belief from play; option `sets=pool`, their default), and `sets=pool` and a training-only `oracle=1` (the game's truth where the caller has it) are available, off by default, on every other built-in name (`env/src/sets.rs`). Changed 2 Dec (owner's decision, Regulation M-D): `lookahead`'s 17-weight score is replaced by a simple reward (per Pokemon standing, HP fraction plus 10 x (share + (1 - share) x sqrt(HP)); +-100 for the game; a line scores the change over its turns, gains discounted per turn, then less the opposing active's strongest hit), the depth is free (1..6) with its own narrowing `width`, and `worlds=N` averages the search over N builds drawn per opposing Pokemon from a static table: the distinct sets of a builds file the caller gives, else of the pool in use, with counts, filtered by what the Battle revealed; changed 3 Dec (owner): the default is depth 2 with five worlds (`sets=` or `oracle=1` without `worlds`: one world). Changed 3 Dec (owner, 0.9.0.dev2): with Mega Evolution offered, each of our moves is searched both plain and with Mega Evolution (`megaonly=1`: the Mega variants only, as before; the pilots keep it). Nothing is learned or updated across games; the style pilots' endgame search takes the new score. Baselines and sweep: `bench/results/2026-12-02-lookahead-*`. Extended 3 Dec (owner): from 0.9.0.dev3 `lookahead`'s guesses of the opponent's hidden three and builds (its worlds, `env/src/worlds.rs`) stay through a battle and are meant to be checked against what the battle showed; the evidence for those checks is to live in CG. From 0.9.0.dev4 it does: the builder records facts in the Battle (`battle/src/facts.rs`, `facts_items.rs`, `speed.rs`) and `lookahead` excludes the builds they contradict (Choice lock, entry announcements, Leftovers, Life Orb, Rocky Helmet, turn order against speed, with a repair of nature and Speed points when no known build fits; owner, 4 Dec), each kind on only while it excludes the true build zero times in simulation (`bench/src/evidence_gate.rs`); and a caller's scorer may replace `lookahead`'s reward (`contracts/SCORER.md`). The observation and the training environment still hold no guesses. |
| D5 | Inputs are raw reads plus constant-time feature engineering (including damage). |
| D6 | No rule masks in this engine. From 0.9.0.dev3 the built-in `lookahead` player has optional rule masks (`rules=1` and single rules, `env/src/masks.rs`) at the owner's request, off by default; the training environment has none. |
| D7 | The players see their own side fully and only what the opponent has revealed; unknowns are filled by a fixed constant-time rule. |
| D8 | Unused code is deleted from the engine (generations 1 to 8, Terastallization, the tree search). |
| D9 | Compute is allowed on the desktop. The laptop is for the larger jobs (long test runs, benchmarks, anything heavy on cores or memory). |
| D10 | `pcsa` development is finished. No edits there. |
| D11 | Speed: report the measured result; the aim is above 10,000 battles a second (random play, one process; 12,282 was measured on 8 Nov). |
| D12 | First goal: tower vs max damage on the engine. Training is planned after that. |
| D13 | Differences from the real rules are found up front by the read audit, not by test-and-iterate. The audit is checked four ways before anything else moves (step 4). |
| D14 | Scope: every Pokémon legal in the format, in any legal build. |
| D17 | CG is the user's own code, published under the MIT licence (`LICENSE`). The finished repo contains no poke-engine code, so poke-engine's notice is not carried. Done 18 Nov: the old engine, its tests, the rig's old mode and its LICENSE file were deleted together (33 files, 68,576 lines) after a search confirmed nothing in the new code imports, includes or was generated from them. Showdown's MIT notice is a separate matter: CG's data is generated from Showdown, so that notice goes with CG if it is ever given to anyone. |
| D18 | Singles and doubles (user, 30 Nov; replaces "singles only" of 17 Nov). Doubles is built on the `doubles` branch; see section 9. |
| D16 | Terminology follows poke-env, and champions-gym is written CG (17 Nov). See "Terms" below. |
| D15 | The repo and package are named `champions-gym` (17 Nov). The folder was renamed from `poke-engine` on 18 Nov, and the engine crate is `cg-engine`. |

Not part of this project (own plans later): training on the simulator, following a battle from the phone,
team-preview playouts, removing Showdown and poke-env from `pcsa` and research.

## 4. Standing rules

- **Agents:** at most 5 at once. Sonnet or Haiku for reading, checking and verifying; Opus for writing code.
  An agent's claim is checked before it is accepted.
- **Findings and questions carry ids** that never change (see `gaps/INDEX.md`).
- **Machines:** small jobs on the desktop (builds, unit tests, data dumps, single-battle checks). Larger
  jobs on the laptop: `ssh -i ~/.ssh/id_ed25519 -o IdentitiesOnly=yes -o BatchMode=yes USER@LAPTOP_HOST`
  (Windows 11, 24 cores, 32 GB, RTX-class GPU; everything under `C:\Users\<name>\Code\pcsa`). Over ssh, write
  a script file, copy it and run the file; inline PowerShell breaks on quoting. No reboot or settings change
  on the laptop without asking.
- **Limits:** under 28 GB of memory per machine; benchmarks capped at 10 minutes; any task longer than a few
  seconds runs in its own visible PowerShell window with a log.
- **Processes:** check a process's full command line before stopping it; never stop one we did not start.
- **Keep** every generated result, log and test output. Commit early and often: files have vanished from
  this machine before.
- **Logs are UTF-8.** Never write a committed log with PowerShell's `Tee-Object` or `>` (they write UTF-16,
  which git treats as binary and text searches skip). In PowerShell use `| Out-File -Encoding utf8 log.txt`
  or `Set-Content -Encoding utf8`; in Git Bash use `| tee log.txt`. Before committing a log, replace the
  Windows account name in paths with `<name>` (`C:\Users\<name>\...`, `/c/Users/<name>/...`).
- **No model training** without the user's say.
- **Code:** short comments, no dated history in code. Finished side branches are merged and removed.
- **Our own code (D17):** new CG code is written from Showdown's source and the audit, never copied or
  adapted from poke-engine's code. foul-play is GPL-3.0: never copy from it either.
- **Ask first** before anything hard to undo or outward-facing (pushing, deleting outside this repo). Never
  open `.env` files. No phone or adb. `pcsa` is not edited.

## 5. Where things are

Everything is under `C:\Users\<name>\Code\pokemon_champions\`.

| Path | What |
|---|---|
| `champions-gym\` | this repo |
| `research\pcsa-rl\poke-engine-eval\` | the 8 Nov evaluation: poke-engine checkout at `f7b147f`, a working Windows Rust toolchain under `_dl`, a pyo3 extension, damage comparison outputs |
| `~\tools\pokemon-showdown\` | Showdown at commit `8a85dddf9` (2 Dec 2026), mod `champions`: the reference (until 2 Dec: `c0845f33d` under `pcsa\.tools\vendor\`) |
| `research\pcsa-rl\rl2\opponents\tower.py` | the tower player's rules today (Python, poke-env) |
| `pcsa\src\pcsa\players\max_damage.py` | the max-damage player's rules today |
| `research\pcsa-rl\rl2\sim_oracle.js` | in-process Showdown; starting point for the test recorder |
| Team G (audit test team) | Gholdengo, Garchomp (Mega Z), Golisopod (Mega), Primarina, Mamoswine, Cinderace |
| `docs\investigation\low-latency-recovered\` | the raw observation's code and column table: the specification of the gym's observation |

Target layout of this repo (folders are created when first needed):

```
README.md  PROJECT.md  Cargo.toml
engine/                 Rust: state, rules, turn resolution, outcome source, data tables
players/                Rust: random, max damage, tower, revealed-information view
bindings/               Rust + pyo3: batched env, arrays in and out
python/<package>/       gym interface, wrappers
data/                   generated game data + the pinned Showdown commit
tests/                  Rust and Python tests; regression cases
tools/showdown-oracle/  development only: recorder, comparer, data generator (Node)
gaps/                   the gap register
docs/investigation/     findings, coverage, audit, laptop, data-diff
bench/                  benchmarks and recorded results
```

## 6. Steps and status

| Step | What | Status |
|---|---|---|
| 1 | Record the decisions; one project document | done 17 Nov |
| 2 | Finish the read audit | done 17 Nov: 515 moves, 317 abilities, 166 items, 392 species, three mechanics slices; three rows the readers skipped were found by program and audited |
| 3 | Data comparison by program (every number, type and flag) | done 17 Nov (`data-diff/09-data-diff.md`): engine compiled and dumped; 23 moves, 6 Megas, 22 items and 1 ability have real data errors; the first read had found all but one (X4) |
| 4 | Check the audit four ways (below) | done 17 Nov (`docs/investigation/audit/completeness.md`): 657 used rows read twice; 3 real faults and about 14 details added (SR ids); every entry named by `pcsa`, by Showdown's handlers and by the descriptions has a row. Not done: the 10% sample of unused rows |
| 5 | Gap register: grouped by cause, sized, ranked by usage; shown to the user before code changes | done 17 Nov (`gaps/INDEX.md`, "Work list by cause": 30 groups W1 to W30 over 291 findings); waiting for the user's review |
| 6 | Set up the build: import at `f7b147f`, build on the desktop, toolchain to the laptop, speed baseline, take the upstream fixes, delete unused code | done 17 Nov: imported (commit 05c549a); builds on both machines; 956 engine tests pass; toolchain on the laptop under `C:\Users\<name>\Code\pcsa\tools\rust`; the four upstream pull requests read, none taken as a patch (X5 to X8 in the register); baseline about 22,600 battles/s on the desktop and 26,300 on the laptop, one process (`bench/results/`); generations 1 to 8, Tera branches and the tree search deleted with tests, benchmark counts and data dump unchanged |
| 7 | Test rig: Showdown recorder with forced outcomes, state snapshot, comparer, data check | built 17 Nov (`tools/rig/CONTRACT.md`, `tools/showdown-oracle/`, `rig/`, `tools/rig/driver.py`, `report.py`, `triage.py`). First run, 500 battles: 48.4% of steps exact, 29.1% damage only, 19.0% other, with the PP shortcut set aside. Triage: 69 causes already in the register, 12 missed (N1 to N13). Open: five rig faults from the triage, probabilities recorded but not compared, no driver timeout |
| 8 | Core rewrite: one outcome per turn, exact damage, turn pipeline and end-of-turn order, statuses and field | running. Stage 1 done 17 Nov (`engine/src/sim/`): generated tables, copyable State (1,660 bytes), outcome source, turn skeleton, about 70 hook points. Plain battles: 3,000 battles, 64,510 steps, all identical to Showdown with outcomes forced; damage fixture 4,800 cases exact; about 27,900 battles/s. Stage 2 done 17 Nov: statuses, volatiles, 152 moves with their own rules, the end-of-turn order; 433 of 515 legal moves inside; 5,000 + 2,000 + 2,400 battles all identical, every pool move exercised at least 130 times; State 2,064 bytes; about 31,000 battles/s plain and 13,800 on stage-2 battles. Deferred: Skill Swap (needs abilities), Imprison (needs a "choice refused" reply). Stage 3 done 17 Nov (weather, terrain, rooms, screens, hazards, Wish, Future Sight, Revival Blessing): 492 of 515 moves inside; agent's runs 11,800 battles and the manager's fresh-seed check 5,000 battles (161,584 steps) all identical, 0 tape errors; 994 tests; State 2,240 bytes; about 28,700 battles/s plain, 13,100 stage-2, 11,300 stage-3 battles. Left for step 9: 14 moves that need items, 6 that need abilities, Skill Swap, Imprison. Stage 4 done 17 Nov (abilities): 300 of 318 abilities, the ability-changing moves, Imprison, refused choices in the rig; agent's runs 12,000 battles and the manager's fresh-seed check 5,400 battles (161,115 steps) all identical, 0 tape errors; 1,007 tests; State 2,464 bytes; 6 to 12% slower than stage 3 on the same pools. Stage 5 done 18 Nov (items, Mega Evolution, item moves, remaining abilities): 515 of 515 moves, 166 of 166 items, 82 Megas, 306 of 318 abilities (the 12 left are on no legal species); manager's fresh-seed check 15,100 battles all identical, of which 10,200 on the 430 real teams as written (213,748 steps), 0 tape errors, 0 unimplemented; 1,037 tests; State 2,608 bytes; about 4,300 battles/s on real teams on a busy desktop. Battle-log record done 18 Nov (`engine/src/sim/log.rs`, 37 row kinds, optional, under 1% cost): about 56,000 fresh battles with states and rows equal to Showdown's, 208 scripted battles identical. Old engine deleted 18 Nov (D17); 299 tests remain, all of the new code; the manager's check after the deletion: 2,500 battles and 208 scripted battles identical to Showdown with rows, 20,000 milestone games with every counter zero |
| 9 | Close the gaps in rank order | done 18 Nov as stages 4 and 5 of step 8: the new resolver was written from Showdown's source, so the register's gaps in the old engine no longer apply |
| 10 | The two players, the revealed-information view, the runner; **milestone** | done 18 Nov, on master (`emit/`, `battle/`, `players/`, `bench/src/players_run.rs`). Milestone reached on real teams with full rules: manager's check on new seeds, 100,000 tower vs max damage games, tower 50.5%, mean 6.0 turns, none unfinished, 200,000 of 200,000 Battles rebuilt from their events, about 24,000 battles/s on 24 threads with every check on. Tower 93.0% and max damage 92.5% against random. Over 295,200 games (real teams and 12 focused pools, 13.1M checked decisions) every counter is zero: Battle against State, legal choices, anomalies, prior-0 actions, truth labels, hidden-information replay. What the log cannot show is counted in named classes (opposing Illusion, unshown Regenerator, Natural Cure or trapping ability, and so on: `contracts/LIVE.md` section 7.8). Results: `bench/results/2026-11-18-rem-verify*.jsonl`, `2026-11-18-zero-target.jsonl` |
| 11 | The gym interface, packaging, standalone check | interface done 18 Nov, on master (`env/`, `obs/`, `bindings/`, `python/champions_gym`): BatchEnv with strict turn-taking, snapshot and fork, outcome enumeration, the observation of `contracts/MODEL.md` 0.5, labels, threaded stepping (`threads=`, same games for any count). Speed at 4,096 games (decisions/s, without and with observations): Rust 85k and 41k on 1 thread, 852k and 435k on 24; through Python 81k and 41k on 1 thread, 484k and 353k on 24. 1,262 Rust tests and 16 Python tests pass. Packaging done 18 Nov: `README.md` (every command and example run as written), `tools/build/wheel.py` writing `dist/champions_gym-0.1.0-cp312-cp312-win_amd64.whl` (2 MB, team pool inside, numpy optional), and the standalone check: a fresh clone outside the project folder built from scratch, the wheel alone installed in a new virtual environment, README examples, 16 Python tests, 100,096 random decisions all inside the mask, same seed same games. The build needs from outside the clone only the Rust toolchain, the cargo cache, llvm-mingw (still stored under `research`; set `LLVM_MINGW` once it is moved) and Python 3.12. Probability check done 18 Nov (`bench/src/prob_check.rs`, `tools/prob/`, results `bench/results/2026-11-18-prob-*`): 72 situations over 38 classes of random event, 200,000 seeded trials each against Showdown's source numbers, exact enumeration equal to the reference in all 72, Showdown's own measured frequencies (40,000 trials) agreeing on the 41 compared, all 515 moves' chance data equal, generator checks pass, 20,000 random whole games on each engine with no aggregate apart. Known limit: a tie when inserting an action among three or more tied positions takes the first position (`engine/src/sim/battle.rs:338`), believed unreachable in singles. To do: nothing Added 19 Nov: the live entry point `champions_gym.live.Session` (contracts/LIVE.md 0.7; replies to the controller in `docs/live-0.5-reply.md` and `docs/live-s8-reply.md`); training asks for a replacement before the turn's rows as the phone does (`replace_before_rows`, default on, user's decision LVA-1; MODEL.md 0.6); team errors reported, weighted team draw, batched built-in players; wheel 0.2.0. Manager's check: 388 Rust and 46 Python tests, 525,200 games across ten players and 12 pools with no unexplained counter, old order still identical game for game. |

**Step 4, the four checks.** Steps 5 onward wait for all four and for the user to see the result.

- **4a. Second read.** A different agent re-reads every row we use and every Team G row, plus about 10%
  of the rest weighted to MATCH and PLAIN. A slice with more than 10% disagreement is redone.
- **4b. Completeness against `pcsa`'s feature code.** Every volatile, status, stat stage, weather, terrain,
  room, side condition, damage special case, trapping source and battle-log message that `pcsa` knows must
  have engine code and an audit row. Sources: `rl_training/features_rows.py`, `features_field.py`,
  `features_moves.py`, `features_log.py`, `turns.py`, `battle/damage.py`, `belief/calc.py`,
  `battle/trapping.py`, `players/no_effect.py`, `players/disciplined.py`, `assets/game/battle_text.json`
  with `battle/log_patterns.py`, the recovered `features_ll.py`, and `tower.py`.
- **4c. Completeness against Showdown's handlers, by program.** Every handler on every legal move, item,
  ability and condition maps to an audit row.
- **4d. Completeness against the descriptions.** For every legal move, ability and item whose description
  states an effect, each stated effect points to engine logic (file and line) or is recorded as MISSING.
- Output: `docs/investigation/audit/completeness.md`; every NOT COVERED entry is audited before the register
  is built.

**Trees of games (user, 17 Nov: all four pieces).**
- Step 8: the whole battle state is one plain value that can be copied, with no pointers into shared
  structures, so a battle can be forked at any point for the cost of a small memory copy.
- Step 8: every random event goes through one outcome source with three kinds: seeded (play), forced (tests
  and "what if"), and enumerating (lists every outcome of an event with its probability).
- Step 11: `snapshot` and `fork` in the Python interface, each copy with its own seed or its own forced
  outcomes; and a call that returns every outcome of a step with its probability.
- A tree grown from the engine uses both real teams, so it is a training and analysis tool, not live play.
- Added 19 Nov (0.5.0): a Game carries each seat's Battle when asked (`fork(g, seed, views=True)`):
  `Game.battle(seat)`, `Game.tensors(seat)` and `game_tensors` give what `BatchEnv` would show that seat
  after the same actions and outcomes, kept lazily through steps, forced steps and outcome children
  (`env/src/views.rs`). `Game.sample` draws outcomes with the engine's probabilities; `Game.readout` reads
  HP, faints, statuses and actives. `Session.game` / `game_from_battle` build a Game from a live Battle
  plus the caller's guesses for the hidden opposing sets (`env/src/from_battle.rs`; CG checks the guesses,
  never samples them; `UNKNOWN` lists what the Battle cannot tell), so a tree can also start in live play.
  `BatchEnv.restore(slot, game, seed)` puts a `snapshot(g, views=True)` back into a slot whose game just
  ended, as an ordinary batch game with its own seed (`env::batch::SlotSave`, tests `env/tests/restore.rs`, `python/tests/test_restore.py`).
- Added 22 Nov (the training agent's request): an oracle observation for chosen seats, training only
  (`observe_tensors(oracle=...)`, `Game.tensors(seat, oracle=True)`, `game_tensors(..., oracle=...)`):
  the seat's Battle with the opponent's three brought sets revealed (moves, item, ability, nature and
  stat points) and the unchanged feature code run on it (`obs::reveal`, `obs::observe_oracle_into`). Off
  by default and bit-identical when off; MODEL.md, row order, mask, actions and labels unchanged; nothing
  kept. Definition and limits in README ("Oracle observation"); tests `env/tests/oracle.rs`,
  `python/tests/test_oracle.py`.

**Step 8 design.**
- A new turn resolver in `engine/src/sim/`, built beside the old one. The old resolver and its tests
  were deleted on 18 Nov once the new one passed the rig on full teams.
- It changes the state directly and plays one outcome, in Showdown's order of steps. Effects of moves,
  abilities, items and conditions attach at named points (Showdown's events: before the move, on base power,
  on hit, on damage, at end of turn, and so on), dispatched by id.
- All game data comes from tables generated from Showdown (`tools/data/`), not from the old hand-written
  move table.
- Built in stages, each passing the rig with forced outcomes before the next begins:
  1. Skeleton: action order, switches, plain attacks with exact damage, PP and Struggle, fainting and
     replacements, the win rule. Rig battles restricted to plain moves, no abilities, no items: every
     legal-action set and every state identical to Showdown's.
  2. Statuses, volatile conditions, the end-of-turn sequence.
  3. Field: weather, terrain, rooms, screens, hazards.
  4. Abilities and items at their proper points, in usage order (this is step 9).
- Speed is measured after every stage against the baseline.

**Step 8 notes.** Damage takes the roll as an input and computes one hit with Showdown's integer arithmetic;
`audit/mechanics-formulas.md` part A is the specification. The turn pipeline follows
`audit/mechanics-turn.md`; statuses and field effects follow `audit/mechanics-conditions.md`.

**Terms (D16).** CG uses poke-env's names for the same things, so that talking about CG and about today's
code needs no translation.

| Term | Meaning in CG | poke-env equivalent |
|---|---|---|
| State | The engine's full truth: both complete teams and the field. CG only; poke-env has no such thing because Showdown holds it | none (Showdown's server-side battle) |
| Battle | What one player knows of a battle: own team in full, and of the opponent only what has been revealed. Earlier notes call this a "view" | `Battle` |
| `battle.team`, `battle.opponent_team` | Own Pokémon; the opponent's as revealed | same |
| `battle.active_pokemon`, `battle.opponent_active_pokemon` | The two Pokémon on the field | same |
| `battle.available_moves`, `battle.available_switches` | What may be chosen now | same |
| `battle.force_switch`, `battle.can_mega_evolve`, `battle.trapped` | Decision flags | same |
| `battle.weather`, `battle.fields`, `battle.side_conditions`, `battle.opponent_side_conditions` | Field state | same |
| `battle.turn`, `battle.finished`, `battle.won` | Progress and result | same |
| Pokemon, Move | One Pokémon and one move as the player sees them (`species`, `current_hp_fraction`, `status`, `boosts`, `effects`, `moves`, `item`, `ability`, `types`; `base_power`, `type`, `category`, `current_pp`) | `Pokemon`, `Move` |
| Player | Something that chooses: `choose_move(battle)` and `teampreview(battle)` | `Player` |
| Order | A choice: a move (optionally with Mega Evolution) or a switch | `BattleOrder` |
| Effect, Status, Weather, Field, SideCondition | The enumerations of conditions | same names |

Where CG has something poke-env lacks, it gets a plain name of its own and is listed here.

**State and Battle (user, 17 Nov).** The engine holds the State and always needs two complete teams to run.
The model never sees the State. In training and in live play it sees a Battle, and the two must be 1:1, as
close as possible.

- **Definition.** A Battle holds exactly what the Pokémon Champions battle log tells a player, and nothing
  more, even where the engine knows more. So: no critical hits, a miss in the game's form, no Choice Scarf
  reveal, no Protect activation, the opponent's HP as a percentage, hit counts without a name. The list of
  what the game's log shows is the definition; it comes from the phone side (`pcsa/docs/quirks.md` and the
  controller's findings).
- **What the game shows, not what today's translator manages.** Rows the phone translator cannot map, and
  its inferences, are controller faults to fix, not something training imitates.
- **One builder.** A Battle is built from a stream of battle events by one builder. In training the engine
  emits those events from the State, limited to what the game's log shows. Live, the phone's log is turned
  into the same events. Players and the observation builder take a Battle, never the State.
- **The event format is CG's own.** It does not have to be Showdown's line format. Showdown-style lines are
  kept only where they are convenient (the readable text log, the controller's own regression tests); if
  they get in the way of 1:1 they are dropped.

**Step 10 notes.** Unknown opposing stats use one fixed rule (neutral nature, no stat points, no item). One
constant-time damage estimate is shared by both players. Tower's optional pivot-switch rule is left out
unless asked for. Milestone: 10,000 tower vs max damage games on the laptop with no crash and no illegal
state; report win rate, game length and battles a second.

**Step 11 decisions (user, 17 Nov).**
- Team preview is a function passed to the environment, so different ways of choosing the three can be
  tested. It receives both rosters as each side may see them and returns the picks, lead first. Built-in
  ones ship (random, max damage, a policy over the 60 ordered picks).
- Strict turn-taking: every step asks exactly one seat for one decision. The engine resolves the turn only
  when it has both, so the turn logic is the same whatever drives it. This is slower per call than asking
  both seats at once; the speed is reported.
- An optional text log of each battle in Showdown-like lines, off by default, so a game can be read.

**Observation features (reviewed 17 Nov).** The proposed feature list is
`C:\Users\<name>\Code\pokemon_champions\pcsa-former\features_proposed.csv`: 12 rows of 300 floats (all 87 volatile conditions kept, plus the seven additions from the CG review) and
10 ids, a field vector of 66, a last-turn vector of 17 with 4 ids, the 11-action mask, and a fixed learnset table.
It replaces the low-latency layout named elsewhere in this file (12 x 268, 7 ids, field 55) as the working
list. It is a proposal the user is still revising, not a frozen specification: CG's job is to be able to
produce every kind of feature in it quickly, and the final list is fixed before step 11's observation is
built.

Decided (user, 17 Nov):
- Ids use CG's own compact numbering (392 species, 515 moves, 166 items, 318 abilities, plus padding), not
  `pcsa`'s vocabulary. The model is trained fresh on CG.
- What a player may choose is worked out by one rule from the Battle, the same in training and live:
  disabled moves, locked-in moves, trapped, the action mask and the legal counts. It is never taken from the
  State's truth, and live it does not depend on reading the move list off the screen. If CG is trustworthy
  the move-check step is not needed.
- A choice the Battle allows but the game refuses (a switch while trapped by an ability not yet revealed)
  is handled as the game handles it: the choice is refused, the Battle learns why, and the player is asked
  again. CG does the same in training, so both sides see the same thing.
- Damage features are computed from the Battle only: revealed items and abilities, and species bounds.

Every feature in the list can be produced without belief, catalogs or search, in five ways:

| How | Features | What CG must have |
|---|---|---|
| Table lookup | types, base stats, move type, category, power, accuracy, priority, the three move-class flags, possible abilities, the ids, the learnset table | the generated tables; a learnset table (not generated yet); the id numbering the model uses |
| Direct read of the Battle | HP, status, stages, the eight volatiles, item and ability known or gone, active, Mega, brought, PP, field, side conditions and their elapsed turns | the Battle holds each one, updated as events arrive |
| Running counters | turns on field, was lead, biggest hit taken, moved first and second counts, entry count, the four tendency rates per side, the whole last-turn block | the Battle builder keeps them as events arrive; the log is never re-read |
| Bounds arithmetic | surely faster, surely slower | each species' lowest and highest possible speed, precomputed |
| Damage calculation | each move's mean and maximum damage and the two KO flags, and each row's incoming hit | one damage function over a Battle, using only revealed information and species bounds. Roughly 60 to 100 calculations per decision: the only costly part. Cached per attacker, move and defender, and recomputed only when one of them changes |

Speed is measured when it is built: decisions a second with and without the damage features.

**Step 11 notes.** Batched environment, N battles, arrays out (observation, legal mask, reward, done, acting
seat). Actions: 4 moves, 4 moves with Mega, 3 switches, plus the 60 preview picks. Observation: the raw
inputs (rows 12 x 268, ids 12 x 7, field 55, last turn 20 + 4 ids), only what the acting side has seen.
Reward: win or loss; per-faint shaping optional and off by default. Two-seat API and a Gymnasium-style
single-agent wrapper. Builds to a wheel.

## 7. What must pass

- **Audit:** every row covered (515 moves, 317 abilities, 166 items, 392 species); second read done with the
  disagreement rate per slice; `completeness.md` has no NOT COVERED entry.
- **Data:** the program diff against Showdown reports zero differences.
- **Rules:** on 10,000 random battles with Showdown's outcomes forced on the engine, every legal-action set
  and every turn's state is identical. A gap the tests find that the audit missed is counted as an audit
  miss.
- **Randomness:** each event class has Showdown's probabilities; the sampler passes a chi-square test.
- **Speed:** the 8 Nov benchmark rerun after steps 6, 8, 9 and 10, reported against the 10,000 a second aim.
- **Milestone:** the 10,000-game run, plus a sample of those games replayed turn by turn on Showdown.
- **Gym:** same seed, same battles; 100,000 random decisions all inside the legal mask with no error; the
  observation never contains anything the acting side has not seen.
- **Standalone:** a fresh clone on a machine with no `pcsa`, `research` or Showdown installs and runs the
  README example and the tests; no import of or path into them outside `tools/` and `docs/`.

## 8. Evidence index (`docs/investigation/`)

| Folder | What |
|---|---|
| `findings/` | one report per question: 01 engine internals, 02 format support, 04 what our code reads from poke-env and Showdown, 05 how to compare two engines, 07 licence and upstream, 08 the raw observation; `-check` files are the checker's results |
| `coverage/` | every legal species, move, item and ability with a `used` column: the audit's row lists |
| `audit/` | the engine read against Showdown row by row; `INSTRUCTIONS.md` is the readers' brief |
| `laptop/` | what can be built and run on the laptop, with the scripts and their outputs |
| `data-diff/` | the Showdown data dump script for step 3 |
| `low-latency-recovered/` | the raw observation's Python code, benchmark and column table |

Reports written on 16 Nov name the old locations (`C:\Users\<name>\Code\...`, `investigation\...`).


## 9. Doubles

Goal (user, 30 Nov): CG plays doubles on Regulation M-C (Showdown `[Gen 9 Champions] VGC 2026 Reg M-C`: bring 4 of
6, two leads, level 50, Item Clause, Species Clause, one Mega Evolution per side). A later regulation (M-D) adds
Pokémon and changes moves; it must arrive as data, not as engine work. (2 Dec: M-D arrived with new items, Abilities
and Commander, which needed engine work after all; section 12.)

### Decisions

| Id | Decision |
|---|---|
| DD1 | One engine. Singles is the same engine with one active position per side. Every singles test and the reference line (section 7) stay identical after every doubles change; a change that moves them is wrong. |
| DD2 | State: `active_n` (1 or 2 positions per side) and `team_n` (3 or 4 brought) are fields of the State, set at `start`. Arrays are sized for the larger case. A Pokémon is still `(side, team slot)`; its position is where it stands (0 = left, 1 = right). Volatiles, slot conditions and the boost view are per position and travel with the Pokémon (Ally Switch). |
| DD3 | Target locations are Showdown's: +1, +2 the foe's left and right positions, -1, -2 our own, 0 no target. A `Choice` is per position: move (index, Mega, target), switch (team slot), or pass. |
| DD4 | Random events keep going through `Outcomes` with contract keys, so a Showdown tape can be forced. Speed ties among more than two use Showdown's shuffle and its draw order. |
| DD5 | Showdown is the reference, as for singles: the rig is extended to doubles before rules are trusted. Exactness is claimed only for what the rig compared. |
| DD6 | The phone-log Battle (`battle/`, `emit/`, LIVE contract) stays singles. Doubles gets its own view of what a seat knows, built from the State and what the game has shown (moves used, items and abilities shown, forms, HP as the game shows it). No belief tracking, no rule masks. Following a doubles game on the phone is not in scope until doubles games are recorded. |
| DD7 | Doubles gym: a separate batched environment beside `BatchEnv`, same style (N games, strict turn-taking, seeded, threads give identical results). A seat with two Pokémon to command is asked twice in a row, left position first; the second mask already excludes what the first choice rules out (same switch target, second Mega). |
| DD8 | Doubles action layout, one number per decision. Turn and replace (45): `0..20` move slot m with target t as `m*5 + t`, where t = 0..4 means locations -2, -1, 0, +1, +2; `20..40` the same with Mega Evolution; `40..44` switch to brought slot 0..3; `44` pass. Preview (90): `lead_pair*6 + back_pair`, lead pair = one of the 15 unordered pairs of roster indices in ascending order, back pair = one of the 6 unordered pairs of the remaining four; leads stand in roster order. |
| DD9 | Doubles observation is a new contract (`contracts/MODEL-DOUBLES.md`), not an extension of MODEL.md. Singles models and the singles contract are untouched. |
| DD10 | Ruleset as data: what is legal (species, moves, items, abilities), the game type, team and bring sizes, level and clauses belong to a ruleset value, generated from a named Showdown format. Ids stay stable across rulesets (one table, a legal mask per ruleset) so models and tensors survive a regulation change. Only M-C is generated now. What a later regulation is: new ids appended to the tables, a new ruleset file, a rebuild; it then is the base table. Limit, not built: an older regulation stays playable beside it only while its differences are move PP (applied at the start of doubles battles); any other changed field (power, accuracy, stats), a changed handler body or a structure difference makes the loader refuse that older ruleset by name. Lifting it needs an override layer over the tables (one patched table set per ruleset, chosen when the environment is made), and the older regulation's tapes then replay against that set. New move effects and abilities always need engine code; the engine notes an effect it has no code for (doubles stops and counts the game, singles counts it). |
| DD11 | Built-in doubles players: random, max damage and a tower-style player first. |

### Steps and status

| Step | What | Status |
|---|---|---|
| DS1 | Engine state by position, singles identical | done (88a24e3): 431 tests, reference lines identical; State 2,608 -> 3,600 bytes |
| DS2 | Showdown oracle and rig for doubles | done: contract section 11, tapes (200 ladder, 400 doubles pool, 13 scenarios), moot draws, `rig_doubles` harness |
| DS3 | Doubles start, choices, requests, order of four, replacements | done (6cbce45): ladder tapes 195/200 identical to the end |
| DS4 | Targets, spread moves, screens, redirection | done (0038736): Follow Me, Rage Powder, Lightning Rod, Storm Drain, Stalwart, Dragon Darts, Ally Switch |
| DS5 | Doubles-only moves and abilities | done (0038736 to a2ebcbc). Never on a tape because Reg M-C has no legal holder: Costar, Propeller Tail, Storm Drain, Dancer, Lunar Dance, Eject Pack. Reg M-D gives Costar (Flamigo) and Storm Drain (Tatsugiri) holders |
| DS6 | Exactness against Showdown on random doubles battles | done: 4,637 battles replay identically with every random event forced, rows included (200 ladder, 400 doubles pool, 37 scenarios, held-out 1,000 + 1,000 + 2,000). First pass on battles never fitted to: 995/1,000 before any fix; after those fixes a second batch 1,000/1,000 and a third 1,997/2,000, since fixed (`tools/rig/results/doubles-heldout.md`). 1,637 tapes are committed and pinned by `rig/tests/doubles_tapes.rs` |
| DS7 | Doubles view, players, batched environment, observation, Python | done: `DoublesEnv` (45 turn actions, 90 preview actions, snapshot / fork / restore), the view with a paired-game check for hidden information (Illusion shown as its disguise), `random`, `max_damage`, `tower` (57.6% against `max_damage`, 98.8% against `random`, 20,000 games each), observation and `contracts/MODEL-DOUBLES.md` 0.2 (0.3 on 2 Dec: Commander's two volatile bits, section 12). Not built for doubles: the phone-log Battle, lookahead, pilots, opponent labels |
| DS8 | Ruleset as data (DD10) | generators, `data/ids.json`, `data/rulesets/` done (1129305); wired: id lookups survive appended rows, `env::ruleset::Ruleset` (Reg M-C built in until 2 Dec, Reg M-D since; others by path), team check in Rust agreeing with `check_team.py`, `ruleset=` on `BatchEnv` and `check_teams` (default none: teams only read) and `DoublesEnv` (default `regmc-doubles`, `regmd-doubles` since 2 Dec), move PP overrides at the start of doubles battles, counts follow the tables. By hand per regulation: overrides other than PP (refused), new effects, singles PP in the Battle (`data/rulesets/README.md`). A ruleset file is refused when its table hash differs from the compiled tables or when it lists a handler whose Showdown code changed and is not reviewed (`data/handlers.json`) |
| DS9 | Docs, contract, wheel | done: README section Doubles with `docs/examples/doubles_quickstart.py`, local wheel `0.8.0.dev0` installed into a clean environment and run. Not released |

Tape harness: `python tools/rig/doubles_unpack.py`, then `./target/release/rig_doubles.exe target/doubles-<set> --quiet`.
State 3,264 bytes (2,608 before doubles); the singles reference lines and speed are unchanged.
When a later regulation arrives it becomes the base table and older regulations carry the differences.

## 10. Training pipeline speed

Goal (user, 1 Dec): make the loop a training run drives (observe, tensors on the GPU, model, act) as fast
as it can be, starting from the observation-to-torch path, then the other costs it shows.

### Measured (1 Dec, laptop, 8 env threads, RTX 5070, torch 2.14.1+cu130)

`bench/python/torch_pipeline.py`; results `bench/results/2026-12-01-torch-pipeline*.jsonl`. Time added on
top of `observe_tensors` to have the model's input tensors on the GPU, with a stand-in network running each
step (`--model 4`):

| Games | Example adapter (`docs/examples/pcsa_former_policy.py`) | Pinned torch buffers, `out=` views | One pinned buffer, one copy |
|---|---|---|---|
| 1 | 141 µs | 88 µs | 67 µs |
| 256 | 1.29 ms | 0.48 ms | 0.41 ms |
| 4,096 | 11.8 ms | 3.0 ms | 3.0 ms |

- numpy itself costs nothing: Rust writes into the buffer and `torch.from_numpy` wraps it. The adapter's
  costs are new arrays every call (`out=None`, about 5 ms at 4,096) and eight copies from pageable memory
  (about 13 GB/s against 28.6 GB/s pinned).
- Rust writes as fast into torch-allocated or pinned memory as into numpy's (checked).
- The observation is about 15 KB a game, 94% of it `rows` (float32). Over 300k sampled rows: 88% zeros,
  241 of 300 columns only 0 or 1. float16 would be off by up to 4.9e-4; bfloat16 by up to 3.9e-3.
- These were taken with the 0.6 observation (12 rows of 300). Observation 0.7 (section 11) replaces it:
  6 rows of 309, field 86, last 45, mask 14, about 8.2 KB a game instead of about 15 KB, and binary columns can be
  −1 (missing), so TP5's uint8 copy would need int8. Models trained on 0.6 are refused.
- At 4,096 games one step of the loop was about 10 ms observing, 2.3 ms copying and 13 to 15 ms in `act`.
- **Benchmarking rule:** with the GPU idle the laptop drops its link to PCIe Gen2 x8 (about 4 GB/s; Gen5
  x8 under load, seen with `nvidia-smi`), so a 60 MB copy takes 15 to 18 ms instead of 2.3. Measure with a
  model running (`--model`) or the real network, never with the GPU idle.

### Steps and status

| Step | What | Status |
|---|---|---|
| TP1 | Benchmark of the observation-to-torch path; find where the time goes | done 1 Dec (above) |
| TP2 | Torch helper in the package: one pinned buffer for all twelve arrays of a `Tensors` (`rows`, `row_ids`, `field`, `last`, `last_ids`, `mask`, `opp_prior`, `opp_preview`, `opp_preview_seen`, `seat`, `kind`, `decision`), numpy views passed as `out=`, one copy, the device tensors as views of it. torch imported only when used; the package still runs without numpy or torch. Tests: same values as the numpy path, every shape and dtype, the batch and the one-Battle path. The example adapter and `contracts/MODEL.md` section 3 use it. Target: overhead at most 3.1 ms at 4,096 games and 70 µs at 1 | to do |
| TP3 | `act` at 4,096 games costs more than observing: profile it (Rust stepping, Python argument conversion, the action check, team redraws) | to do |
| TP4 | Observing: 7 to 10 µs a game on one thread; how much is the damage features (`damage=False`), thread scaling past 8, what the per-attacker cache saves | to do |
| TP5 | A smaller copy: binary columns of `rows` as uint8, rebuilt on the GPU (about 2.5x fewer bytes, exact), or float16 (2x, inexact). Changes what the bindings write and the model contract: the user decides (TPQ1) | waiting for TP2 |
| TP6 | Keep the CPU and GPU busy together: two halves of the batch in turn (one is observed and stepped while the model runs on the other), double buffers so a copy overlaps the next observe | to do |
| TP7 | Small batches and live play: Python overhead per call at one game (`tensors(battle)`, `Shell.decide`), what the 67 µs at one game is made of | to do |
| TP8 | Doubles (`DoublesEnv`, `contracts/MODEL-DOUBLES.md`): the same work once singles is done | to do |

Open question TPQ1: is the transfer format allowed to differ from the arrays of `contracts/MODEL.md` (a
compact copy rebuilt on the GPU), and is float16 acceptable for any of it?

## 11. Observation 0.7

Goal (user, 1 Dec): a singles observation for training with the opponent's real sets (perfect information
about sets, not the engine's full state), in two stages: stage 1 predicts the opponent's build from the
player's view, stage 2 scores both players' actions from the observation filled with a build. Contract:
`contracts/MODEL.md` 0.7. Doubles (`obs/src/doubles/`, `contracts/MODEL-DOUBLES.md`) is not changed.

### Decisions (the user's, 1 Dec)

OB7-n is the user's decision n of the 1 Dec record. Where a later decision or the build spec changed one,
the row says so.

| Id | Decision |
|---|---|
| OB7-1 | The new feature list replaces the old one; no second list beside it. |
| OB7-2 | "Perfect" means the opponent's sets are revealed (moves, item, ability, real stats) through the oracle path, not the full engine state. |
| OB7-3 | No averages: anything with varying outcomes is a min-max range. |
| OB7-4 | The range is the standard damage roll only: no critical hits, a miss is not an outcome; accuracy is its own column. |
| OB7-5 | Tendency rates (switch, protect, setup, attack) stay. |
| OB7-6 | Least incoming hit added to the matchup group (now F5-5.1; the interim F5-3.3 is retired). |
| OB7-7 | No Mega form states. |
| OB7-8 | A decision-type feature replaces `forced_switch` (made five-way by OB7-30). |
| OB7-9 | A replace decision shows the current state: `replace_before_rows` defaults to False. |
| OB7-10 | One layout, two fills: the player's view (`observe_into`), and the same filled from the opponent's sets (`observe_oracle_into`, `oracle=True`). Live play and `cg.tensors(battle)` keep working. |
| OB7-11 | Without the truth, a feature worked out from something not yet revealed is missing too, not estimated. |
| OB7-12 | Missing is −1 for floats, 0 for ids; empty rows and empty move slots stay all 0. |
| OB7-13 | Six Pokémon rows: our three brought, their three brought. `brought` goes. (Opponent action count superseded by OB7-33.) |
| OB7-14 | Team preview is not a model task: the environment answers it; no preview actions, mask or label. (Action count superseded by OB7-33.) |
| OB7-15 | A passed function picks the three: `BatchEnv(..., picker=...)`, one or one per seat; a `teampreview(battle)` callable or a built-in player's name. |
| OB7-16 | With no picker, a seeded random three. |
| OB7-17 | Multi-hit moves: min = lowest roll × fewest hits, max = highest roll × most hits (damage, KO flags, the two power columns). |
| OB7-18 | The sleep counter stays (F3-3: sleep turns lost, bad-poison turns). |
| OB7-19 | Accuracy becomes the real chance to hit now (`estimate::accuracy`). |
| OB7-20 | Dead columns go: the volatile bits nothing legal can set (27 by program, not 26), Mist (2), legal move and switch counts. |
| OB7-21 | Real move facts: priority, type and effectiveness as they are now (Prankster, Weather Ball, −ate abilities, ability immunities). |
| OB7-22 | One effective-speed column per Pokémon. |
| OB7-23 | One damage denominator: the defender's max HP; current HP enters only through the KO flags. |
| OB7-24 | Switch-in cost per Pokémon: entry-hazard HP loss and KO on entry. |
| OB7-25 | Two-hit KO flags on min and on max; no healing or residual damage between. |
| OB7-26 | Bench Pokémon keep their damage ranges in both directions. |
| OB7-27 | Turn order per move: first for sure, last for sure, against every move the opposing active has; −1 without the truth. |
| OB7-28 | Speed is tracked from everything in the state that affects it (Unburden, Slow Start, Protosynthesis / Quark Drive added); Stall, Mycelium Might, Quick Claw, Quick Draw and a possible opposing Mega in the order flags. |
| OB7-29 | The turn-order flags come twice per move slot: as is and with Mega Evolution. Move slots are 42 columns. |
| OB7-30 | Decision type is five-way (normal turn, own pivot, forced exit, Revival Blessing, fainted replacement) plus three flags (opponent yet to act, opponent replacing too, passes something on). Field 68. |
| OB7-31 | With the oracle, legal actions come from the engine (`rule="state"`); `trapped` reads the same options. Without it, and live, the player's view. |
| OB7-32 | Two stages: stage 1 predicts the build from the player's fill; stage 2 scores actions from the filled observation (its 14 × 14 matrix output superseded by OB7-45). |
| OB7-33 | One action space of 14 for both players: 4 moves, 4 with Mega, 3 switches, 3 never legal (supersedes 11 and 10). No Struggle entry. |
| OB7-34 | Switch entries 8–10 are that side's token rows; a forced opponent keeps one live column (its locked move's slot, else 0). We are never asked without a choice (`auto_locked` extended to Struggle). |
| OB7-35 | For stage 1: labels gain nature and stat points; new input of the opponent's six preview species with seen flags; the evidence columns (biggest hit taken, moved first / second counts) and the four last-turn "revealed" flags return. |
| OB7-36 | A predicted build is fed back through `opp_sets=` in the labels' format; revealed facts win; illegal or contradicting values fall back and are counted. |
| OB7-37 | A written stage-2 contract in `contracts/MODEL.md` 0.7 (section 10 there). |
| OB7-38 | Their switch-in cost (F10-x) in the player's fill is −1 until the truth (no rounding exception) (manager, 1 Dec). |
| OB7-39 | Addendum (user, 1 Dec: "make the implementation complete"): columns read from what the Battle already holds, appended at the end of each block so every earlier offset stays; still 0.7, no damage calculation added. New ids checked against the CSV's history, the committed MODEL.md and this section: only F6-3 was used before, and it returns with its 0.6 meaning and scale (entries /4, clip 1). |
| OB7-40 | Rows: F6-3 entries; F3-12 ability changed (active, read from the rows: the same in both fills); F3-13 grounded (`players::view::grounded`; a bench row as it would enter; theirs −1 until item and ability are known); F4-5 HP estimated, F4-6 PP uncertain; F3-14 the active's last move id as `row_ids[:, 7]`. |
| OB7-41 | Timers (active only, turns since it began): confusion /4, Disable /4, partial trap /5, and the other timed volatiles legal in Reg M-C over their dex duration: Yawn /2, Magnet Rise /5, Heal Block /2 (only Psychic Noise sets it), Throat Chop /2, Syrup Bomb /4, Uproar /3 (F9-1.3–11). Not added: Charge and Glaive Rush (no fixed duration), Lock-On and Electrify (not tracked by the Battle, one turn), a locked move (2–3 turns at random, shown by F3-5), Laser Focus, Embargo, Telekinesis (not legal); Perish and type changes stay in F3-5. |
| OB7-42 | Field: G1-2.3 the opposing active cannot switch out (−1 while a trap applies and their item or ability is not known); G1-8.1, G1-8.2 Mega left per side (theirs −1 while one could hold a stone not shown); G2-8.1–3 Gravity, Magic Room, Wonder Room elapsed; turns left over 8 of the weather (G9-4), terrain (G2-9) and each side's screens, Tailwind and Safeguard (G3-5.x, G3-6.x): 5, or 8 with the setter's rock, Terrain Extender or Light Clay (−1 while the setter's item is not known; with no setter recorded, the base duration). This takes up the "turns remaining for field conditions" not taken before. |
| OB7-43 | Last turn: per side 14 flags of how its action went (missed, failed, blocked by protection, hits /5, effectiveness super / resisted / immune, could not move asleep / frozen / paralysed / flinched / other, confusion self-hit, dragged in); never missing. |
| OB7-44 | Agreement with the engine, held by `env/tests/field_agreement.rs`: turns left, grounded and the opposing trap under the oracle. A replace asked before its turn's rows (the phone's order) sees the field at the turn's start, so turns left there are left out of the check. |
| OB7-45 | Stage 2 has two heads of 14 instead of a 14 × 14 matrix: `scores` (ours, required, label `own_action`) and `opp_scores` (the opponent's predicted action, optional, returned in `extras` and logged, label `opp_action`). A replace where the opponent has no action (`opp_action` the stand-in 0) is left out of the `opp_scores` loss (user, 1 Dec). |
| OB7-46 | The build stage 2 reads can come from any source, all through `opp_sets=` (or `oracle=True`): the simulator (real sets, training only), a model (stage 1), or a heuristic (training and live). Only the opponent's build comes from the source; the rest is the battle's own (user, 1 Dec). |

Not taken: a game built by `game_from_battle` giving the `oracle=True` observation; end-of-turn HP
change, full 3 × 3 matchups (turns remaining for field conditions, not taken at first, came with OB7-42).

### Sizes

| Array | 0.6 | 0.7 |
|---|---|---|
| `rows` | [12, 300] | [6, 309] (move slots 42 at 125 + 42·s; 295–308 the addendum) |
| `row_ids` | [12, 10] | [6, 8] |
| `field` | [66] | [86] |
| `last`, `last_ids` | [17], [4] | [45], [4] |
| `mask` | [11] + preview [60] | [14] |
| `opp_prior` | [13] | [14] |
| `opp_preview`, `opp_preview_seen` | none | [6], [6] |
| Actions | 71 (ours), 13 (theirs) | 14 for both |
| Features | 149 | 211 (38 can be −1; 150 and 27 before the addendum); F3-5 60 volatile bits instead of 87 |

### Measured (1 Dec, `obs/src/bin/obs_speed.rs`, one thread, 3,000 Battles × 40 rounds)

`bench/results/2026-12-01-final-obs-speed.jsonl` (final build). Per call:

| Fill | µs |
|---|---|
| player's fill | 2.53 |
| player's fill, no estimates | 1.04 |
| with the truth | 8.57 |
| with the truth, actives' damage only | 3.60 |
| with the truth, no estimates | 1.72 |
| `reveal` | 0.077 |

With the truth: actives about 1.9 µs, bench moves about 3.3, incoming on the bench about 1.7. In the
player's fill the estimates (move facts only) cost about 1.5. Through Python with 8 env threads and a
stand-in model on the GPU (`bench/results/2026-12-01-torch-pipeline-07.jsonl`, measured before the review
fixes): 4,096 games observe at about 272k decisions/s (0.6: about 176k); the single pinned copy adds about
2.3-2.6 ms a step.

Status: implemented 1 Dec, not committed. Final check (`bench/results/2026-12-01-final-verify.log`): the
workspace builds; 499 Rust tests pass (2 ignored); 153 Python tests pass. Agreement with the engine
(`env/tests/order_agreement.rs`, `env/tests/oracle.rs`): effective speed on 33,431 active rows and 93,435
speed pairs, 0 differences (the Battle cannot date an Unburden loss after a re-entry: the flags then use a
range); turn order over 233,253 move pairs and 10,395 Mega pairs, 377,300 engine forks, 0 contradictions;
decision type on 2,256 replace requests, 0 disagreements; oracle `opp_prior` 0 misses; true sets fed back as
`opp_sets` give the oracle arrays (except `opp_prior`) with 0 fallbacks. An independent review found 21
issues, 19 confirmed and fixed with tests. Named exceptions that remain: Illusion (shown as its disguise),
a revealed move outside the set (called or copied), an undated Unburden loss, the coarse item-exchange
rule for `opp_sets` fallbacks. Still asked although only one action is legal: a replace with one legal
switch, Revival Blessing with one fainted, a turn with a single legal action (the phone shows a screen for
these).

Addendum status (OB7-39 to OB7-44): implemented 1 Dec, not committed. Logs
`bench/results/2026-12-01-addendum-*.log`: the workspace builds; 511 Rust tests pass (2 ignored; new:
`obs/tests/addendum.rs` 9 protocol-row tests, `env/tests/field_agreement.rs` 3); 153 Python tests pass.
Agreement with the engine under the oracle (`addendum-agree1.log`, `addendum-agree2.log`): turns left on
4,516 weather, 1,979 terrain and 1,204 screen / Tailwind decisions (1,577 extended by an item), 0
differences (1,552 replaces asked before their turn's rows left out); grounded on 21,914 active rows (3,980
not grounded), 0 differences; the opposing trap on 10,132 turn requests (912 trapped; 98 with a locked
move left out), 0 differences. `obs_speed` after the addendum
(`bench/results/2026-12-01-addendum-obs-speed.jsonl`, this machine slower than at the final check: `reveal`
alone 0.09 µs against 0.077): player's fill 3.3 µs, without estimates 1.5, with the truth 10.1.

Addendum review: 5 reviewers, 7 findings, 6 confirmed and fixed with tests (a named confusion row taken
for a self-hit; turns left read from the setter's item as the effect began, `Timed.item` /
`SideCond.item`; an unknown start-time item gives −1; the opposing trap with our copied ability unknown;
stale sizes here). Not covered: `env/src/from_battle.rs::extended` still reads the setter's set item.
Manager's final check (`bench/results/2026-12-01-addendum-final-*.log`): the workspace builds; 514 Rust
tests pass (2 ignored); 153 Python tests pass; 76,800 played decisions with 0 violations of ranges, KO
implications, oracle −1, masks, rows or `opp_prior`; every difference between the two fills (807 values
in 176 opposing move slots) is a slot whose move differs, the named called- or copied-move exception.
Release check 2 Dec (`bench/results/2026-12-02-release-*.log`): the same numbers again on a clean build;
wheel `champions_gym-0.8.0.dev0-cp312-cp312-win_amd64.whl` (3.8 MB) installed alone into a new virtual
environment outside the repository and run: the README random-actions example (500 games), the oracle
tensors' shapes, and 200 games of tower against max_damage. Not released.
Stage 2 is two heads of 14 (OB7-45) over a build from any source (OB7-46).

## 12. Regulation M-D

Pokémon Champions 1.3.0 (2 Dec 2026) replaced Reg M-C with Reg M-D and patched every regulation. Plan, unknowns
and sources: `docs/reg-md-plan.md`. Branch `reg-md` (from `obs-0.7`). Showdown reference `8a85dddf9`.

### Decisions (the user's, 2 Dec)
| # | Decision |
|---|---|
| MD1 | The game wins over Showdown. Showdown is the data source and the differential reference; a known difference is a recorded override with its in-game source |
| MD2 | M-D replaces M-C completely: `regmd-singles` and `regmd-doubles` are the only built-in rulesets and the defaults; the M-C files are deleted (git history keeps them). Ids stay append-only |
| MD3 | Where the game's behaviour is unknown, follow Showdown and mark it `provisional (Showdown 8a85ddd)` in the code |
| MD4 | Commander is implemented in doubles; the generated M-D doubles pool includes Commander teams |
| MD5 | The 3 revived volatile bits fold into observation 0.7 (rows 312); doubles contract 0.3; wheel 0.9.0.dev0 |

### What changed
- **Data:** 32 species (392-423), 10 moves (516-525), 12 items (167-178) and Special Order appended; `regmd-*`:
  414 species, 319 team species, 88 Megas, 525 moves, 178 items, 317 abilities, 18,865 learnable pairs, no
  overrides, `changed_handlers` 0 after `--handlers record`. Generator fix: an ability a table species has is a
  row even when Showdown marks it nonstandard.
- **Engine:** Choice Band, Choice Specs, Assault Vest, Weakness Policy, Toxic Orb, Flame Orb, Adrenaline Orb,
  Mirror Herb; Special Order, Flash Fire (boost kept until switch-out), Stalwart (through Substitute), Toxic Boost
  2×, Battle Bond Greninja and its Mega; Conversion, Conversion 2, Crush Grip, Doodle, Dragon Energy, Order Up
  (Magma Storm, Thunder Cage, Mist Ball, Luster Purge need no code); Commander in doubles; Showdown fixes since
  `c0845f33d` (trapping immunity, Jaw Lock, Last Resort disabled while it would fail, Struggle recoil at 0
  damage). The rig found and fixed: Conversion 2 with one candidate type, No Retreat on a Ghost, Dragon Darts in
  singles, the speed order of after-move effects of a doubles spread hit, Battle Bond's second row.
- **Player's view and observation:** Assault Vest and Last Resort in the legal moves and `opp_prior`, spent and
  revealed items, Slow Start bit and Attack halving, Band/Specs/Vest/Toxic Boost in the estimate; observation
  0.7 rows 312 (magmastorm, thundercage, slowstart revived), vocabularies 425/526/180/320, layout hash
  `a55a9cda…bbbba3`; doubles observation 0.3 (`commanding`, `commanded`, rows 217).
- **Pools:** generated M-D coverage teams (430 singles, 300 doubles with 45 Commander teams) from Showdown's
  validator; every new species in 23-40 teams, every new item in 38-58; in 0.9.0.dev1 they moved to the rig
  (`tools/rig/data/coverage_teams.json`, `tools/rig/data/doubles/coverage_teams.json`). 0.9.0.dev1: the package
  ships one singles and one doubles pool. Singles, 874 teams: the 430 M-C teams with natures and stat points that
  contradicted their moves repaired (`tools/pools/repair_spreads.py`), then 100 teams adapted to singles from
  published M-D doubles team sheets, one published rental team and 343 ladder opponent teams from games played
  under Reg M-C (8 Nov to 1 Dec 2026), whose members never seen in battle carry builds of their species drawn in
  proportion to how often each was seen; `tools/rig/data/teams.json` keeps the 430 as they were. Doubles: 452 M-D
  open team sheets (`tools/pools/showdown_sheets.py`), since grown to 2,500 teams of 256 species, all open team
  sheets of public M-D games made the same way, the 452 first and unchanged; the rig keeps its 300 generated teams
  for engine checks.
- **Rig (`8a85dddf9`):** singles 10,000 battles over the old and new pools, stage 5 and focus 5, every step
  identical, rows included; 208 scripted scenarios identical; 2,137 doubles tapes in 6 sets (new
  `tapes-regmd-pool`, 500, Commander in 39) replay identically; probability check 78 situations pass, Rock
  Slide 95% / flinch 19% match Showdown.

### Provisional (follow Showdown, unconfirmed in the game)
Special Order on Mega Evolution (U1); Flash Fire kept after losing the ability; Commander's whole mechanic and
no effect in singles (U5); Order Up from a Mega Tatsugiri gives Attack; Weakness Policy used at +6/+6 (U11);
Adrenaline Orb used when Intimidate is blocked (U8); Choice Band/Specs by move category; Assault Vest by the
targeted stat; Greninja-Bond with ordinary legal sets (U2); Spiritomb's Psych Up (U3). Open: phone wording of
every new message (U7), the unlisted 1.3.0 bug fixes (U9).
Final check 2 Dec (`bench/results/2026-12-02-regmd-final-*.log`): the workspace builds; 605 Rust tests pass (2
ignored), the 2,137 doubles tapes replay identically; 155 Python tests pass (the draw-stream pins re-recorded: Rock
Slide's accuracy and the new rules change the games); wheel `champions_gym-0.9.0.dev0-cp312-cp312-win_amd64.whl`
(4.0 MB) installed alone into a new environment: 500 random games on the old pool, 502 on the generated M-D singles teams with 0
unimplemented effects, 4,144 doubles games on the generated M-D doubles teams with 0 problems, rows (6, 312) and doubles
rows (12, 217). Engine speed (`env_play`, alternating old and new builds twice): no difference beyond the
laptop's ±15% run-to-run drift. Not released.
