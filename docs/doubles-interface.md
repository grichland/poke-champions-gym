# Doubles: the interface between Champions Gym and the network

Interface version **D2**, approved by the owner on 8 Dec 2026 (D1: 7 Dec 2026). Part of `docs/doubles-plan.md`.

This file is the whole coordination between the two sides. The Champions Gym side builds what it describes; the
network side (`pcda-modeling`, later pcda) builds against it. Neither side needs to ask the other anything: what
is not written here is not promised. Section 10 says how it changes.

Words: a *seat* is a player (0 or 1). A *position* is a place on the field (left 0, right 1). A *single action*
is one Pokémon's choice, 0..44. A *pair* is a seat's two choices for one decision. *Ours* is the observing
seat's side.

## 1. Decisions

- The network side is asked two kinds of decision: 1 turn, 2 replace.
- **Team preview is not asked.** The environment answers it for both seats (section 6, `picker`), and a
  game has no preview decision. Its first asked decision can be later than turn 1, when a seat has one legal pair
  on turn 1. Kind 0 never appears in a batch.
- One decision per seat. A turn asks seat 0, then seat 1. A replace asks the seats that must replace, seat 0
  first. A replace in the middle of a turn (after a pivot move) asks every seat that must replace, seat 0
  first (a pivot move can set off the other side's Eject Button too).
- **A seat is asked only when it has a choice:** when its pair mask holds two or more pairs. A seat with exactly
  one legal pair is filled by the environment and not asked. A turn in which neither seat has a choice is played
  without asking.
- No observation ever shows the other seat's choice for the decision under way.

## 2. Actions

**Single actions** (the numbers of `contracts/MODEL-DOUBLES.md` section 4):

| Actions | Meaning |
|---|---|
| 0–19 | move slot m at target t as `m * 5 + t`; t = 0..4 means locations −2, −1, 0, +1, +2 |
| 20–39 | the same with Mega Evolution |
| 40–43 | switch to brought slot 0–3 |
| 44 | pass |

**A pair** is one number: `left * 45 + right`, 0..2024. It answers a turn or a replace decision.

**A position with nothing to decide** has exactly one legal single action:

| Case | Its single action | Its `actions` row |
|---|---|---|
| No Pokémon, fainted with no replacement, commanding, not asked in a replace | 44 | zeros |
| Locked into one of its moves (Outrage, the second turn of Fly) | `m * 5 + 2`: its slot m with no target chosen. The engine keeps the target | the move at the target it keeps |
| Recharging, a forced move outside its slots; Struggle when it cannot switch | 2 | zeros, and `action_ids` 0 |

A locked or recharging Pokémon cannot switch. A Pokémon left with Struggle that can switch is an ordinary
position: action 2 is its one move action, beside its switches. Action 2 also means "slot 0 with no target" for
an ordinary move; the zero row and zero id tell the two apart.

**The leads** stand left and right in roster order; the brought slots are the two leads in roster order, then
the other two in roster order.

**The pair mask** is 45 × 45, 1 = legal. It is not a product of two lists: a second Mega Evolution, two switches
to the same Pokémon and the number of switches a replace needs depend on the pair. Every left action that
appears in a legal pair has at least one legal right action. It is the true mask: nothing is offered and then
refused. `pair_mask` is the only statement of what is legal; nothing else in the observation should be read as
a mask.

## 3. The observation

One observation per seat and decision, from that seat's point of view. It shows both team sheets in full; of
the other side's choice of four it shows only what has been seen (the `brought` row of the table below).

| Array | Shape | Type | Contents |
|---|---|---|---|
| `rows` | [12, 219] | float32 | one row per Pokémon: 0–5 ours, 6–11 theirs, roster order, fixed for the whole game |
| `row_ids` | [12, 11] | int32 | species, form, item, ability, 4 moves, 3 possible abilities |
| `field` | [59] | float32 | turn, weather, terrain, rooms, both sides' conditions |
| `positions` | [4, 19] | float32 | ours left, ours right, theirs left, theirs right |
| `pos_rows` | [4] | int32 | the row standing at each position, −1 empty |
| `last` | [12, 8] | float32 | what each Pokémon did in the last completed turn |
| `last_ids` | [12, 2] | int32 | that move's id, its target's row |
| `context` | [3] | float32 | one-hot: a turn; a replace with the turn over; a replace in the middle of a turn (the rest of the turn is still to be played) |
| `actions` | [2, 45, 46] | float32 | per own position (left, right) and single action: estimates and facts |
| `action_ids` | [2, 45] | int32 | per own position and single action: the move id of its slot |
| `pair_mask` | [45, 45] | uint8 | this seat's legal pairs |

A batch adds a leading dimension N and these per-observation entries:

| Entry | Type | Contents |
|---|---|---|
| `seat` | uint8 | whose observation this is. Not an input: the two seats are mirrors |
| `kind` | uint8 | 1 or 2: the kind of the decision the game is waiting on. 255 for a game or cell with no decision left (sections 5.4 and 6.1); its arrays and other entries are zeros |
| `slot` | int32 | the game's index in the environment it came from |
| `episode` | uint64 | which game of that slot |
| `decision` | int64 | counts the decisions asked in this game, both seats together, from 0 |
| `turn` | uint16 | the game turn: from 1 in every game this engine produces; 0 is reserved for a replace asked before turn 1 (none is produced; `doubles_open_check` accepts turn 0 only with `kind` 2). `field` holds the same number scaled |
| `pending` | uint8 | 1 when this is the seat the game is waiting on |
| `has_decision` | uint8 | 1 when `pair_mask` holds two or more pairs |

Nothing in an observation or a batch says where the game came from: a simulator game, an ingested Showdown game
(section 5) and a ladder position (section 8) are made by the same function.

An observation made for the seat that is not pending (section 6) carries the pending decision's `kind`,
`decision` and `turn`, with `pending` 0. Its `pair_mask` is that seat's own legal pairs at this point: its pairs
for this turn, or the single pair (44, 44) when it has nothing to do in a replace.

**Columns.** `rows`, `field`, `positions`, `last` and `actions` use the column tables of
`contracts/MODEL-DOUBLES.md` 0.3, section 2.4: same names, order, widths and ranges. `row_ids` and `last_ids`
keep their id columns, and the vocabularies are the same. Read names and offsets from the spec (section 7), not
from this text.

**Changed from that contract.**

- `context` is new and 3 wide; the old 24 columns (position asked, the left choice) and `context_ids` are gone.
- `actions` and `action_ids` gain a leading axis for the own position.
- `mask` is replaced by `pair_mask`; there is no preview mask.
- `rows` gains two columns at the end of the row, after the move slots:

| Column | Width | Contents |
|---|---|---|
| `first_turn` | 1 | the engine's entry counter, which it uses for first-turn moves (Fake Out, First Impression): 1 from the Pokémon's entry until its first move action. A try that was stopped (flinch, sleep, full paralysis, recharge) counts as the move action; so does a move copied through Dancer. It is 1 whether or not the Pokémon can act, and a Pokémon given no move action keeps 1 (a commanding Tatsugiri, as long as it commands). Ally Switch is not an entry |
| `protect_run` | 1 | the protecting moves that worked in a row, as the engine counts them for the chance of the next one, / 3 (clip 1); 0 when the next one is sure to work |

**What is filled differently.** Both sides are filled as that contract fills "ours", except `brought`:

| Column | Here |
|---|---|
| `rows.brought` | one-hot brought, not brought, unknown. Ours: the truth. Theirs: brought once it has stood on the field; not brought once four of theirs have stood on the field; unknown until then. The same in every game |
| `rows.brought_slot` | ours only; theirs 0 |
| `rows.hp` | exact for both sides |
| `rows.stats` | true for both sides |
| `rows.mega` | 1 or 0 for both sides; never 0.5. "Can Mega Evolve" is the game's own flag for the Pokémon (0 once its side has Mega Evolved), not whether the sheet lists a Mega species. `field.mega_used` is the game's record that the side has Mega Evolved |
| `rows.known` | three columns: item known, always 1; item gone or none, the true flag; ability known, always 1 |
| `rows.moves`, `row_ids` moves | their real four moves in their real slots, with PP |
| `rows.volatiles`, `rows.first_turn`, `rows.protect_run` | the true ones for both sides |
| `row_ids` item, ability, form | true for both sides; `row_ids` 8 is the true ability and 9, 10 are 0 |
| Illusion | a disguised Pokémon is its own row everywhere, also in `last` and `pos_rows` |
| `positions.speed` | the speed estimate over the true stats, item, ability, status, boosts and field: lowest equals highest. It does not model Unburden, Slow Start, the Speed boost of Protosynthesis and Quark Drive, Utility Umbrella cancelling Swift Swim or Chlorophyll, or an ability suppressed by Gastro Acid, Neutralizing Gas or an ability-ignoring move. Where these apply, `speed`, `before`, `after`, `switch_faster` and `switch_slower` follow the estimate, not the engine |
| `positions.before`, `after` | from the speed estimate; a tie sets neither |
| `positions.best_hit`, `actions.switch_taken` | over all their moves |
| `actions` | damage, speed and switch columns from true stats, items and abilities, for each own position by itself: the ally's choice is not counted |
| `actions` rows | filled for every single action that appears in a legal pair; zeros otherwise |
| `field.seen` | how many of theirs have stood on the field / 4 |

Unchanged in meaning: the turn counters of weather, terrain, rooms and side conditions stay "turns since it
started", and `last` stays "what it did in the last completed turn".

**Not in the observation:** which of their unseen members were brought; anything the game draws and shows to no
one (sleep turns left, the next damage roll); how many turns a weather or screen has left; the other seat's
choice for the decision under way. `best_hit` does not count a Mega Evolution the other side may choose this
turn. An observation is the same whatever the other seat chose this turn and whichever unseen members the other
side brought.

## 4. What the network returns, and what its win estimate means

- A pair that is 1 in `pair_mask`. Champions Gym refuses anything else before any game moves.
- The win estimate belongs to the observing seat: +1 means that seat wins, −1 that it loses. Its target is that
  seat's result: +1 won, −1 lost, 0 for a tie or a game stopped at the step limit.
- Champions Gym never reads the win estimate.

## 5. Showdown games

Champions Gym has an ingestor that turns a Showdown replay into a simulator game. The network side never reads a
replay, a Showdown name, a username or a fill rule: it gets ingested games through the calls and files below.
Only games that show both team sheets are ingested.

### 5.1 What an ingested game is

- Both teams as on their sheets, with what a sheet does not give filled by the rules of 5.2.
- It starts on turn 1; there is no preview step. A side's four are the members that stood on the field in the
  log. A side that showed fewer than four is completed with its first unseen members in roster order.
- A side whose leads stood the other way round than roster order is mirrored for the whole game, so the rule of
  section 2 holds.
- At each decision it is an ordinary simulator game in the state the log shows at that point. Its observation is
  made by the function of section 3.
- Its decisions follow the asking rule of section 1. Every asked decision of the game is present, in the order
  asked, also one where the log shows nothing of the choice: a seat's history has no holes.
- It ends where the log ends. When the reader cannot place a line, the game is *cut*: its last decisions are
  those of the last turn read in full. The outcome is the game's in both cases. (*Cut* is only this; a simulator
  game stopped at the step limit is *truncated*, section 6.)

