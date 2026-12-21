# Doubles: the per-seat interface

Interface version **D2** (`cg.doubles_open_spec()["interface"]`).

This file specifies the per-seat mode of the doubles environment: the mode a network is trained and
played in. It covers the decisions a model is asked, the action numbering and the pair mask, the
perfect-information observation, Showdown games turned into simulator games, the simulator calls
(including the bulk call that plays a table of pairs), and the calls for ladder play. It is the whole
agreement between Champions Gym and a model built against it: what is not written here is not
promised. `contracts/MODEL-DOUBLES-OPEN.md` writes section 3 down as a contract with the exact column
list.

The per-position mode of `DoublesEnv` (one position per decision, `contracts/MODEL-DOUBLES.md`) is
separate and is not described here.

Words: a *seat* is a player (0 or 1). A *position* is a place on the field (left 0, right 1). A
*single action* is one Pokémon's choice, 0..44. A *pair* is a seat's two choices for one decision.
*Ours* is the observing seat's side.

## 1. Decisions

- A model is asked two kinds of decision: 1 turn, 2 replace.
- **Team preview is not asked.** The environment answers it for both seats (section 6, `picker`), and
  a game has no preview decision. Its first asked decision can be later than turn 1, when a seat has
  one legal pair on turn 1. Kind 0 never appears in a batch.
- One decision per seat. A turn asks seat 0, then seat 1. A replace asks the seats that must replace,
  seat 0 first. A replace in the middle of a turn (after a pivot move) asks every seat that must
  replace, seat 0 first: a pivot move can set off the other side's Eject Button too.
- **A seat is asked only when it has a choice:** when its pair mask holds two or more pairs. A seat
  with exactly one legal pair is filled by the environment and not asked. A turn in which neither seat
  has a choice is played without asking.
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

A locked or recharging Pokémon cannot switch. A Pokémon left with Struggle that can switch is an
ordinary position: action 2 is its one move action, beside its switches. Action 2 also means "slot 0
with no target" for an ordinary move; the zero row and zero id tell the two apart.

**The leads** stand left and right in roster order; the brought slots are the two leads in roster
order, then the other two in roster order.

**The pair mask** is 45 × 45, 1 = legal. It is not a product of two lists: a second Mega Evolution,
two switches to the same Pokémon and the number of switches a replace needs depend on the pair. Every
left action that appears in a legal pair has at least one legal right action. It is the true mask:
nothing is offered and then refused. `pair_mask` is the only statement of what is legal; nothing else
in the observation should be read as a mask.

## 3. The observation

One observation per seat and decision, from that seat's point of view. It shows both team sheets in
full; of the other side's choice of four it shows only what has been seen (the `brought` row of the
table below).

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
| `turn` | uint16 | the game turn: from 1 in every game this engine produces. 0 is reserved for a replace asked before turn 1; the engine has no start effect that switches a lead out, so none is produced, and `doubles_open_check` accepts turn 0 only with `kind` 2. `field` holds the same number scaled |
| `pending` | uint8 | 1 when this is the seat the game is waiting on |
| `has_decision` | uint8 | 1 when `pair_mask` holds two or more pairs |

Nothing in an observation or a batch says where the game came from: a simulator game, an ingested
Showdown game (section 5) and a ladder position (section 8) are made by the same function.

An observation made for the seat that is not pending (section 6) carries the pending decision's
`kind`, `decision` and `turn`, with `pending` 0. Its `pair_mask` is that seat's own legal pairs at this
point: its pairs for this turn, or the single pair (44, 44) when it has nothing to do in a replace.

**Columns.** `rows`, `field`, `positions`, `last` and `actions` use the column tables of
`contracts/MODEL-DOUBLES.md` section 2.4: same names, order, widths and ranges. `row_ids` and
`last_ids` keep their id columns, and the vocabularies are the same. Read names and offsets from the
spec (section 7), not from this text.

**Differences from the per-position observation.**

- `context` is 3 wide; the per-position context columns (position asked, the left choice) and
  `context_ids` do not exist.
