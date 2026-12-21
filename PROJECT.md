# Champions Gym: design and decisions

Champions Gym (CG) is a simulator of Pokémon Champions ranked battles with a batched training
environment, observation encoders, built-in players and live-play sessions. This document records the
project's goals, its architecture, the decisions that shape the code, its performance figures and the
work that is still open. Installation and the quick start are in `README.md`; the user manual is
`docs/guide.md`; changes by version are in `CHANGELOG.md`.

Ids in this document (G1, D4, DD8, TP5, OB7-12, MD3) and its section numbers are stable: code
comments and the contracts cite them. An id is never reused, so the numbering has gaps.

## 1. Goal

A standalone simulator of Pokémon Champions ranked battles that plays by the game's rules, fast
enough to train on, with one definition of what a player knows that is shared by training and live
play.

- **Singles:** Showdown format `[Gen 9 Champions] BSS Reg M-D`: bring 3 of 6, level 50, Mega
  Evolution, Item Clause.
- **Doubles:** Showdown format `[Gen 9 Champions] VGC 2026 Reg M-D`: bring 4 of 6, two Pokémon
  active per side.

The engine is written in Rust; the Python package `champions_gym` sits on top of it. The rules are
written from Pokémon Showdown's source and tested against Showdown with every random event forced.
Where the game and Showdown are known to differ, the game wins (MD1).

Why a separate engine: training against Showdown through a Python client runs at roughly ten games
a second per machine, which is several orders of magnitude too slow for self-play at the scale the
format needs.

## 2. Requirements

| Id | Requirement |
|---|---|
| G1 | Self-contained. The repository builds and runs with no other project, no poke-env and no Showdown checkout present. Other code is read as a reference during development only; nothing imports it. |
| G2 | The game's data (species, moves, items, abilities, Mega Evolutions, type chart, legality) is generated from Showdown's `champions` mod and committed (`data/`, pinned commit in `data/SOURCE.json`). |
| G3 | Showdown is a development-time test reference only. The code that talks to it lives under `tools/` and `rig/`; nothing the package ships depends on it. |
| G4 | A gym interface in Python: reset, step, observation, legal-action mask, reward, done; many battles per call; both seats, for self-play; and a single-agent form where the other seat is a built-in player. |
| G5 | Built-in players ship in the repository: random, max damage and tower at the least (D4 lists the rest). |
| G6 | Installable as a Python package (Rust core, Python bindings) with a README, its own tests and the third-party notices that apply (D17). |
| G7 | Laid out as a simulator: engine, bindings, Python package, tests, tools, documents. |

## 3. Decisions

| Id | Decision |
|---|---|
| D1 | One engine serves both training and inference. A live-play client needs CG only, not Showdown. |
| D2 | Showdown is the reference for the rules: every rule is tested against it. Models are evaluated on the engine, not on Showdown. |
| D3 | Damage is exact for the roll that is drawn or forced: one calculation per hit, not all 16 rolls. |
| D4 | Scripted players read a Battle only (D7) and fill what is unknown by a fixed rule: no belief tracker, no build catalogue, nothing learned or updated across games. There are eighteen: `random`, `max_damage`, `tower`; `best_matchup_max_damage`, `disciplined`, `endgame`, `pilot_encore`, `pilot_weather`, `pilot_hazard`, `pilot_priority`; `lookahead`; and seven style pilots, `pilot_stall` to `pilot_trickroom` (`env/src/style/`). `env/src/builtin.rs` is the by-name registry every entry point uses. Two bounded exceptions to "no guessing" exist. First, the style pilots fill the opponent's unrevealed sets from a usage table counted at start-up from the team pool in use (`sets=pool`, static per pool and species); `sets=pool` and a training-only `oracle=1` (the game's truth where the caller has it) are available, off by default, on every other built-in name (`env/src/sets.rs`). Second, `lookahead` searches on an engine State built from its own Battle (`env/src/from_battle.rs`), averaged over several *worlds*: guesses of the opponent's hidden three and their builds, drawn from a static table (a builds file the caller gives, else the pool in use) and filtered by what the Battle has revealed (`env/src/worlds.rs`). The worlds stay through a battle and are checked against facts the Battle builder records (`battle/src/facts.rs`, `facts_items.rs`, `speed.rs`): Choice lock, entry announcements, Leftovers, Life Orb, Rocky Helmet and turn order against speed, with a repair of nature and Speed points when no known build fits. A kind of fact is enabled only while it excludes the true build zero times in simulation (`bench/src/evidence_gate.rs`). `lookahead`'s default score is a simple reward: per Pokémon standing, HP fraction plus 10 x (share + (1 - share) x sqrt(HP)); +-100 for the game; a line scores the change over its turns, gains discounted per turn, less the opposing active's strongest hit. A caller's scorer may replace it (`contracts/SCORER.md`). With Mega Evolution offered, each move is searched both plain and with Mega Evolution. Options and defaults: `docs/guide.md`, "Built-in players". The observation and the training environment hold no guesses. |
| D5 | Model inputs are raw reads of the Battle plus constant-time feature engineering (including damage). |
| D6 | The engine and the training environment apply no rule masks beyond legality. The `lookahead` player has optional rule masks (`rules=1` and single rules, `env/src/masks.rs`), off by default. |
| D7 | A player sees its own side in full and of the opponent only what has been revealed; unknowns are filled by a fixed constant-time rule. |
| D8 | The engine holds only what the format needs: no earlier generations, no Terastallization, no tree search inside the resolver. |
| D11 | Speed is reported as measured. The aim is above 10,000 battles a second with random play in one process. |
| D14 | Scope: every Pokémon legal in the format, in any legal build. |
| D15 | The project is Champions Gym, written CG. The Python package is `champions_gym` and the engine crate is `cg-engine`. |
| D16 | Terminology follows poke-env. See "Terms" in section 8. |
| D17 | CG is published under the MIT licence (`LICENSE`). The resolver is written from Showdown's source. The game data is generated from Showdown, whose MIT notice is in `THIRD_PARTY_NOTICES.md`. |
| D18 | Singles and doubles are both in scope; see section 9. |