### 5.2 Fill rules

Fixed, the same for every game of one sheet, and recorded with a version in the manifest.

| What a log does not give | Rule |
|---|---|
| Stat points | `tools/pools/showdown_sheets.py`: usage data where it is clear, else its rule |
| Exact HP | the middle of the HP values that show the logged percent, for the filled build |
| PP | counted from the moves the log shows |
| Turns left of sleep, confusion and the like | fixed rules, listed in the manifest |
| A brought member that never came out | the side's first unseen member in roster order. Its own side sees it as brought; the other side never sees it marked (section 3). A switch to it is never allowed by a label |
| Whether a move takes a chosen target | the engine's move table, not the log's tags |

### 5.3 Labels

One set per asked decision:

| Entry | Shape | Type | Contents |
|---|---|---|---|
| `left_allowed` | [45] | uint8 | the left single actions that fit what the log shows; one 1 when the choice is known |
| `right_allowed` | [45] | uint8 | the same for the right position |
| `pair` | | int32 | the pair played, −1 when either part is not fully known |
| `outcome` | | int8 | +1 this seat won, −1 it lost, 0 no winner |
| `forfeit` | | uint8 | the game ended by forfeit |
| `rating` | | int16 | this seat's rating, −1 unknown |
| `format` | | uint8 | 0 ladder, 1 best of three |
| `series_game` | | uint8 | the game's number in its best-of-three series, 1 to 3; 0 for a ladder game or when not known |
| `completed` | [2] | uint8 | this seat's side, the other side: completed with a member that never came out |
| `team` | [2] | int32 | this seat's team and the other's, as numbers in the set's team list |