- `actions` and `action_ids` have a leading axis for the own position.
- `pair_mask` takes the place of `mask`; there is no preview mask.
- `rows` has two more columns at the end of the row, after the move slots:

| Column | Width | Contents |
|---|---|---|
| `first_turn` | 1 | the engine's entry counter, which it uses for first-turn moves (Fake Out, First Impression): 1 from the Pokémon's entry until its first move action. A try that was stopped (flinch, sleep, full paralysis, recharge) counts as the move action; so does a move copied through Dancer. It is 1 whether or not the Pokémon can act, and a Pokémon given no move action keeps 1 (a commanding Tatsugiri, as long as it commands). Ally Switch is not an entry |
| `protect_run` | 1 | the protecting moves that worked in a row, as the engine counts them for the chance of the next one, / 3 (clip 1); 0 when the next one is sure to work |

**What is filled differently.** Both sides are filled as the per-position contract fills "ours",
except `brought`:

| Column | Here |
|---|---|
| `rows.brought` | one-hot brought, not brought, unknown. Ours: the truth. Theirs: brought once it has stood on the field; not brought once four of theirs have stood on the field; unknown until then. The same in every game |
| `rows.brought_slot` | ours only; theirs 0 |
| `rows.hp` | exact for both sides |
| `rows.stats` | true for both sides |
| `rows.mega` | 1 or 0 for both sides; never 0.5. "Can Mega Evolve" is the game's own flag for the Pokémon (0 once its side has Mega Evolved), not whether the sheet lists a Mega species: the sheet's listed Mega of a member not yet seen would otherwise tell a seat which members were brought. `field.mega_used` is the game's record that the side has Mega Evolved |
| `rows.known` | three columns: item known, always 1; item gone or none, the true flag; ability known, always 1 |
| `rows.moves`, `row_ids` moves | their real four moves in their real slots, with PP |
| `rows.volatiles`, `rows.first_turn`, `rows.protect_run` | the true ones for both sides |
| `row_ids` item, ability, form | true for both sides; `row_ids` 8 is the true ability and 9, 10 are 0 |
| Illusion | a disguised Pokémon is its own row everywhere, also in `last` and `pos_rows` |
| `positions.speed` | the speed estimate over the true stats, item, ability, status, boosts and field: lowest equals highest. It comes from the function the built-in players use, not from the engine's turn order, and does not model Unburden, Slow Start, the Speed boost of Protosynthesis and Quark Drive, Utility Umbrella cancelling Swift Swim or Chlorophyll, or an ability suppressed by Gastro Acid, Neutralizing Gas or an ability-ignoring move. Where these apply, `speed`, `before`, `after`, `switch_faster` and `switch_slower` follow the estimate, not the engine |
| `positions.before`, `after` | from the speed estimate; a tie sets neither |
| `positions.best_hit`, `actions.switch_taken` | over all their moves |
| `actions` | damage, speed and switch columns from true stats, items and abilities, for each own position by itself: the ally's choice is not counted |
| `actions` rows | filled for every single action that appears in a legal pair; zeros otherwise |
| `field.seen` | how many of theirs have stood on the field / 4 |

Unchanged in meaning: the turn counters of weather, terrain, rooms and side conditions are "turns
since it started", and `last` is "what it did in the last completed turn".

**Not in the observation:** which of their unseen members were brought; anything the game draws and
shows to no one (sleep turns left, the next damage roll); how many turns a weather or screen has left;
the other seat's choice for the decision under way. `best_hit` does not count a Mega Evolution the
other side may choose this turn. An observation is the same whatever the other seat chose this turn
and whichever unseen members the other side brought.

## 4. What the model returns, and what its win estimate means

- A pair that is 1 in `pair_mask`. Champions Gym refuses anything else before any game moves.
- The win estimate belongs to the observing seat: +1 means that seat wins, −1 that it loses. Its
  training target is that seat's result: +1 won, −1 lost, 0 for a tie or a game stopped at the step
  limit.