Not part of this project: training a model on the simulator, the live-play clients that read the
game's screen, and any dependency of those clients on Showdown or poke-env. CG never edits or
imports a live-play client (G1).

## 4. Engineering rules

- **Stable ids.** Decisions and open questions carry ids that never change (this document, the
  contracts).
- **Own code (D17).** CG code is written from Showdown's source. It is never copied or adapted from
  another simulator, nor from any GPL-licensed project such as foul-play.
- **Showdown is the reference (D2), the game is the authority (MD1).** A rule is trusted when the
  rig has compared it; exactness is claimed only for what the rig compared.
- **Determinism.** The same seed gives the same games for any thread count. Every random event
  goes through the outcome source (section 6, "Trees of games").
- **No hidden information leaks.** Players and observations read a Battle or a doubles view,
  never the State, unless the caller asks for the oracle fill.
- **Logs are UTF-8.** A committed log is never written by a tool that emits UTF-16 (PowerShell's
  `Tee-Object` and `>` do), and personal paths in it are replaced by placeholders.
- **Comments are short and undated.** History belongs in `CHANGELOG.md` and in version control.
- **Benchmarks** are capped at ten minutes and report the hardware they ran on.

## 5. Architecture

### Crates

The Rust workspace (`Cargo.toml`) has ten members. Dependencies point downwards in this table:
a crate uses only crates listed above it, except where noted.

| Crate (folder) | What it is | Depends on |
|---|---|---|
| `cg-engine` (`engine/`) | The resolver (`engine/src/sim/`): the State, the rules of both formats, the turn pipeline, the outcome source, the optional battle-log rows, and the generated data tables. | nothing |
| `battle` (`battle/`) | The Battle (what one player knows), its builder from the events of `contracts/LIVE.md`, the legal actions worked out from a Battle, the running counters and the recorded facts. | `cg-engine` |
| `emit` (`emit/`) | Turns the resolver's log rows into each seat's contract events, and checks a seat's Battle against the State. | `cg-engine`, `battle` |
| `players` (`players/`) | The scripted singles players, the shared constant-time damage estimate, and under `players/src/doubles/` the doubles view, action layout and doubles players. | `cg-engine`, `battle` |
| `obs` (`obs/`) | The observations: the singles arrays of `contracts/MODEL.md` (layout generated from `obs/features_proposed.csv`), the learnset table, and the doubles observations (`obs/src/doubles/`). | `cg-engine`, `battle`, `players` |
| `ingest` (`ingest/`) | The doubles ingestor: reads Showdown doubles logs into engine rows and States, and writes engine games back as Showdown-style lines. | `cg-engine`, `players` (`rig` as an optional test harness) |
| `env` (`env/`) | The environment core: copyable games, outcome enumeration, each seat's view of a game, the batched singles environment, team pools and rulesets, labels, the `lookahead` player and its worlds, the style pilots, the scorer interface, the doubles environment (`env/src/doubles/`), and the registry of built-in players. | all of the above |
| `cg-bindings` (`bindings/`) | The pyo3 extension `champions_gym._cg`. Arrays leave as bytes; every engine call is guarded so that an error or a panic becomes `CGError`. | `env` and the crates it uses |
| `rig` (`rig/`) | Development only: the engine side of the Showdown comparison rig, for singles and doubles tapes. | `cg-engine` |
| `bench` (`bench/`) | Development only: benchmarks and long checks as binaries. They write their output to `bench/results/`, which is not committed. | every other crate |

### How a decision flows

1. `cg-engine` holds the State of a game: both complete teams and the field, as one plain value of
   about 3.3 KB with no pointers into shared structures. A step takes one choice per position that
   must act and an outcome source, and plays exactly one outcome.
2. With row recording on, the step also yields battle-log rows. `emit` reduces them, for each seat,
   to the events the game's own battle log shows that player.
3. `battle` builds each seat's Battle from those events. Live, the controller sends the same events
   read from the game, and the same builder runs. This is what makes a training Battle and a live
   Battle the same kind of value (section 8, "State and Battle").
4. `players` and `obs` read a Battle only. Legal actions come from the Battle by one rule
   (`battle/src/legal.rs`); a choice the game then refuses is reported back as the game reports it.
5. `env` drives many games with strict turn-taking and exposes snapshot, fork and outcome
   enumeration. `cg-bindings` and `python/champions_gym` present it to Python.

Doubles uses the same engine and environment style with its own view of what a seat knows
(`players::doubles::view::DView`) instead of the log-built Battle (DD6).

### Repository layout

```
README.md  PROJECT.md  CHANGELOG.md  CONTRIBUTING.md  SECURITY.md  LICENSE  THIRD_PARTY_NOTICES.md
Cargo.toml
engine/  battle/  emit/  players/  obs/  ingest/  env/  bindings/   the shipped Rust crates
rig/  bench/                    development-only crates
python/champions_gym/           the Python package; data/ holds the shipped team pools
python/tests/                   Python tests
data/                           generated game data, ids, rulesets, the pinned Showdown commit,
                                and the provenance of pool teams (pool-sources/)
contracts/                      MODEL.md, LIVE.md, SCORER.md and the three doubles contracts
docs/                           the guide, the per-seat doubles interface, other notes, examples
tools/build/                    build and wheel scripts
tools/data/, tools/obs/         generators of the data tables, rulesets, layout and learnsets
tools/rig/, tools/showdown-oracle/, tools/prob/   the Showdown comparison rig and probability check
tools/pools/, tools/showdown/   team-pool and replay tooling
```