How the allowed sets are made:

- The allowed pairs are exactly those with `left_allowed[l] = 1`, `right_allowed[r] = 1` and
  `pair_mask[l, r] = 1`. There is always at least one. When `pair` is not −1 it is one of them.
- **Turn decisions.**
  - A switch and a Mega Evolution both come before every move, so both always show. A position whose Mega
    Evolution was seen that turn allows only actions 20–39; one whose Mega Evolution was not seen allows none of
    them.
  - A Pokémon that did not get to act (it fainted, flinched, slept, was frozen or fully paralysed, or hit itself
    in confusion) allows every legal move action of its position that fits the rule above, and no switch.
  - A move named without its target (a redirected move, a move stopped by Disable or Taunt, a move whose foe
    fainted first) allows that move at every target it could have been aimed at.
  - A switch is the turn's choice only when it comes before the turn's first move. A switch after a pivot move,
    Eject Button or Emergency Exit answers a replace decision in the middle of the turn; a drag is no one's
    choice.
- **Replace decisions.** A position that replaces allows the switch the log shows (40–43); a position that does
  not allows 44.
- **A decision the log never played** (the game ended first) allows every legal single action of both positions.
- A switch to a filled-in member (5.2) is taken out of every allowed set. If that would leave no pair, the
  decision allows every legal pair.
- Intended use: the loss of a decision is minus the log of the summed probability of its allowed pairs. A
  decision whose labels allow every legal pair teaches nothing and is there for the history.

Games left out, each counted with its reason: no team sheets; an Illusion user on either sheet; a move used that
the 45 actions cannot express; Ally Switch used; a name the vocabulary does not hold (species, form, move, item
or ability); a game that never started.

### 5.4 The replay environment

Ingested games are read through the simulator's own calls:

```python
rep = cg.DoublesReplays(path, games=None, threads=1)   # the ingested set in a folder; games: indices, None = all

rep.games                               # G, how many games it holds
seat, kind = rep.pending()              # uint8[G] each; kind 255 when a game has no decision left
obs = rep.observe_open(seat=None, out=None)   # as section 6; zeros for a game with no decision left
lab = rep.labels()                      # the labels of 5.3 for each game's pending decision
rep.step()                              # every game with a decision left moves to its next asked decision
r = rep.results()                       # the games the last step ended
rep.team_ids()                          # the two teams of each game, as numbers in the set's team list
rep.reset()                             # every game back to its first decision
```

- The batch entries are those of section 3: `slot` is the game's index, `episode` its number in the set.
  `reset` does not change them.
- `step` takes no actions. A `step` from a game's last decision ends it: from then on its `kind` is 255, its
  observation and labels are zeros with `pair` −1, and further steps leave it alone. A game does not restart.
- `results()` has one entry per game: `done` uint8 (1 for the games the last `step` ended), `winner` int8 (0 or
  1; −1 no winner), `turns` uint16, `cut` uint8, `forfeit` uint8, `episode` uint64.
- In D2 an ingested game cannot be continued by play.

### 5.5 Row files

The same decisions, written by stepping the replay environment: a folder of `rows-00000.npz`,
`rows-00001.npz`, ... and `manifest.json`.

- Each `.npz` holds every array of section 3, every batch entry and every label, each with leading dimension N,
  at most 100,000 rows per file. Rows of a game are together, both seats' rows in the order asked; a game is
  never split over two files.
- No usernames and no replay ids are in any file.
- `manifest.json`: interface version, the spec's hash, vocabulary sizes, the ingestor's version with its fill
  rules and stat-point options, the number of teams, and per game its `episode`, decision count, both team
  numbers, whether it was cut, forfeited or completed; counts of partial labels and of games left out, by
  reason.