- Champions Gym never reads the win estimate.

## 5. Showdown games

The ingestor (crate `ingest`, tools in `tools/showdown/`) turns a Showdown replay into a simulator
game. A model never reads a replay, a Showdown name, a username or a fill rule: it gets ingested games
through the calls and files below. Only games that show both team sheets are ingested.

### 5.1 What an ingested game is

- Both teams as on their sheets, with what a sheet does not give filled by the rules of 5.2.
- It starts on turn 1; there is no preview step. A side's four are the members that stood on the field
  in the log. A side that showed fewer than four is completed with its first unseen members in roster
  order.
- A side whose leads stood the other way round than roster order is mirrored for the whole game, so
  the rule of section 2 holds.
- At each decision it is an ordinary simulator game in the state the log shows at that point. Its
  observation is made by the function of section 3.
- Its decisions follow the asking rule of section 1. Every asked decision of the game is present, in
  the order asked, also one where the log shows nothing of the choice: a seat's history has no holes.
- It ends where the log ends. A game that cannot be followed to its end is *cut*, and the outcome is
  the game's in both cases. When the reader cannot place a line, the whole turn of that line is
  dropped: the last decisions are those of the last turn read in full. When building the state or
  labelling a step fails, that step and the later ones are dropped; the earlier steps of the turn were
  read in full, so their labels are complete. (*Cut* is only this; a simulator game stopped at the
  step limit is *truncated*, section 6.)
- Causes of a cut, each counted: a line the reader cannot place, a build or option error, a label that
  meets no legal pair, a seat or kind the built state disagrees with.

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
| `forfeit` | | uint8 | 1 when the game ended by an explicit forfeit. A loss through inactivity has `forfeit` 0; the manifest of the row files keeps `end` per game, so the two can be told apart |
| `rating` | | int16 | this seat's rating, −1 unknown |
| `format` | | uint8 | 0 ladder, 1 best of three |
| `series_game` | | uint8 | the game's number in its best-of-three series, 1 to 3; 0 for a ladder game or when not known |
| `completed` | [2] | uint8 | this seat's side, the other side: completed with a member that never came out |
| `team` | [2] | int32 | this seat's team and the other's, as numbers in the set's team list |

How the allowed sets are made:

- The allowed pairs are exactly those with `left_allowed[l] = 1`, `right_allowed[r] = 1` and
  `pair_mask[l, r] = 1`. There is always at least one. When `pair` is not −1 it is one of them.
- **Turn decisions.**
  - A switch and a Mega Evolution both come before every move, so both always show. A position whose
    Mega Evolution was seen that turn allows only actions 20–39; one whose Mega Evolution was not seen
    allows none of them.
  - A Pokémon that did not get to act (it fainted, flinched, slept, was frozen or fully paralysed, or
    hit itself in confusion) allows every legal move action of its position that fits the rule above,
    and no switch.
  - A move named without its target (a redirected move, a move stopped by Disable or Taunt, a move
    whose foe fainted first) allows that move at every target it could have been aimed at.
  - A switch is the turn's choice only when it comes before the turn's first move. A switch after a
    pivot move, Eject Button or Emergency Exit answers a replace decision in the middle of the turn; a
    drag is no one's choice.
- **Replace decisions.** A position that replaces allows the switch the log shows (40–43); a position
  that does not allows 44.
- **A decision the log never played** (the game ended first) allows every legal single action of both
  positions.
- A switch to a filled-in member (5.2) is taken out of every allowed set. If that would leave no pair,
  the decision allows every legal pair.
- Intended use: the loss of a decision is minus the log of the summed probability of its allowed
  pairs. A decision whose labels allow every legal pair teaches nothing and is there for the history.

Games left out, each counted with its reason: no team sheets; an Illusion user on either sheet; a move
used that the 45 actions cannot express; Ally Switch used; a name the vocabulary does not hold
(species, form, move, item or ability); a team the ruleset refuses; a log whose roster is not the
team's; a line that does not parse; fewer than two leads shown; a game that never started; a game in
which no seat was ever asked; a game cut before its first asked decision.