The Showdown reference is the `champions` mod at commit `8a85dddf9`. It is fetched by the
development tools and is not part of the repository.

The build is a Windows build with Rust for `x86_64-pc-windows-gnu` and llvm-mingw (`tools/build/`).

## 6. Engine and environment design

### The resolver

The resolver (`engine/src/sim/`) implements all 525 moves, 178 items, 88 Mega Evolutions and every
ability a legal species can have.
- The resolver changes the State directly and plays one outcome, in Showdown's order of steps.
  Effects of moves, abilities, items and conditions attach at named points (Showdown's events:
  before the move, on base power, on hit, on damage, at end of turn, and so on), dispatched by id.
- All game data comes from tables generated from Showdown (`tools/data/`, G2).
- Damage takes the roll as an input and computes one hit with Showdown's integer arithmetic.
- The battle-log record (`engine/src/sim/log.rs`) is optional and costs under 1% when on.
- Known limit: a tie when inserting an action among three or more tied positions takes the first
  position (`engine/src/sim/battle.rs`). This is believed unreachable in singles.

### Comparison with Showdown

The test rig is a Showdown recorder with forced outcomes, a state snapshot and a comparer
(`tools/rig/CONTRACT.md`, `tools/showdown-oracle/`, `rig/`, `tools/rig/driver.py`). With outcomes
forced, random battles on real teams and the scripted scenarios replay identically to Showdown,
state by state and row by row. The probability check (`bench/src/prob_check.rs`, `tools/prob/`)
compares each class of random event with Showdown's source numbers by exact enumeration and by
seeded trials.

### Players and the Battle check

`emit/`, `battle/`, `players/` and `bench/src/players_run.rs`: tower against max damage plays full
games on real teams with every Battle rebuilt from its events and checked against the State. The
check counts Battle-against-State differences, illegal choices, anomalies, zero-prior actions, wrong
labels and hidden-information leaks; each counter must be zero. What the log cannot show is counted
in named classes (`contracts/LIVE.md` section 7.8).

Unknown opposing stats use one fixed rule (neutral nature, no stat points, no item). One
constant-time damage estimate (`players/src/estimate.rs`) is shared by the players. Tower's optional
pivot-switch rule is not implemented.

### The gym interface

`env/`, `obs/`, `bindings/` and `python/champions_gym` provide `BatchEnv` with strict turn-taking,
snapshot and fork, outcome enumeration, the observation of `contracts/MODEL.md`, labels and threaded
stepping (`threads=`, the same games for any count). `tools/build/wheel.py` builds the wheel; numpy
is optional. The live entry point is `champions_gym.live.Session` (`contracts/LIVE.md`).

- Strict turn-taking: every step asks exactly one seat for one decision. The engine resolves the
  turn only when it has both, so the turn logic is the same whatever drives it. This is slower per
  call than asking both seats at once; the speed is reported with it.
- Team preview is answered by a function passed to the environment (`picker=`), so different ways
  of choosing the brought Pokémon can be tested (OB7-14 to OB7-16).
- An optional text log of each battle in Showdown-like lines, off by default, so a game can be
  read.
- Reward is win or loss. Actions and array shapes are those of section 11.

### Trees of games

- The whole battle state is one plain value that can be copied, so a battle can be forked at any
  point for the cost of a small memory copy.
- Every random event goes through one outcome source with three kinds: seeded (play), forced
  (tests and "what if"), and enumerating (lists every outcome of an event with its probability).
- The Python interface has `snapshot` and `fork`, each copy with its own seed or its own forced
  outcomes, and a call that returns every outcome of a step with its probability.
- A tree grown from the environment uses both real teams, so it is a training and analysis tool.
  A Game carries each seat's Battle when asked (`fork(g, seed, views=True)`): `Game.battle(seat)`,
  `Game.tensors(seat)` and `game_tensors` give what `BatchEnv` would show that seat after the same
  actions and outcomes, kept lazily through steps, forced steps and outcome children
  (`env/src/views.rs`). `Game.sample` draws outcomes with the engine's probabilities;
  `Game.readout` reads HP, faints, statuses and actives.
- A tree can also start in live play: `Session.game` and `game_from_battle` build a Game from a
  live Battle plus the caller's guesses for the hidden opposing sets (`env/src/from_battle.rs`).
  CG checks the guesses and never samples them; `UNKNOWN` lists what the Battle cannot tell.
- `BatchEnv.restore(slot, game, seed)` puts a `snapshot(g, views=True)` back into a slot whose
  game has just ended, as an ordinary batch game with its own seed (`env::batch::SlotSave`).
- An oracle observation exists for chosen seats, for training only (`observe_tensors(oracle=...)`,
  `Game.tensors(seat, oracle=True)`, `game_tensors(..., oracle=...)`): the seat's Battle with the
  opponent's brought sets revealed (moves, item, ability, nature and stat points), run through the
  unchanged feature code. It is off by default and the output is bit-identical when it is off.
  Definition and limits: `docs/guide.md`, "Oracle observation and `opp_sets`".

## 7. What must pass

- **Data:** the tables are generated from Showdown at the pinned commit (G2); a ruleset file is
  refused when its table hash differs from the compiled tables (DS8).
- **Rules:** on random battles with Showdown's outcomes forced on the engine, every legal-action
  set and every turn's state is identical. The committed doubles tapes are pinned by
  `rig/tests/doubles_tapes.rs`.
- **Randomness:** each event class has Showdown's probabilities (`bench/src/prob_check.rs`).
- **Speed:** reported against the aim of D11 after any change to the resolver.
- **Players:** the players' run (`bench/src/players_run.rs`, section 6) with every counter zero.
- **Gym:** same seed, same battles, for any thread count; 100,000 random decisions all inside the
  legal mask with no error; enumerated outcomes sum to one; the observation never contains
  anything the acting side has not seen.