- Manifest keys that need a word:
  - `spec_hash` is the `hash` field of the spec (section 7).
  - a game's `series` is its series number inside the set; `-1` means the game belongs to no series (a ladder
    game), so `-1` is not a series shared by those games.
  - `label_classes.widened` counts decisions inside `unseen`: after the switches to a completed member were
    taken out of the labels no allowed pair was left, so the labels were set to every legal action.
  - `forfeit_no_action_games` and `last_decision_unplayed_games` count games that ended by forfeit or by
    inactivity (`end` 1 or 2) with no action line in the last step, and with a last decision that was never
    played. The rows' `forfeit` label is 1 for an explicit forfeit only (`end` 1).
- One tenth of the games are marked held out in the manifest. Teams that met in any game, and all games of one
  series, are on the same side of the split.

### 5.6 Checks that come with the hand-over

- Engine games written as log lines and read back give the engine's own state at every decision.
- On the real games, inside Champions Gym: playing a decision's known pairs one turn from its ingested state
  lands inside what the next ingested state shows (HP inside the roll range, the same faints and field). The
  rate is reported per turn, with the games that fail.
- The same log ingested twice gives identical output; the replay environment and the row files hold identical
  arrays; `doubles_open_check` passes on every file.

## 6. The simulator calls

```python
import champions_gym as cg

env = cg.DoublesEnv(teams=None, games=N, seed=0, threads=1, max_steps=1000,
                    per_seat=True, picker="random")

seat, kind = env.pending()              # uint8[N] each: the seat each game waits on, and the kind (1 or 2)
obs = env.observe_open(seat=None, out=None)
env.act(actions)                        # int[N]: a pair
r = env.results()
env.team_ids()                          # as today: the two teams of each game
env.builtin_actions("tower")            # int[N]; also "max_damage", "random"
env.snapshot(g), env.fork(g, seed), env.restore(slot, game, seed=None)   # as today

cg.doubles_pair(left, right) -> int     # left * 45 + right
cg.doubles_unpair(pair) -> (left, right)
cg.doubles_open_spec() -> dict          # section 7
cg.doubles_open_check(obs) -> None      # raises with the first array that breaks this file
```

- **`per_seat=True`** selects everything in this file. Without it the environment is today's per-position one
  and nothing here applies. `picker` given without `per_seat=True` is refused; `per_seat=True` without `picker`
  uses `"random"`. `max_steps` is today's step cap, unchanged.
- **`teams`** is a teams file; None is the shipped doubles pool. Each game draws both teams from it.
- **`picker`** answers team preview for both seats before a game's first decision: `"random"` (seeded random
  picks), a built-in player's name (`"tower"`, `"max_damage"`), or a pair of those, one per seat. In this mode
  the environment always answers preview itself.
- **`observe_open`:** `seat=None` gives each game's pending seat. `seat=0` or `1` gives that seat's observation
  for every game, pending or not (section 3). `out` is written into when given.
- **`act`** takes one entry per game, for the pending seat of each.
- **`results()`** describes the games the last `act` ended, as today: `done`, `winner` (0 or 1; −1 for a tie or a
  truncated game), `turns`, `truncated`, `episode`, `stop` (why a truncated game stopped: 1 the step cap, 2 to 4 an
  engine problem). A finished game restarts inside that same `act` with new teams and new picks: `pending` and
  `observe_open` then show the new game's first decision, with the next `episode` and `decision` 0 (not necessarily
  on turn 1). A game that ends before either seat had a choice is not in `results()`: it is counted in
  `counters()["unasked"]` and its `episode` number is skipped. 64 such games in a row in one slot raise an error
  naming the game; after that error every later `act` raises the same error, and the environment has to be made
  again. A game that reaches `max_steps` is truncated: `done` 1, `truncated` 1, `winner` −1. No last observation of
  a finished game is given.
- **`builtin_actions(name)`** gives each game's pending seat an answer in the same numbering. The built-in players
  read only what their seat has been shown, as today, and choose inside the true mask. In this mode nothing is
  refused, so the true mask is the only one there is, and choosing inside it can tell a built-in player of a trap
  or Imprison it has not been shown, by the absence of a switch or move. The call does not use up the game's luck.
- **Luck:** a game is fixed by the environment's `seed`, its `slot` and its `episode`, and is the same for any
  thread count.
- **`restore`** writes only into a slot whose game has not been acted on since it started, and refuses a game
  held from the other mode: a restored game replaces the slot's game, and its decisions so far would otherwise
  be mixed into one `(slot, episode)` history (6.2).
- **`snapshot`** holds a game at its pending decision, with a choice the other seat has already made this
  turn, as today.
- **Speed:** none is promised in D2. Measured figures come with the released wheel (hand-over H5).

### 6.1 Playing a table in bulk

This call is for the table player, which is used on the ladder only. It arrives with hand-over H4, in the
ladder part of the plan, after the push. The sizes K0 and K1 are the caller's choice.

```python
child = env.expand(pairs0, pairs1, seed)
```

- `pairs0` int32 [N, K0], `pairs1` int32 [N, K1]: each game's candidate pairs for seat 0 and seat 1; −1 pads.
  A game with all −1 on either side is skipped. A finished cell, or a cell waiting on a replace, is skipped when
  its row of candidates is all −1 and raises when given candidates. A candidate outside −1 and 0 to 2024 raises
  before anything is played.
- Every other game must be waiting on a turn decision, of either seat; otherwise the call raises. A choice
  already made for this turn is not used and not shown. Each candidate must be 1 in its own seat's `pair_mask`;
  otherwise the call raises before anything is played.