### 5.4 The replay environment

Ingested games are read through the simulator's own calls:

```python
rep = cg.DoublesReplays(path, games=None, threads=1)   # a set folder; games: indices, None = all

rep.games                               # G, how many games it holds
seat, kind = rep.pending()              # uint8[G] each; kind 255 when a game has no decision left
obs = rep.observe_open(seat=None, out=None)   # as section 6; zeros for a game with no decision left
lab = rep.labels()                      # the labels of 5.3 for each game's pending decision
rep.step()                              # every game with a decision left moves to its next asked decision
r = rep.results()                       # the games the last step ended
rep.team_ids()                          # the two teams of each game, as numbers in the set's team list
rep.reset()                             # every game back to its first decision
```

- A set folder holds `games.jsonl.gz` (or `games.jsonl`), `teams.json` and `manifest.json`. The
  ruleset is read from the set's manifest; a manifest without one is refused.
- The batch entries are those of section 3: `slot` is the game's index among the games held, `episode`
  its index in the set. `reset` does not change them.
- `step` takes no actions. A `step` from a game's last decision ends it: from then on its `kind` is
  255, its observation and labels are zeros with `pair` −1, and further steps leave it alone. A game
  does not restart.
- `results()` has one entry per game: `done` uint8 (1 for the games the last `step` ended), `winner`
  int8 (0 or 1; −1 no winner), `turns` uint16, `cut` uint8, `forfeit` uint8, `episode` uint64.
- Further attributes and calls: `episodes` (uint64 [G]) and `held_out` (uint8 [G]); `left_out` (reason
  to the set indices of the games left out); `report()` (the counts: games read, kept, left out by
  reason, cuts by cause, decisions by kind, label classes, the reader's version and fill rules);
  `cut_causes()` (per game the cause word, or None); `cut_places()` (per game cut short, the first
  step dropped, the turn, the kind of the line or error, and the cause word, so a cut can be traced
  without reading the game); `turn_check(samples, seed)` (the one-turn check of 5.6).
- An ingested game in a replay environment cannot be continued by play.

### 5.5 Row files

The same decisions, written by stepping the replay environment (`tools/showdown/rows.py`): a folder of
`rows-00000.npz`, `rows-00001.npz`, ... and `manifest.json`.

- Each `.npz` holds every array of section 3, every batch entry and every label, and `cut` (uint8) and
  `held_out` (uint8) with the game's value on every row of the game, each with leading dimension N, at
  most 100,000 rows per file. `slot` in the files is the game's index in the set, so `(slot, seat)`
  names one seat of one game across files. Rows of a game are together, both seats' rows in the order
  asked; a game is never split over two files.
- No usernames and no replay ids are in any file.
- `manifest.json`: interface version, the spec's hash, vocabulary sizes, the ingestor's version with
  its fill rules and stat-point options, the number of teams, and per game its `episode`, decision
  count, both team numbers, whether it was cut, forfeited or completed; counts of partial labels and
  of games left out, by reason.
- Manifest keys that need a word:
  - `spec_hash` is the `hash` field of the spec (section 7).
  - a game's `series` is its series number inside the set; `-1` means the game belongs to no series (a
    ladder game), so `-1` is not a series shared by those games.
  - `label_classes.widened` counts decisions inside `unseen`: after the switches to a completed member
    were taken out of the labels no allowed pair was left, so the labels were set to every legal
    action. "Unseen" is a counting word of the manifest only; no array carries it.
  - `forfeit_no_action_games` and `last_decision_unplayed_games` count games that ended by forfeit or
    by inactivity (`end` 1 or 2) with no action line in the last step, and with a last decision that
    was never played. The rows' `forfeit` label is 1 for an explicit forfeit only (`end` 1).
- One tenth of the games are marked held out in the manifest. Teams that met in any game, and all
  games of one series, are on the same side of the split.

### 5.6 Checks