- **Standalone:** a fresh clone with no other project and no Showdown present builds, and the
  wheel alone, installed into a new virtual environment, runs the README examples and the tests.

## 8. The Battle and the observation

**State and Battle.** The engine holds the State and always needs two complete teams to run. A
model never sees the State. In training and in live play it sees a Battle, and the two must
correspond one to one.

- **Definition.** A Battle holds exactly what the Pokémon Champions battle log tells a player, and
  nothing more, even where the engine knows more. So: no critical-hit flag, a miss in the game's
  form, no Choice Scarf reveal, no Protect activation, the opponent's HP as a percentage, hit
  counts without a name. The list of what the game's log shows is the definition
  (`contracts/LIVE.md`).
- **What the game shows, not what a given log reader manages.** A row that a live controller
  cannot map, or an inference it adds, is a controller fault and not something training imitates.
- **One builder.** A Battle is built from a stream of battle events by one builder. In training
  the engine emits those events from the State, limited to what the game's log shows. Live, the
  game's log is turned into the same events. Players and the observation take a Battle, never the
  State.
- **The event format is CG's own.** It is not Showdown's line format. Showdown-style lines are
  kept only where they are convenient (the readable text log, regression tests).

**Terms (D16).** CG uses poke-env's names for the same things.

| Term | Meaning in CG | poke-env equivalent |
|---|---|---|
| State | The engine's full truth: both complete teams and the field. | none (Showdown's server-side battle) |
| Battle | What one player knows of a battle: its own team in full, and of the opponent only what has been revealed. | `Battle` |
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
| Game | A copyable game with its outcome source and, when asked, each seat's Battle (`env/src/game.rs`). Not a Battle: a Battle is one player's view. | none |

Where CG has something poke-env lacks, it gets a plain name of its own and is listed here.

**Observation features.** The feature list is `obs/features_proposed.csv`; the layout code is
generated from it by `tools/obs/gen_layout.py`, and `contracts/MODEL.md` is the specification.

- Ids use CG's own compact numbering from `data/ids.json`, append-only across regulations (DD10).
- What a player may choose is worked out by one rule from the Battle, the same in training and
  live: disabled moves, locked-in moves, trapping, the action mask. It is never taken from the
  State's truth (the oracle fill excepted, OB7-31), and live it does not depend on reading the
  move list off the screen.
- **A choice the Battle allows but the game refuses** (a switch while trapped by an ability not
  yet revealed) is handled as the game handles it: the choice is refused, the Battle learns why,
  and the player is asked again. CG does the same in training, so both sides see the same thing.
- Damage features are computed from the Battle only: revealed items and abilities, and species
  bounds.

Every feature is produced without belief, catalogues or search, in one of five ways:

| How | Features | What CG holds for it |
|---|---|---|
| Table lookup | types, base stats, move type, category, power, accuracy, priority, move-class flags, possible abilities, the ids, the learnset table | the generated tables and the learnset table (`obs/src/learnsets.rs`) |
| Direct read of the Battle | HP, status, stages, volatiles, item and ability known or gone, active, Mega, PP, field, side conditions and their elapsed turns | the Battle holds each one, updated as events arrive |
| Running counters | turns on field, biggest hit taken, moved first and second counts, entry count, the tendency rates per side, the last-turn block | the builder keeps them as events arrive (`battle/src/track.rs`); the log is never re-read |
| Bounds arithmetic | turn-order and speed flags | each species' lowest and highest possible speed |
| Damage calculation | each move's damage range and KO flags, and each row's incoming hit | one damage function over a Battle, using only revealed information and species bounds; cached per attacker, move and defender |

## 9. Doubles

CG plays doubles under Regulation M-D (Showdown `[Gen 9 Champions] VGC 2026 Reg M-D`: bring 4 of
6, two leads, level 50, Item Clause, Species Clause, one Mega Evolution per side). A regulation
arrives as data wherever possible (DD10); new move effects, items and abilities need engine code.

### Decisions