- `expand` does not change `env`.
- One call's cells are limited to 4 GiB (about 16.6 KB a cell); beyond it the call raises. A child with no cells
  is allowed.
- For each game and each (i, j) with both pairs given, the turn is played once: one *cell*. Cells are numbered
  by game, then i, then j; skipped games have none.
- **Luck:** all cells of one game start from the same luck, `doubles_cell_seed(seed, slot, episode, decision)` (a
  public call), with the game's own `slot` and `episode` and the pending seat's `decision` at the call; at depth 2
  `slot` is the cell number in the child. Cells that play differently use it differently, so this narrows the
  difference luck makes between cells; it does not remove it. A cell's later decisions go on with its own luck.
- `child` holds the C cells and has these calls:

| Call | Result |
|---|---|
| `child.origin` | `game` int32 [C], `i` int32 [C], `j` int32 [C]; `i` and `j` are column numbers with padding counted |
| `child.pending()` | `seat` uint8 [C], `kind` uint8 [C]; seat 0 and `kind` 255 for a finished cell |
| `child.done`, `child.winner` | uint8 [C], int8 [C] (0 or 1; −1 for a tie or a truncated cell: the step cap, counted from the game's start, or an engine problem); `winner` is −1 while `done` is 0; both stay set once set |
| `child.observe_open(seat=None, out=None)` | as `env`; for a finished cell, zeros with `kind` 255, for either seat, also over a reused buffer |
| `child.act(actions)` | int [C]; −1 leaves a cell as it is; an entry for a finished cell is ignored |
| `child.expand(pairs0, pairs1, seed)` | the same one level deeper; its `origin.game` numbers this child's cells |

- A cell's batch entries: `slot` is the cell number for live cells (for a finished cell every entry but `kind` is
  zero, and `kind` is 255), `episode` that of its origin game, and `decision` and `turn` go on from the origin
  game's. Decision numbering in a cell: when seat 0 is pending and seat 1 has two or more legal pairs, the cell's
  next asked decision is D+2 (D+1 is seat 1's decision of this turn, answered by its candidate); otherwise D+1.
- A cell stops at its next asked decision: a replace, or the next turn's first decision. When both seats must
  replace, seat 0 is asked first and seat 1 does not see its answer. A cell's games never restart.
- The caller answers a cell's replaces with `child.act` until its `kind` is 1 or it is finished, and passes −1
  for every cell it does not want to move.

### 6.2 History

The network keeps its own window of earlier decisions; Champions Gym does not send earlier positions again.

- In an environment, a game is `(slot, episode)`, and a seat's earlier decisions are its own rows of that game
  with `pending` 1, in the order of `decision`. `decision` counts both seats' decisions; a seat that numbers its
  own counts its own rows.
- In a replay environment the same holds, and every asked decision is there (5.1).
- In a child, a game is its cell number. A cell's earlier decisions are those of its origin game up to the
  decision `expand` was called at, then the cell's own. A child of a child follows `origin.game` back the same
  way, one level at a time.
- An observation with `pending` 0 is a look, not a decision: it is never part of a history.

## 7. The spec

`cg.doubles_open_spec()` returns: `interface` ("D2"), every array with shape, type and range, the column tables
with names, offsets, widths and ranges, the id columns with their vocabularies, the vocabulary sizes, the type
order and the volatile order, and `hash`, a hash of all of that.

- The network side takes widths and offsets from the spec by name and records `interface`, `hash` and the
  vocabulary sizes in every checkpoint.
- Before hand-over H2 the call does not exist. Until then the column tables of `rows`, `field`, `positions`,
  `last` and `actions` are those of `cg.doubles_obs_spec()` in the released package, with the two new `rows`
  columns of section 3 at the end of the row, and the shapes are those of section 3. The network side makes its
  own sample batches from these; `doubles_open_check` arrives with H2.

## 8. Ladder play (outline)

Fixed now so the network side can shape its player. The exact calls are added to this file, through a change
request, before phase L2 starts.

- A doubles live session takes the reader's events and holds the battle.
- At each of our decisions it gives a set of guessed versions of their team as an object like `child` above:
  one ordinary simulator game per version, all waiting on our decision, with `weights` float32 [V] summing to
  1. They are built the way ingested games are (section 5): the battle as followed, plus a rule for what is not
  known, here the guess.
- The same calls work on it: `observe_open` for either seat, and `expand` once it exists.
- The observation marks their members only from what has been seen (section 3), so for play from the network alone
  the versions differ only in their builds. The games behind them each hold a guess of their four, which `expand`
  needs.
- For the network's history window it gives our last decisions again under each version's builds.
- The player is one player with options. From the network alone: the pair probabilities are averaged over the
  versions by their weights, and the best pair or a sampled pair is played. With the table: K0 of our pairs
  against K1 of theirs through `expand`.
- The player returns one pair; the session returns it as the action to tap. If the game refuses a pair (a trap
  not yet shown), the session asks again and the player gives its next choice.
- Team preview on the ladder is answered by the session's own picker. Choosing it by scoring first-turn
  positions, as singles does, is a later request.

## 9. Known limits of D2

- No paired games (the same game with the seats exchanged) and no way to fix which two teams a game gets.
- Preview picks cannot be given from outside; the environment's picker makes them.
- The built-in players do not get perfect information.
- An ingested game can be read but not played on.
- `expand` comes after the push.
- Each observation is about 32 KB; `actions` is mostly zeros.

## 10. Changes

- Neither side changes this file by itself, and the two sides do not settle changes between them.
- A side that needs a change adds a numbered request below (IR-1, IR-2, ...): what, why, what it blocks.
- The owner decides. An accepted request changes the text above and raises the version (D2, D3, ...).
- Additions that break nothing (a new call, a new batch entry) raise the version too, so a checkpoint's record
  stays exact.

### What changed in D2

- IR-2: a mid-turn replace asks every seat that must replace (section 1).
- IR-3: games that end unasked are counted, not returned (section 6).
- IR-4: `restore` rules (section 6).
- IR-5: `picker` and `per_seat` (section 6).
- IR-6: a game has no preview decision; the first asked decision may be after turn 1 (sections 1, 6).
- IR-7: the true mask can tell built-in players of hidden traps (section 6).
- IR-8: a slot after the IR-3 error (section 6).
- IR-9: `turn` 0 reserved (section 3).
- IR-10: `first_turn` is the engine's entry counter (section 3).
- IR-11: `rows.mega`, `field.mega_used` and the speed estimate (section 3).
- IR-12 to IR-16: `expand` clarifications, limits, luck and decision numbering (section 6.1).
- IR-1 was declined.

### Change requests

All from the Champions Gym side after phase C1 (decisions per seat). Each says what was built. IR-2 to IR-8
were accepted and are in the text above as D2; IR-1 was declined (`observe_open` carries the mask).

| Id | What | Why | Blocks |
|---|---|---|---|
| IR-1 | A call `env.pair_masks()` giving uint8 [N, 45, 45] for the pending seats, without the rest of the observation | A player that needs only the mask (random play, a check) should not pay for `observe_open` | Nothing: `observe_open` carries `pair_mask` |
| IR-2 | Section 1: a replace in the middle of a turn asks every seat that must replace, seat 0 first, not only the seat that pivoted | The engine asks both seats when a pivot move sets off the other side's Eject Button. Seen once or twice in 10,000 games | Nothing: built this way |
| IR-3 | Section 6: a game that ends before either seat had a choice is not in `results()`; it is counted in `counters()["unasked"]` and its `episode` number is skipped. 64 such games in a row in one slot raise an error naming the slot | Section 1 fills a seat with one legal pair, so such a game has no decision to return. Not seen in 35,000 games on three team pools | Nothing: built this way |
| IR-4 | Section 6: in this mode `restore` writes only into a slot whose game has not been acted on since it started, and a game held from the other mode is refused | A restored game replaces the slot's game; its decisions so far would otherwise be mixed into one `(slot, episode)` history (6.2) | Nothing: built this way |
| IR-5 | Section 6: `picker` given without `per_seat=True` is refused; `per_seat=True` without `picker` uses `"random"` | The per-position mode asks preview itself | Nothing: built this way |
| IR-6 | Sections 1 and 6: "a game's first decision is on turn 1" becomes "a game has no preview decision". The first asked decision can be later than turn 1 when a seat has one legal pair on turn 1 | Follows from the asking rule of section 1 | Nothing: built this way |
| IR-7 | Section 6, `builtin_actions`: say that choosing inside the true mask can tell a built-in player of a trap or Imprison it has not been shown, by the absence of a switch or move | DP-Q27 says the built-in players play with what a player would see. In this mode nothing is refused, so the true mask is the only one there is. 0.5% of decisions in the checks | Nothing: built this way |
| IR-8 | Section 6: say what a slot is after the error of IR-3 (today: every later `act` raises the same error; the environment has to be made again) | Not specified in D1 | Nothing |

From the Champions Gym side after phase C2 (the open observation). Each says what was built. IR-9 to IR-11 were
accepted and are in the text above as D2.

| Id | What | Why | Blocks |
|---|---|---|---|
| IR-9 | Section 3, `turn`: "the game turn, from 1" becomes "from 1 in every game this engine produces; 0 is reserved for a replace asked before turn 1". No such replace was produced: over 202 games with 836 leads built to provoke one, no decision was asked at turn 0. `doubles_open_check` accepts turn 0 only with `kind` 2 | The engine has no start effect that switches a lead out, but the entry for turn 0 costs nothing and a later engine could need it | Nothing: the network side may treat turn 0 as never seen |
| IR-10 | Section 3, `first_turn`: "has not tried a move since it came in" becomes "the engine's entry counter: 1 from the Pokémon's entry until its first move action". A try that was stopped (flinch, sleep, full paralysis, recharge) counts as the move action; so does a move copied through Dancer. It is 1 whether or not the Pokémon can act, and a Pokémon given no move action keeps 1 (a commanding Tatsugiri, as long as it commands). Ally Switch is not an entry | This is what the engine uses for first-turn moves (Fake Out, First Impression), so the column tells the network exactly when those work | Nothing: built this way |
| IR-11 | Section 3: (a) `rows.mega` "can Mega Evolve" is the game's own flag for the Pokémon (0 once its side has Mega Evolved), and `field.mega_used` is the game's record that the side has Mega Evolved, not whether the sheet lists a Mega species. (b) "exact speed" is the speed estimate over the true stats, item, ability, status, boosts and field; it does not model Unburden, Slow Start, the Speed boost of Protosynthesis and Quark Drive, Utility Umbrella cancelling Swift Swim or Chlorophyll, or an ability suppressed by Gastro Acid, Neutralizing Gas or an ability-ignoring move. Where these apply, `speed`, `before`, `after`, `switch_faster` and `switch_slower` follow the estimate, not the engine | (a) A sheet's listed Mega of a member not yet seen would otherwise tell a seat which members were brought. (b) The speed columns come from the same function the built-in players use; the engine's own turn order is not exposed per position | Nothing: built this way; (b) is listed in the contract's limits |

From the Champions Gym side after phase C5 (`expand`, section 6.1). Each says what was built. IR-12 to IR-16 were
accepted and are in the text above as D2.

| Id | What | Why | Blocks |
|---|---|---|---|
| IR-12 | 6.1, `winner`: "-1 for a tie or a truncated cell (the step cap, counted from the game's start, or an engine problem)" in place of "tie or cut". | "Cut" is the word for ingested games. A cell carries the game's step count, so the cap is the game's. | Nothing. |
| IR-13 | 6.1, a clarification: a finished cell, or a cell waiting on a replace, is skipped when its row of candidates is all -1 and raises when given candidates. `pending()` gives seat 0 and kind 255 for a finished cell. `winner` is -1 while `done` is 0; `done` and `winner` stay set once set. | The text does not say what a second `expand` does with such cells. | Nothing. |
| IR-14 | 6.1, a clarification: "`slot` is the cell number" holds for live cells. A finished cell's observation is all zero with `kind` 255, for either seat, also when written over a reused buffer. | Section 3 says an ended game's entries are zero; 6.1 reads as if `slot` were always set. | Nothing. |
| IR-15 | 6.1: one call's cells are limited to 4 GiB (about 16.6 KB a cell), with an error beyond it. A candidate outside -1 and 0 to 2024 raises before anything is played. `origin.i` and `origin.j` are column numbers with padding counted. A child with no cells is allowed. | Limits and edge cases the text leaves open. | Nothing. |
| IR-16 | 6.1: the luck of a cell is `doubles_cell_seed(seed, slot, episode, decision)` with the game's own `slot`, `episode` and the pending seat's `decision` at the call (a new public call); at depth 2 `slot` is the cell number in the child. Decision numbering in a cell: when seat 0 is pending and seat 1 has two or more legal pairs, the cell's next asked decision is D+2 (D+1 is seat 1's decision of this turn, answered by its candidate); otherwise D+1. | The player needs both to line a cell's history up with the game's, and to get the same table again from the same seed. | The table player's history window (network side M4). |