- Engine games written as log lines and read back give the engine's own state at every decision.
- On real games (`DoublesReplays.turn_check`, `tools/showdown/check_rows.py`): playing a decision's
  known pairs one turn from its ingested state lands inside what the next ingested state shows (HP
  inside the roll range, the same faints and field). The rate is reported per turn, with the games
  that fail. Only steps that are not replaces in the middle of a turn are played: at such a replace
  the builder rebuilds only the end-of-turn part, so the engine cannot play the rest of that turn. The
  thresholds at which the check counts as failed are options of the tool.
- The same log ingested twice gives identical output; the replay environment and the row files hold
  identical arrays; `doubles_open_check` passes on every file.

## 6. The simulator calls

```python
import champions_gym as cg

env = cg.DoublesEnv(teams=None, games=N, seed=0, threads=1, max_steps=1000,
                    ruleset="regmd-doubles", per_seat=True, picker="random")

seat, kind = env.pending()              # uint8[N] each: the seat each game waits on, and the kind (1 or 2)
obs = env.observe_open(seat=None, out=None)
env.act(actions)                        # int[N]: a pair
r = env.results()
env.team_ids()                          # the two teams of each game, as pool indices
env.builtin_actions("tower")            # int[N]; also "max_damage", "random"
env.snapshot(g), env.fork(g, seed), env.restore(slot, game, seed=None)

cg.doubles_pair(left, right) -> int     # left * 45 + right
cg.doubles_unpair(pair) -> (left, right)
cg.doubles_open_spec() -> dict          # section 7
cg.doubles_open_check(obs) -> None      # raises with the first array that breaks this file
```

- **`per_seat=True`** selects everything in this file. Without it the environment is the per-position
  one and nothing here applies. `picker` given without `per_seat=True` is refused, because the
  per-position mode asks preview itself; `per_seat=True` without `picker` uses `"random"`. `max_steps`
  is the step cap of a game.
- **`teams`** is a teams file; None is the shipped doubles pool. Each game draws both teams from it.
- **`picker`** answers team preview for both seats before a game's first decision: `"random"` (seeded
  random picks), a built-in player's name (`"tower"`, `"max_damage"`), or a pair of those, one per
  seat. In this mode the environment always answers preview itself.
- **`observe_open`:** `seat=None` gives each game's pending seat. `seat=0` or `1` gives that seat's
  observation for every game, pending or not (section 3). `out` is written into when given.
- **`act`** takes one entry per game, for the pending seat of each.
- **`results()`** describes the games the last `act` ended: `done`, `winner` (0 or 1; −1 for a tie or
  a truncated game), `turns`, `truncated`, `episode`, `stop` (why a truncated game stopped: 1 the step
  cap, 2 to 4 an engine problem). A finished game restarts inside that same `act` with new teams and
  new picks: `pending` and `observe_open` then show the new game's first decision, with the next
  `episode` and `decision` 0 (not necessarily on turn 1). A game that reaches `max_steps` is
  truncated: `done` 1, `truncated` 1, `winner` −1. No last observation of a finished game is given.
- **Games that end unasked.** Section 1 fills a seat that has one legal pair, so a game can end before
  either seat had a choice. Such a game has no decision to return: it is not in `results()`, it is
  counted in `counters()["unasked"]`, and its `episode` number is skipped. 64 such games in a row in
  one slot raise an error naming the game; after that error every later `act` raises the same error,
  and the environment has to be made again.
- **`builtin_actions(name)`** gives each game's pending seat an answer in the same numbering. The
  built-in players read only what their seat has been shown and choose inside the true mask. In this
  mode nothing is refused, so the true mask is the only one there is, and choosing inside it can tell
  a built-in player of a trap or Imprison it has not been shown, by the absence of a switch or move.
  The call does not use up the game's luck.
- **Luck:** a game is fixed by the environment's `seed`, its `slot` and its `episode`, and is the same
  for any thread count.
- **`restore`** writes only into a slot whose game has not been acted on since it started, and refuses
  a game held from the per-position mode: a restored game replaces the slot's game, and its decisions
  so far would otherwise be mixed into one `(slot, episode)` history (6.2).