| Id | Decision |
|---|---|
| DD1 | One engine. Singles is the same engine with one active position per side. Every singles test and reference result stays identical after every doubles change; a change that moves them is wrong. |
| DD2 | State: `active_n` (1 or 2 positions per side) and `team_n` (3 or 4 brought) are fields of the State, set at `start`. Arrays are sized for the larger case. A Pokémon is still `(side, team slot)`; its position is where it stands (0 = left, 1 = right). Volatiles, slot conditions and the boost view are per position and travel with the Pokémon (Ally Switch). |
| DD3 | Target locations are Showdown's: +1, +2 the foe's left and right positions, -1, -2 our own, 0 no target. A `Choice` is per position: move (index, Mega, target), switch (team slot), or pass. |
| DD4 | Random events go through `Outcomes` with contract keys, so a Showdown tape can be forced. Speed ties among more than two use Showdown's shuffle and its draw order. |
| DD5 | Showdown is the reference, as for singles: the rig covers doubles, and exactness is claimed only for what the rig compared. |
| DD6 | The log-built Battle (`battle/`, `emit/`, `contracts/LIVE.md`) is singles only. Doubles has its own view of what a seat knows (`players::doubles::view::DView`), built from the State and what the game has shown (moves used, items and abilities shown, forms, HP as the game shows it), with no belief tracking and no rule masks. Live doubles play has its own session and contract (`cg.DoublesSession`, `contracts/LIVE-DOUBLES.md`), fed by the ingestor (`ingest/`). |
| DD7 | Doubles gym: a separate batched environment beside `BatchEnv`, in the same style (N games, strict turn-taking, seeded, identical results for any thread count). In the default per-position mode a seat with two Pokémon to command is asked twice in a row, left position first; the second mask already excludes what the first choice rules out (the same switch target, a second Mega Evolution). The per-seat mode (`per_seat=True`) asks one decision per seat and is specified in `docs/doubles-interface.md`. |
| DD8 | Doubles action layout, one number per decision. Turn and replace (45): `0..20` move slot m with target t as `m*5 + t`, where t = 0..4 means locations -2, -1, 0, +1, +2; `20..40` the same with Mega Evolution; `40..44` switch to brought slot 0..3; `44` pass. Preview (90): `lead_pair*6 + back_pair`, where the lead pair is one of the 15 unordered pairs of roster indices in ascending order and the back pair is one of the 6 unordered pairs of the remaining four; leads stand in roster order. Code: `players/src/doubles/layout.rs`. |
| DD9 | The doubles observation is its own contract (`contracts/MODEL-DOUBLES.md`; the open per-seat observation is `contracts/MODEL-DOUBLES-OPEN.md`), not an extension of `MODEL.md`. The singles contract is untouched by doubles. |
| DD10 | Ruleset as data: what is legal (species, moves, items, abilities), the game type, team and bring sizes, level and clauses belong to a ruleset value generated from a named Showdown format (`tools/data/gen_ruleset.js`, `data/rulesets/`). Ids are stable across rulesets (one table in `data/ids.json`, a legal mask per ruleset), so models and tensors survive a regulation change. A new regulation is new ids appended to the tables, a new ruleset file and a rebuild; it then is the base table. Limit: an older regulation stays playable beside the base only while its differences are move PP (applied at the start of doubles battles). Any other changed field (power, accuracy, stats), a changed handler body or a structure difference makes the loader refuse that ruleset by name. Lifting the limit needs an override layer over the tables, one patched table set per ruleset. New move effects and abilities always need engine code; the engine notes an effect it has no code for (doubles stops and counts the game, singles counts it). |
| DD11 | Built-in doubles players: `random`, `max_damage` and a tower-style `tower` (`cg.DOUBLES_BUILTIN_PLAYERS` lists all that ship). |

### Components

| Id | What | State |
|---|---|---|
| DS1 | Engine state by position, singles identical | The State carries positions; singles results are unchanged by doubles. |
| DS2 | Showdown oracle and rig for doubles | `tools/rig/CONTRACT.md` section 11, recorded tapes, the `rig_doubles` harness. |
| DS3 | Doubles start, choices, requests, order of four, replacements | Implemented and compared on tapes. |
| DS4 | Targets, spread moves, screens, redirection | Follow Me, Rage Powder, Lightning Rod, Storm Drain, Stalwart, Dragon Darts, Ally Switch. |
| DS5 | Doubles-only moves and abilities | Implemented. No tape exercises Dancer, Propeller Tail, Lunar Dance or Eject Pack: they had no legal holder when the tapes were recorded. |
| DS6 | Exactness against Showdown on random doubles battles | 2,137 committed tapes in six sets replay identically with every random event forced, rows included; they are pinned by `rig/tests/doubles_tapes.rs`. Held-out batches that the engine was never fitted to are reported in `tools/rig/results/doubles-heldout.md`. |
| DS7 | Doubles view, players, batched environment, observation, Python | `DoublesEnv` (45 turn actions, 90 preview actions, snapshot, fork, restore), the view with a paired-game check for hidden information (Illusion is shown as its disguise), the built-in players, the observation of `contracts/MODEL-DOUBLES.md`. Not built for doubles: `lookahead`, the pilots, opponent labels. |
| DS8 | Ruleset as data (DD10) | Generators, `data/ids.json`, `data/rulesets/`; `env::ruleset::Ruleset` (`regmd-singles` and `regmd-doubles` built in, others by path); a team check in Rust that agrees with `tools/data/check_team.py`; `ruleset=` on `BatchEnv`, `check_teams` and `DoublesEnv`. A ruleset file is refused when its table hash differs from the compiled tables or when it lists a handler whose Showdown code changed and is not reviewed (`data/handlers.json`). Per regulation by hand: overrides other than PP, new effects, singles PP in the Battle (`data/rulesets/README.md`). |
| DS9 | Documents, contract, wheel | `docs/guide.md`, "Doubles", with `docs/examples/doubles_quickstart.py`. |

Tape harness: `python tools/rig/doubles_unpack.py`, then
`./target/release/rig_doubles.exe target/doubles-<set> --quiet`.

## 10. Training pipeline speed

Goal: make the loop a training run drives (observe, tensors on the GPU, model, act) as fast as it
can be, starting from the observation-to-torch path.

### Measured

Hardware for every figure in this document unless stated: one Windows machine with a 24-thread
mobile CPU, 32 GB of memory and an RTX 5070.

Singles, 4,096 games in one environment, decisions per second without and with observations (the
twelve-row observation, not observation 0.7):

| Path | 1 thread | 24 threads |
|---|---|---|
| Rust | 85,000 / 41,000 | 852,000 / 435,000 |
| Through Python | 81,000 / 41,000 | 484,000 / 353,000 |

Observation to GPU (`bench/python/torch_pipeline.py`, 8 environment threads, a stand-in network
running each step with `--model 4`). Time added on top of `observe_tensors` to have the model's
input tensors on the GPU:

| Games | Example adapter (`docs/examples/pcsa_former_policy.py`) | Pinned torch buffers, `out=` views | One pinned buffer, one copy |
|---|---|---|---|
| 1 | 141 µs | 88 µs | 67 µs |
| 256 | 1.29 ms | 0.48 ms | 0.41 ms |
| 4,096 | 11.8 ms | 3.0 ms | 3.0 ms |

- numpy itself costs nothing: Rust writes into the buffer and `torch.from_numpy` wraps it. The
  adapter's costs are new arrays on every call (`out=None`, about 5 ms at 4,096 games) and eight
  copies from pageable memory (about 13 GB/s against 28.6 GB/s pinned).