From the Champions Gym side with the first stage of phase L3 (the live contract `contracts/LIVE-DOUBLES.md` and its
message layer). Not decided. The session itself is not built yet: these say what the later stages build unless the
owner decides otherwise.

| Id | What | Why | Blocks |
|---|---|---|---|
| IR-29 | Section 8 gets the ladder session: `cg.DoublesSession(*, ruleset, player, player_args, seed, log_dir, picker, picker_args, tables, versions, options, **kwargs)` with `handle`, `status`, `open_request` and `lines`; the request handed to the player (`DoublesRequest` with `versions`, `history`, `own_four` as played, `own_mirror`, `seed`, `decision`, `deadline_ms`, `elapsed_ms`); the player's return (`pair`, `ranking`, `notes`) and its hooks; `cg.doubles_live_spec()`; the process mode. The messages are those of `contracts/LIVE-DOUBLES.md` | Section 8 is an outline and says the exact calls are added through a change request before phase L2 starts; that point has passed, so this request is late by the file's own wording | The ladder entry point; the network side's player |
| IR-30 | Section 8, "the session returns it as the action to tap" and "asks again": the reply is two orders, the left position then the right, in the game's own letters (the session undoes its mirroring, ours and theirs), with `forced` and `pass` for a position that has no choice. A refusal is a new request with `refused`. The loop: the ranked pairs in order, the player again when the ranking is used up, at most 32 refusals, then a seeded legal pair. A refused switch at a named position is remembered while the same foes stand. The mask handed to the player is the game's offer, never the engine's. After a cut the session sends no orders: the reply names the cut and the controller acts alone | The sentence is a one-line outline; the player's `ranking` depends on the exact loop | The network side's player; the ladder entry point |
| IR-31 | Section 8, "Team preview on the ladder is answered by the session's own picker": the picks reply is four indices, the two leads first in roster order, then the other two in roster order. The picks named at the battle's start are as played (first at the left; our side is then mirrored when the leads stand against roster order, and the session undoes that in every message) and are answered as given. The picker is `random` or a built-in name. Their six are the species the preview shows, in the order shown; no team sheet is read | Section 2 says leads stand left and right in roster order and the brought slots are the two leads in roster order, then the other two; this says how our side keeps that on a real game | The ladder entry point |
| IR-32 | Sections 8 and 9: a version waiting on a replace in the middle of a turn holds only the end-of-turn part of that turn (the other actors' moves are not rebuilt); `act` on it is allowed and skips the rest of the turn; the session does not play a table from it; the ladder `context` for such a decision is "a replace in the middle of a turn", as section 3 says | Section 9 says an ingested game can be read but not played on, while a guessed version can be played on one turn at a time: the two statements meet here | The ladder entry point; the table player at replaces (it skips them) |

From the Champions Gym side after phase C4 (the labels of Showdown games, the replay environment and the row
files). Each says what was built. IR-21 was decided by the owner as written here; the others are not decided. IR-23
is withdrawn and its number is not used again.

| Id | What | Why | Blocks |
|---|---|---|---|
| IR-17 | Section 5.5: the row files also hold `cut` (uint8) and `held_out` (uint8) per row, the game's value on every row of the game; `slot` in the files is the game's index in the set | The network side's store reads both per row; a chunk's own slot would collide across files, and the store keys a game by `(slot, seat)` | Nothing: built this way |
| IR-18 | Section 5.3, games left out: the list gains a team the ruleset refuses, the log's roster is not the team's, a line that does not parse, fewer than two leads shown, no seat was ever asked, cut before the first asked decision; and a list of cut causes: a line the reader cannot place, a build or option error, a label that meets no legal pair, a seat or kind the built State disagrees with | The replay environment counts each; the manifest of the row files holds the counts | Nothing: built this way |
| IR-19 | Section 5.1, "cut": a cut found by the reader drops the whole turn; a cut found while building or labelling drops the failing step and the later ones (the earlier steps of that turn were read in full by the reader, so their labels are complete) | 5.1 says "the last turn read in full"; a label or build failure is found step by step | Nothing: built this way |
| IR-20 | Section 5.4: the added attributes and calls `episodes`, `held_out`, `left_out`, `report`, `turn_check` and `cut_causes`; the ruleset is read from the set's manifest (a manifest without one is refused); `slot` is the game's index among the games held and `episode` its index in the set; a set folder holds `games.jsonl.gz` (or `games.jsonl`), `teams.json` and `manifest.json` | The class has to find the ruleset, and the interface names none; the extra calls are what the checks and the manifest read | Nothing: built this way |
| IR-21 | Section 5.3, `forfeit`: 1 for a game that ended by an explicit forfeit only; a loss through inactivity has `forfeit` 0. The manifest of the row files keeps `end` per game, so the two can be told apart | Decided by the owner | Nothing: built this way |
| IR-22 | Section 5.6, second check: the one-turn check plays only the known pairs of steps that are not replaces in the middle of a turn. The stop numbers stay with the owner; the tool takes them as options and calls them proposed | The builder rebuilds only the end-of-turn part at a replace in the middle of a turn, so the engine cannot play the rest of that turn | Nothing: built this way |
| IR-23 | Withdrawn: the interface has no class word "unseen" and no array carries it; "unseen" for a decision widened by the filled-in rule is a counting word of the manifest only | | |
| IR-33 | Section 5.4: one added call on the replay environment, `cut_places()`: for each game cut short, its index in the set, the step, the kind of decision, the turn and the cause word | The row checker lists where a game was cut, so a cut can be traced to its cause without reading the game | Nothing: additive, built this way |
| IR-27 | Not decided. Section 8 gets the calls, and the three texts follow. **(a)** `tables = cg.doubles_tables(builds=None, brings=None)` (paths; each read once per path; `None`: no table, every rate 0.5, every build the fill's; no file is a default). `vers = cg.doubles_versions(lines, seat, ruleset, own_team, decision=None, own_four=None, own_options=None, tables=None, versions=8, options="", episode=0, key=0)`: `lines` Showdown lines of the battle up to the line that settles the decision of `seat`; `ruleset` a ruleset name or path (required: no default ruleset); `own_team` our six sets, exact; `decision` which of the seat's asked decisions (None: the last); `own_options` the game's own pair mask for our seat (`pair_mask`, uint8 [45, 45]) when the caller has it; it only masks (it is not converted into the game's option structures, L2C2-D6); `options` the one name with options `four=product\|pair`, `lead=0\|1`, `clause=0\|1`, `fix=0\|1`; `versions` is the argument, and `versions=` inside `options` is the same setting (both given and different is an error). `own_team` must be six full sets (a partly known own side is an error). The call returns an error value that says where for an input it cannot read (a log it cannot place, two members of one species, fewer than two leads shown); it does not raise an unnamed exception. **(b)** The result `vers` is an object like `child`: `observe_open(seat=None, out=None, threads=None)`, `pending()`, `done`, `winner`, `origin`, `act`, `expand`, `__len__`, over N = `max(versions, n)` cells (n the number of candidate fours; 5.2), `origin.game` the version's position, plus arrays: `weights` float32 [N] (sum 1 within float32 rounding), `version_hash` uint64 [N] (`vers.names()` gives the id texts), `their_four` int32 [N, 4], `their_seen` uint8 [N, 6], `build_kind` uint8 [N, 6] (given, exact, matched, generated), `evidence` int32 [N, 6, 5] (candidates passed over by kind: move, item, mega_stone, ability, item_clause), `cands_left` int32 [6], `rejected` (list of (member, field, reason), empty for drawn versions), and the call `vers.history(depth)` (L2C2-D5): an object with `rows(seat, row, below=None)` as `m4-spec.md` 5.3 reads it, giving our seat's earlier asked decisions (at most `min(depth, 15)`, oldest first, the `INPUTS` arrays plus `decision` int64 [T]) under each version's builds; for the other seat T = 0 until IR-24. `their_four` is for tools and the session; the network must not read it. `act` on a version at a turn decision is refused with an error; a turn is played through `expand` (L2C2-D10). **(c)** Texts: a version is an ordinary simulator game that can be played on one turn at a time (section 5.4's last bullet and section 9's "an ingested game can be read but not played on" are limited to the replay environment); a version's `decision` counts the decisions asked of our seat so far and `slot` is its position (6.4: a departure from 6.2's "both seats together"); its `pair_mask` for our seat is the guessed State's legal pairs, restricted to the given mask when `own_options` is given; the tables are inputs and never shipped as a default (L1-Q1 is the owner's) | The ladder session needs one call that gives guessed versions as games the table player's `expand` can play; section 8 only outlines it | L3 (the session); the table player's last stage (`m4-spec.md` M4d) |
| IR-28 | Not decided. Section 7: `cg.doubles_open_spec()` returns the version after IR-27 (D2 or the next free), and lists the new call and arrays in its text. Additions that break nothing raise the version (section 10 rule) | A checkpoint records the interface version it was trained against | Nothing |