- **`snapshot`** holds a game at its pending decision, with a choice the other seat has already made
  this turn.
- **Speed:** this interface promises none.

### 6.1 Playing a table in bulk

This call serves a player that scores a table of its own candidate pairs against the other seat's.
The sizes K0 and K1 are the caller's choice.

```python
child = env.expand(pairs0, pairs1, seed)
```

- `pairs0` int32 [N, K0], `pairs1` int32 [N, K1]: each game's candidate pairs for seat 0 and seat 1;
  −1 pads. A game with all −1 on either side is skipped. A finished cell, or a cell waiting on a
  replace, is skipped when its row of candidates is all −1 and raises when given candidates. A
  candidate outside −1 and 0 to 2024 raises before anything is played.
- Every other game must be waiting on a turn decision, of either seat; otherwise the call raises. A
  choice already made for this turn is not used and not shown. Each candidate must be 1 in its own
  seat's `pair_mask`; otherwise the call raises before anything is played.
- `expand` does not change `env`.
- One call's cells are limited to 4 GiB (about 16.6 KB a cell); beyond it the call raises. A child
  with no cells is allowed.
- For each game and each (i, j) with both pairs given, the turn is played once: one *cell*. Cells are
  numbered by game, then i, then j; skipped games have none.
- **Luck:** all cells of one game start from the same luck,
  `cg.doubles_cell_seed(seed, slot, episode, decision)`, with the game's own `slot` and `episode` and
  the pending seat's `decision` at the call; at depth 2 `slot` is the cell number in the child. The
  same seed therefore gives the same table again. Cells that play differently use the luck
  differently, so this narrows the difference luck makes between cells; it does not remove it. A
  cell's later decisions go on with its own luck.
- `child` holds the C cells and has these calls:

| Call | Result |
|---|---|
| `child.origin` | `game` int32 [C], `i` int32 [C], `j` int32 [C]; `i` and `j` are column numbers with padding counted |
| `child.pending()` | `seat` uint8 [C], `kind` uint8 [C]; seat 0 and `kind` 255 for a finished cell |
| `child.done`, `child.winner` | uint8 [C], int8 [C] (0 or 1; −1 for a tie or a truncated cell: the step cap, counted from the game's start, or an engine problem); `winner` is −1 while `done` is 0; both stay set once set |
| `child.observe_open(seat=None, out=None)` | as `env`; for a finished cell, zeros with `kind` 255, for either seat, also over a reused buffer |
| `child.act(actions)` | int [C]; −1 leaves a cell as it is; an entry for a finished cell is ignored |
| `child.expand(pairs0, pairs1, seed)` | the same one level deeper; its `origin.game` numbers this child's cells |

- A cell's batch entries: `slot` is the cell number for live cells (for a finished cell every entry
  but `kind` is zero, and `kind` is 255), `episode` that of its origin game, and `decision` and `turn`
  go on from the origin game's. Decision numbering in a cell: when seat 0 is pending and seat 1 has two
  or more legal pairs, the cell's next asked decision is D+2 (D+1 is seat 1's decision of this turn,
  answered by its candidate); otherwise D+1. A caller uses this to line a cell's history up with the
  game's.
- A cell stops at its next asked decision: a replace, or the next turn's first decision. When both
  seats must replace, seat 0 is asked first and seat 1 does not see its answer. A cell's games never
  restart.
- The caller answers a cell's replaces with `child.act` until its `kind` is 1 or it is finished, and
  passes −1 for every cell it does not want to move.

### 6.2 History

A model keeps its own window of earlier decisions; Champions Gym does not send earlier positions
again.

- In an environment, a game is `(slot, episode)`, and a seat's earlier decisions are its own rows of
  that game with `pending` 1, in the order of `decision`. `decision` counts both seats' decisions; a
  seat that numbers its own counts its own rows.