- Rust writes as fast into torch-allocated or pinned memory as into numpy's.
- These three columns are measured on the twelve-row observation (about 15 KB a game, 94% of it
  `rows`; over 300,000 sampled rows 88% of values are zero and 241 of 300 columns hold only 0 or
  1; float16 would be off by up to 4.9e-4, bfloat16 by up to 3.9e-3). Observation 0.7 is about
  8.2 KB a game, and its binary columns can be -1 (missing), so the compact copy of TP5 needs int8
  rather than uint8.
- On the twelve-row observation at 4,096 games, one step of the loop takes about 10 ms observing,
  2.3 ms copying and 13 to 15 ms in `act`. With observation 0.7 the same loop observes at about
  272,000 decisions a second, and the single pinned copy adds about 2.3 to 2.6 ms a step.
- **Benchmarking rule:** a GPU that is idle may drop its PCIe link speed (on the measuring machine
  from Gen5 x8 to Gen2 x8, about 4 GB/s), so a 60 MB copy takes 15 to 18 ms instead of 2.3.
  Measure with a model running (`--model`) or the real network, never with the GPU idle.

### Open work

| Id | What | Status |
|---|---|---|
| TP2 | Torch helper in the package: one pinned buffer for all twelve arrays of a `Tensors` (`rows`, `row_ids`, `field`, `last`, `last_ids`, `mask`, `opp_prior`, `opp_preview`, `opp_preview_seen`, `seat`, `kind`, `decision`), numpy views passed as `out=`, one copy, the device tensors as views of it. torch is imported only when used; the package still runs without numpy or torch. Target: overhead at most 3.1 ms at 4,096 games and 70 µs at 1. | Open. |
| TP3 | `act` at 4,096 games costs more than observing: profile it (Rust stepping, Python argument conversion, the action check, team redraws). | Open. |
| TP4 | Observing: how much is the damage features (`damage=False`), thread scaling past 8, what the per-attacker cache saves. | Open. |
| TP5 | A smaller copy: binary columns of `rows` as int8, rebuilt on the GPU (about 2.5x fewer bytes, exact), or float16 (2x, inexact). This changes what the bindings write and the model contract, so it waits on TPQ1. | Open, after TP2. |
| TP6 | Keep the CPU and GPU busy together: two halves of the batch in turn (one is observed and stepped while the model runs on the other), double buffers so a copy overlaps the next observe. | Open. |
| TP7 | Small batches and live play: Python overhead per call at one game (`tensors(battle)`, `Shell.decide`), and what the 67 µs at one game is made of. | Open. |
| TP8 | Doubles (`DoublesEnv`, `contracts/MODEL-DOUBLES.md`): the same work. | Open. |

Open question TPQ1: may the transfer format differ from the arrays of `contracts/MODEL.md` (a
compact copy rebuilt on the GPU), and is float16 acceptable for any of it?

## 11. Observation 0.7

A singles observation for training with the opponent's real sets (perfect information about sets,
not the engine's full State), designed for a two-stage model: stage 1 predicts the opponent's
build from the player's view, stage 2 scores actions from the observation filled with a build.
The specification is `contracts/MODEL.md` 0.7. The doubles observations (`obs/src/doubles/`) are
separate.

### Decisions