- In a replay environment the same holds, and every asked decision is there (5.1).
- In a child, a game is its cell number. A cell's earlier decisions are those of its origin game up to
  the decision `expand` was called at, then the cell's own. A child of a child follows `origin.game`
  back the same way, one level at a time.
- An observation with `pending` 0 is a look, not a decision: it is never part of a history.

## 7. The spec

`cg.doubles_open_spec()` returns: `interface` ("D2"), every array with shape, type and range, the
column tables with names, offsets, widths and ranges, the id columns with their vocabularies, the
vocabulary sizes, the type order and the volatile order, and `hash`, a hash of all of that without the
column descriptions.

A model takes widths and offsets from the spec by name and records `interface`, `hash` and the
vocabulary sizes in every checkpoint, so a checkpoint can be compared with the package it is loaded
into.

## 8. Ladder play

On the ladder the other side's builds and its choice of four are not known. Champions Gym supplies
guessed *versions* of their team as ordinary simulator games, and a live session that holds the battle
and asks a player for pairs. They are built the way ingested games are (section 5): the battle as
followed from its log lines, plus a rule for what is not known, here the guess.

### 8.1 Guessed versions

```python
tables = cg.doubles_tables(builds=None, brings=None)
vers = cg.doubles_versions(lines, seat, ruleset, own_team, decision=None, own_four=None,
                           own_options=None, tables=None, versions=None, options="",
                           episode=0, key=0, threads=1)
```

- `doubles_tables` reads a builds file and a bring-counts file, each once per path. `None` means no
  table: every bring rate is 0.5 and every build is the fill's. No table is read by default; the tables
  are always inputs. `tools/showdown/tables.py` builds both files from a clean set of replays.
- `lines`: the battle's Showdown lines up to the line that settles the decision of `seat`. `ruleset`: a
  ruleset name or path, required. `own_team`: our six full sets; a partly known own side is an error.
  `decision`: which of the seat's asked decisions, from 0 (None: the last). `own_four`: our four roster
  indices (None: read from the log). `own_options`: the game's own pair mask for our seat (uint8
  [45, 45]) when the caller has it; it only masks.
- `versions` is the number of versions (None: the value in `options`, else 8). `options` is one text
  with `four=product|pair`, `lead=0|1`, `clause=0|1`, `fix=0|1` and `versions=N`; `versions` given
  both ways with different values is an error.
- An input the call cannot read (a log it cannot place, two members of one species, fewer than two
  leads shown) raises `CGError` saying where. A decision where our seat has exactly one pair is not
  asked by the game: the call refuses it with a `CGError` whose text holds `cg.SINGLE_PAIR`.
- The result is an object like `child` of 6.1 (`observe_open`, `pending`, `done`, `winner`, `origin`,
  `act`, `expand`, `len`), one cell per version, all waiting on our decision, with `origin.game` the
  version's position. It adds:

| Member | Type | Contents |
|---|---|---|
| `weights` | float32 [V] | each version's weight; they sum to 1 within float32 rounding |
| `version_hash` | uint64 [V] | a number of each version's id text; `names()` gives the texts |
| `their_four` | int32 [V, 4] | the roster indices of the four each version brings. For tools and the session; a model must not read it |
| `their_seen` | uint8 [V, 6] | the hidden side's members seen |
| `build_kind` | uint8 [V, 6] | how each build was made: 0 given, 1 exact, 2 matched, 3 generated |
| `evidence` | int32 [V, 6, 5] | builds the draw passed over, by kind: move, item, mega_stone, ability, item_clause |
| `cands_left` | int32 [6] | table builds of each hidden member that pass what the game has revealed |
| `lost` | uint32 [V] | pairs `own_options` allows that the version's state refuses (0 without it) |
| `rejected` | list | (member, field, reason) the guessed side's check finds; empty for drawn versions |
| `history(depth)` | object | `rows(seat, row, below=None)`: for version `row`, the eleven arrays of section 3 and `decision` int64 [T] of our seat's earlier asked decisions under that version's builds, oldest first, at most `min(depth, 15)`; T = 0 for the other seat |