| Id | Decision |
|---|---|
| OB7-1 | One feature list; no second list beside it. |
| OB7-2 | "Perfect" means the opponent's sets are revealed (moves, item, ability, real stats) through the oracle path, not the full engine State. |
| OB7-3 | No averages: anything with varying outcomes is a min-max range. |
| OB7-4 | The range is the standard damage roll only: no critical hits, and a miss is not an outcome; accuracy is its own column. |
| OB7-5 | Tendency rates (switch, protect, setup, attack) are kept. |
| OB7-6 | The least incoming hit is part of the matchup group (feature F5-5.1). |
| OB7-7 | No Mega form states. |
| OB7-8 | A decision-type feature replaces a single forced-switch flag (five-way by OB7-30). |
| OB7-9 | A replace decision shows the current state: `replace_before_rows` defaults to False. |
| OB7-10 | One layout, two fills: the player's view (`observe_into`), and the same layout filled from the opponent's sets (`observe_oracle_into`, `oracle=True`). Live play and `cg.tensors(battle)` use the player's view. |
| OB7-11 | Without the truth, a feature worked out from something not yet revealed is missing too, not estimated. |
| OB7-12 | Missing is -1 for floats and 0 for ids; empty rows and empty move slots are all 0. |
| OB7-13 | Six Pokémon rows: our three brought, their three brought. There is no `brought` column. |
| OB7-14 | Team preview is not a model task: the environment answers it. There are no preview actions, mask or label. |
| OB7-15 | A passed function picks the three: `BatchEnv(..., picker=...)`, one or one per seat; a `teampreview(battle)` callable or a built-in player's name. |
| OB7-16 | With no picker, a seeded random three. |
| OB7-17 | Multi-hit moves: min = lowest roll x fewest hits, max = highest roll x most hits (damage, KO flags, the two power columns). |
| OB7-18 | The sleep counter is kept (F3-3: sleep turns lost, bad-poison turns). |
| OB7-19 | Accuracy is the real chance to hit now (`estimate::accuracy`). |
| OB7-20 | No dead columns: volatile bits nothing legal can set, Mist, and legal move and switch counts are absent. |
| OB7-21 | Real move facts: priority, type and effectiveness as they are now (Prankster, Weather Ball, the -ate abilities, ability immunities). |
| OB7-22 | One effective-speed column per Pokémon. |
| OB7-23 | One damage denominator: the defender's max HP. Current HP enters only through the KO flags. |
| OB7-24 | Switch-in cost per Pokémon: entry-hazard HP loss and KO on entry. |
| OB7-25 | Two-hit KO flags on min and on max, with no healing or residual damage between the hits. |
| OB7-26 | Bench Pokémon keep their damage ranges in both directions. |
| OB7-27 | Turn order per move: first for sure, last for sure, against every move the opposing active has; -1 without the truth. |
| OB7-28 | Speed is tracked from everything in the state that affects it (Unburden, Slow Start, Protosynthesis and Quark Drive included); Stall, Mycelium Might, Quick Claw, Quick Draw and a possible opposing Mega Evolution enter the order flags. |
| OB7-29 | The turn-order flags come twice per move slot: as is and with Mega Evolution. A move slot is 42 columns. |
| OB7-30 | Decision type is five-way (normal turn, own pivot, forced exit, Revival Blessing, fainted replacement) plus three flags (opponent yet to act, opponent replacing too, passes something on). |
| OB7-31 | With the oracle, legal actions come from the engine (`rule="state"`), and `trapped` reads the same options. Without it, and live, they come from the player's view. |
| OB7-32 | Two stages: stage 1 predicts the build from the player's fill; stage 2 scores actions from the filled observation (output shape set by OB7-45). |
| OB7-33 | One action space of 14 for both players: 4 moves, 4 with Mega Evolution, 3 switches, 3 never legal. There is no Struggle entry. |
| OB7-34 | Switch entries 8 to 10 are that side's token rows; a forced opponent keeps one live column (its locked move's slot, else 0). A seat is never asked without a choice (`auto_locked` covers Struggle). |
| OB7-35 | For stage 1: labels include nature and stat points; an input of the opponent's six preview species with seen flags; the evidence columns (biggest hit taken, moved first and second counts) and the four last-turn "revealed" flags. |
| OB7-36 | A predicted build is fed back through `opp_sets=` in the labels' format; revealed facts win; illegal or contradicting values fall back and are counted. |
| OB7-37 | The stage-2 contract is written down in `contracts/MODEL.md` section 10. |
| OB7-38 | The opponent's switch-in cost (F10-x) in the player's fill is -1 until the truth is known, with no rounding exception. |
| OB7-39 | Addendum columns are read from what the Battle already holds and are appended at the end of each block, so every earlier offset stays. They add no damage calculation. F6-3 (entries, divided by 4 and clipped at 1) is among them. |
| OB7-40 | Rows: F6-3 entries; F3-12 ability changed (active only; the same in both fills); F3-13 grounded (`players::view::grounded`; a bench row as it would enter; theirs -1 until item and ability are known); F4-5 HP estimated; F4-6 PP uncertain; F3-14 the active's last move id as `row_ids[:, 7]`. |
| OB7-41 | Timers (active only, turns since the effect began): confusion /4, Disable /4, partial trap /5, and the other timed volatiles over their dex duration: Yawn /2, Magnet Rise /5, Heal Block /2 (only Psychic Noise sets it), Throat Chop /2, Syrup Bomb /4, Uproar /3 (F9-1.3 to F9-1.11). Not included: Charge and Glaive Rush (no fixed duration), Lock-On and Electrify (one turn, not tracked by the Battle), a locked move (2 or 3 turns at random, shown by F3-5), and Laser Focus, Embargo and Telekinesis (not legal). Perish count and type changes are in F3-5. |
| OB7-42 | Field: G1-2.3 the opposing active cannot switch out (-1 while a trap applies and their item or ability is not known); G1-8.1 and G1-8.2 Mega Evolution left per side (theirs -1 while one could hold a stone not shown); G2-8.1 to G2-8.3 Gravity, Magic Room and Wonder Room elapsed; turns left, over 8, of the weather (G9-4), the terrain (G2-9) and each side's screens, Tailwind and Safeguard (G3-5.x, G3-6.x). A duration is 5 turns, or 8 with the setter's rock, Terrain Extender or Light Clay; it is -1 while the setter's item is not known, and the base duration when no setter is recorded. |
| OB7-43 | Last turn: per side, 14 flags of how its action went (missed, failed, blocked by protection, hits /5, effectiveness super, resisted or immune, could not move asleep, frozen, paralysed, flinched or other, confusion self-hit, dragged in). These are never missing. |
| OB7-44 | Agreement with the engine under the oracle is held by `env/tests/field_agreement.rs`: turns left, grounded and the opposing trap. A replace asked before its turn's rows sees the field at the turn's start, so turns left are excluded from the check there. |
| OB7-45 | Stage 2 has two heads of 14: `scores` (ours, required, label `own_action`) and `opp_scores` (the opponent's predicted action, optional, returned in `extras` and logged, label `opp_action`). A replace where the opponent has no action (`opp_action` is the stand-in 0) is left out of the `opp_scores` loss. |
| OB7-46 | The build that stage 2 reads can come from any source, all through `opp_sets=` (or `oracle=True`): the simulator (real sets, training only), a model (stage 1), or a heuristic (training and live). Only the opponent's build comes from the source; the rest is the battle's own. |

Not included: a game built by `game_from_battle` giving the `oracle=True` observation; end-of-turn
HP change; full 3 x 3 matchups.

### Sizes

| Array | Shape |
|---|---|
| `rows` | [6, 312] (MD5) |
| `row_ids` | [6, 8] |
| `field` | [86] |
| `last`, `last_ids` | [45], [4] |
| `mask` | [14] |
| `opp_prior` | [14] |
| `opp_preview`, `opp_preview_seen` | [6], [6] |
| Actions | 14 for both players |

Column offsets, vocabularies and the layout hash are in `contracts/MODEL.md`.

### Measured

`obs/src/bin/obs_speed.rs`, one thread, per call:

| Fill | µs |
|---|---|
| player's fill | 3.3 |
| player's fill, no estimates | 1.5 |
| with the truth | 10.1 |
| `reveal` | 0.09 |

With the truth, the cost splits roughly into the actives' damage, the bench moves and the incoming
hits on the bench in the ratio 2 : 3 : 2. In the player's fill the estimates are move facts only.

### Agreement with the engine and named exceptions

Under the oracle, the observation is checked against the engine by `env/tests/order_agreement.rs`,
`env/tests/oracle.rs` and `env/tests/field_agreement.rs`: effective speed, turn order (with and
without Mega Evolution), decision type, turns left, grounded and the opposing trap agree with no
difference, and true sets fed back as `opp_sets` reproduce the oracle arrays (except `opp_prior`)
with no fallback.

Named exceptions:

- Illusion is shown as its disguise.
- A revealed move may lie outside the set (a called or copied move), so the two fills can differ in
  that move slot.
- The Battle cannot date an Unburden loss after a re-entry; the order flags then use a range.
- The item-exchange rule for `opp_sets` fallbacks is coarse.
- A seat is still asked when only one action is legal in three cases: a replace with one legal
  switch, Revival Blessing with one fainted Pokémon, and a turn with a single legal action. The
  game shows a screen for each of these.

## 12. Regulation M-D

CG plays Regulation M-D, the regulation of Pokémon Champions 1.3.0, which replaces Regulation M-C
and patches every regulation. The Showdown reference is commit `8a85dddf9`.

### Decisions

| Id | Decision |
|---|---|
| MD1 | The game wins over Showdown. Showdown is the data source and the differential reference; a known difference is a recorded override with its in-game source. |
| MD2 | M-D replaces M-C completely: `regmd-singles` and `regmd-doubles` are the only built-in rulesets and the defaults. Ids stay append-only. |
| MD3 | Where the game's behaviour is unknown, follow Showdown and mark it `provisional (Showdown 8a85ddd)` in the code. |
| MD4 | Commander is implemented in doubles, and the rig's generated M-D doubles teams include Commander teams. |
| MD5 | Three volatile bits (Magma Storm, Thunder Cage, Slow Start) are part of observation 0.7, whose rows are 312 wide; the doubles contract carries Commander's two bits (`commanding`, `commanded`). |

### What M-D covers

- **Data:** the `regmd-*` rulesets hold 414 species (319 selectable for a team), 88 Mega
  Evolutions, 525 moves, 178 items and 317 abilities, with no overrides and no changed handlers.
  An ability that a table species has is a row even when Showdown marks it nonstandard.
- **Engine:** Choice Band, Choice Specs, Assault Vest, Weakness Policy, Toxic Orb, Flame Orb,
  Adrenaline Orb, Mirror Herb; Special Order, Flash Fire (boost kept until switch-out), Stalwart
  (through Substitute), Toxic Boost at 2x, Battle Bond Greninja and its Mega Evolution;
  Conversion, Conversion 2, Crush Grip, Doodle, Dragon Energy, Order Up; Commander in doubles; and
  Showdown's corrections to trapping immunity, Jaw Lock, Last Resort (disabled while it would
  fail) and Struggle recoil at 0 damage.