- A version is an ordinary simulator game that can be played on one turn at a time. While it waits on
  its first decision, a turn is played through `expand` only and `act` is refused; our seat's pairs
  are the version's legal pairs, restricted to `own_options` when given.
- A version's `decision` counts the decisions asked of our seat before this one, not both seats
  together as in 6.2, and `slot` is its position.
- The observation marks their members only from what has been seen (section 3), so for play from the
  network alone the versions differ only in their builds. The games behind them each hold a guess of
  their four, which `expand` needs.
- A version waiting on a replace in the middle of a turn holds only the end-of-turn part of that turn:
  the other actors' moves are not rebuilt. `act` on it is allowed and skips the rest of the turn; its
  `context` is "a replace in the middle of a turn", as section 3 says.

### 8.2 The live session

```python
s = cg.DoublesSession(ruleset=..., player="random", player_args=None, seed=0, log_dir=None,
                      picker="random", picker_args=None, tables=None, versions=8, options="")
reply = s.handle(message)               # a dict, or None; never raises
```

The messages and replies are those of `contracts/LIVE-DOUBLES.md`; `cg.doubles_live_spec()` returns
that contract's version, message types, error codes and hash. `python -m champions_gym.doubles_live`
runs the same session as a process, one JSON message per line.

- **The player** is a built-in name (`cg.builtin_doubles_players()`), `"module:attr"`, or an object
  with `choose(request) -> {"pair", "ranking"?, "notes"?}`. The request (`DoublesRequest`) carries
  `pair_mask`, `kind`, `turn`, `seat`, `own_team`, `own_four` as played, `own_mirror`, `seed`,
  `decision`, `deadline_ms`, `elapsed_ms()`, `versions(n=None, options=None)` (8.1, built once per
  request) and `history(depth)`. Optional hooks: `new_battle`, `battle_end`, `observe`, `status`,
  `decision_notes`.
- **The mask handed to the player** is the game's offer cut over a reference board, never the
  engine's true mask (`contracts/LIVE-DOUBLES.md` section 5.3): a hidden trap is learnt only by a
  refusal.
- **The reply** is two orders, the left position then the right, in the game's own position letters,
  with `forced` and `pass` for a position that has no choice. When our leads stand against roster
  order the session mirrors our side internally and undoes that in every message.
- **A refusal** is a new request with `refused`. The session plays the ranked pairs in order, asks the
  player again when the ranking is used up, and after 32 refusals plays a seeded legal pair
  (`contracts/LIVE-DOUBLES.md` section 7.1). A refused switch at a named position is remembered while
  the same foes stand.
- **Team preview** is answered by the session's picker: `random`, a built-in doubles player's name, or
  an object with `picks(ctx)`. The picks reply is four roster indices, the two leads first in roster
  order, then the other two in roster order. Their six are the species the preview shows, in the order
  shown; no team sheet is read.
- **Without `tables`** there is no reference board: a turn request is answered with no orders and the
  controller plays the turn alone; previews and replaces are answered. After a cut the session sends
  no orders either: the reply names the cut.
- **A player that uses the network alone** averages the pair probabilities over the versions by their
  weights and plays the best pair or a sampled pair. **A table player** plays K0 of our pairs against
  K1 of theirs through `expand` on each version. The session does not play a table from a version
  waiting on a replace in the middle of a turn.

## 9. Known limits

- No paired games (the same game with the seats exchanged) and no way to fix which two teams a game
  gets.
- Preview picks cannot be given from outside; the environment's picker makes them.
- The built-in players do not get perfect information.
- A game in a replay environment can be read but not played on. A guessed version (8.1) can be played
  on, one turn at a time.
- Team preview on the ladder is not chosen by scoring first-turn positions, as the singles search
  player does; the session's picker answers it.
- Each observation is about 32 KB; `actions` is mostly zeros.

## 10. Versions

The interface version is the text in `cg.doubles_open_spec()["interface"]`. Every change to this file
raises it, including an addition that breaks nothing (a new call, a new batch entry), so that the
version a checkpoint records stays exact.