- **Player's view and observation:** Assault Vest and Last Resort in the legal moves and
  `opp_prior`; spent and revealed items; the Slow Start bit and its Attack halving; Choice Band,
  Choice Specs, Assault Vest and Toxic Boost in the damage estimate.
- **Pools:** the package ships one singles pool and one doubles pool
  (`python/champions_gym/data/teams.json`, `teams_doubles.json`). Singles teams carry a `source`
  (plain, `pcsa-ladder`, `opgg`) and, where dated, build alternatives and brings; their provenance
  is under `data/pool-sources/`. The doubles pool is 2,500 open team sheets of public M-D games
  (`tools/pools/showdown_sheets.py`). The rig keeps its own generated coverage teams
  (`tools/rig/data/coverage_teams.json`, `tools/rig/data/doubles/coverage_teams.json`) and the
  original singles teams (`tools/rig/data/teams.json`) for engine checks.
- **Rig:** singles battles over both pools and the scripted scenarios are identical step by step,
  rows included; the doubles tapes of DS6 replay identically; the probability check passes.

### Provisional (follows Showdown, unconfirmed in the game)

Special Order on Mega Evolution; Flash Fire kept after losing the ability; Commander's whole
mechanic, and its having no effect in singles; Order Up from a Mega Tatsugiri giving Attack;
Weakness Policy used at +6/+6; Adrenaline Orb used when Intimidate is blocked; Choice Band and
Choice Specs by move category; Assault Vest by the targeted stat; Greninja-Bond with ordinary legal
sets; Spiritomb's Psych Up.

## 13. Open work

- **Training pipeline:** TP2 to TP8 and question TPQ1 (section 10).
- **Opponent prior:** in one position of the shipped pool's games the observation's `opp_prior` leaves
  only entry 0 live where the opponent then used a move (`env/tests/order_agreement.rs`,
  `oracle_prior_holds_every_choice`, which lets two such misses through). The cause is not known.
- **Regulation M-D:** every item of "Provisional" above until confirmed in the game; the game's
  wording of each new battle-log message; the unlisted bug fixes of game version 1.3.0.
- **Rulesets:** an override layer so that an older regulation with differences other than PP can
  be played beside the base table (DD10).
- **Doubles:** `lookahead`, the pilots and opponent labels are not built for doubles (DS7).
- **Observation:** `env/src/from_battle.rs` reads the setter's set item when it decides whether a
  field effect is extended, where the observation reads the item held when the effect began
  (OB7-42); the named exceptions of section 11.
- **Engine:** the tie rule when an action is inserted among three or more tied positions
  (section 6, "The resolver").
- **Platforms:** Windows x64 with Python 3.12 is the only platform built and tested.
