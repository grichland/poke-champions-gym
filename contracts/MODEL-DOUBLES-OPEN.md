# CG doubles open observation contract

Interface D2, the perfect-information observation of the per-seat mode. Owned by CG. What a model receives
from CG at each seat decision of a per-seat doubles game (`DoublesEnv(..., per_seat=True, ruleset=...)`:
four of six brought, two Pokémon on the field per side; the ruleset is the environment's argument). It
writes down section 3 of `docs/doubles-interface.md`
(interface D2) as a contract; the decisions, the actions and the simulator calls are in that file's sections
1, 2 and 6. The per-position observation (`observe()`, `contracts/MODEL-DOUBLES.md` 0.3) is unchanged and
separate.

**Perfect information.** One observation per seat and decision, from that seat's point of view. It shows both
team sheets in full: every move, item, ability, stat and PP of all twelve Pokémon. Of the other side's choice
of four it shows only what has been seen: a member of theirs that has not stood on the field keeps its team
sheet fill (full HP, no status, full PP), whether it was brought or not. The arrays come from one function,
`obs::doubles::open::observe_open_into`, over the seat's open view (`DView::preview_open`) and its true
options; nothing else is read.

## 1. Calls

```python
import champions_gym as cg
env = cg.DoublesEnv(None, games=1024, seed=1, threads=8, per_seat=True)
spec = cg.doubles_open_spec()           # interface, arrays, columns, id columns, vocabularies, orders, hash
seat, kind = env.pending()              # the seat each game waits on, and the kind (1 turn, 2 replace)
obs = env.observe_open()                # cg.DoublesOpenObs of [N, ...] arrays: each game's pending seat
obs = env.observe_open(seat=1, out=obs) # seat 1 in every game, pending or not, written into obs
cg.doubles_open_check(obs)              # raises CGError naming the first array that breaks this file
env.act(pairs)                          # one pair left * 45 + right per game, for its pending seat
```

Arrays are numpy arrays when numpy is installed, otherwise typed `memoryview`s with the same shapes; the
extension writes into them directly. `observe_open` runs on the environment's worker threads (`threads` None:
all of them) and gives the same arrays for any thread count. It changes nothing in the environment. It
raises for a per-position environment, for a stuck game (naming it) and for `out` that is not a
`DoublesOpenObs` of nineteen writable buffers of the right sizes; every check runs before the first write,
and after an error the contents of `out` are undefined. A Python environment starts a new game when one
ends, so from `DoublesEnv.observe_open` `kind` is 1 or 2. `kind` 255 with all zeros is a finished cell of
`DoublesCells.observe_open` (below), or a game kept after its end in Rust tools (`DoublesEnv::set_keep_end`);
`doubles_open_check` accepts it. In Rust:
`DoublesEnv::observe_open` (flat arrays for all games,
`env::doubles::open::DOpenBatch`) and `DSlot::observe_open` (one game into an `obs::doubles::open::DOpen`).

```python
cells = env.expand(pairs0, pairs1, seed)  # int32 [N, K0] and [N, K1] candidate pairs, -1 padding
obs = cells.observe_open(seat=0)          # the same arrays and entries, one observation per cell
cg.doubles_open_check(obs)
```

`DoublesEnv.expand` (`docs/doubles-interface.md` section 6.1) gives a `DoublesCells`: one copy of a game per
pair of candidates, the turn played with both, stopped at its next asked decision or finished. Its
`observe_open(seat=None, out=None, threads=None)` writes the same nineteen arrays, one observation per cell, with
the same checks. A cell's game never restarts: a finished cell is all zero with `kind` 255 for either seat, also
over what `out` held. In Rust: `env::doubles::cells::DCells::observe_open`.

`cg.doubles_open_spec()` gives `interface` ("D2"), `arrays` (name: shape of one observation, dtype, lo, hi,
meaning; the batch entries included), `columns` (per float array: name, offset, size, lo, hi, meaning),
`move_slot` (the columns inside one move slot of `rows`, the same way), `id_columns` with their
vocabularies, `vocab` sizes (`row`: the rows a row id indexes), `types` (the type order), `volatiles` (the
volatile order) and `hash`, a 64-bit FNV-1a in lower-case hex over a canonical text of all of these without
the meanings. Read names and offsets from the spec; record `interface`, `hash` and the vocabulary sizes with a
checkpoint.

## 2. Arrays

| Array | Shape | dtype | Contents |
|---|---|---|---|
| `rows` | [12, 219] | float32 | one row per Pokémon: 0–5 ours, 6–11 theirs, roster order, fixed for the whole game |
| `row_ids` | [12, 11] | int32 | species, form, item, ability, 4 moves, the ability again, 0, 0 |
| `field` | [59] | float32 | turn, weather, terrain, rooms, both sides' conditions |
| `positions` | [4, 19] | float32 | ours left, ours right, theirs left, theirs right |
| `pos_rows` | [4] | int32 | the row standing at each position, −1 empty |
| `last` | [12, 8] | float32 | what each Pokémon did in the last completed turn |
| `last_ids` | [12, 2] | int32 | that move's id, its target's row |
| `context` | [3] | float32 | one-hot: a turn; a replace with the turn over; a replace in the middle of a turn |
| `actions` | [2, 45, 46] | float32 | per own position (left, right) and single action: estimates and facts |
| `action_ids` | [2, 45] | int32 | per own position and single action: the move id of its slot |
| `pair_mask` | [45, 45] | uint8 | this seat's legal pairs, `left * 45 + right`, 1 = legal |

**Batch entries.** A batch adds a leading dimension N to every array and one value per observation:

| Entry | dtype | Contents |
|---|---|---|
| `seat` | uint8 | whose observation this is (the two seats are mirrors: not an input) |
| `kind` | uint8 | 1 turn, 2 replace: the kind of the decision the game waits on; 255 a finished cell (or a game kept after its end), its arrays and other entries all zero |
| `slot` | int32 | the game's index in the environment it came from |
| `episode` | uint64 | which game of that slot (the number `results()` reports for it) |
| `decision` | int64 | the decisions asked in this game before this one, both seats together, from 0 |
| `turn` | uint16 | the game turn (`field` holds it scaled) |
| `pending` | uint8 | 1 when this is the seat the game waits on |
| `has_decision` | uint8 | 1 when `pair_mask` holds two or more pairs |

An observation of the seat that is not pending carries the pending decision's `kind`, `decision` and `turn`,
with `pending` 0. Its `pair_mask` is that seat's own legal pairs at this point: its pairs for this turn, or the
single pair (44, 44) when it has nothing to do in a replace. An observation with `pending` 0 is a look, not a
decision.

**Entries of a cell** (`DoublesCells.observe_open`): `slot` is the cell number; `episode` is its origin
game's; `decision` and `turn` go on from the origin game's (a live cell's `decision` is greater than its
origin's, as if the turn had been played in the game). A finished cell has every entry 0 except `kind` 255.

**Context.** Column 0 is a turn. A replace is in the middle of a turn (column 2) while the turn's end-of-turn
action is still queued in the engine (`State::turn_unfinished`): after a pivot move (U-turn, Volt Switch,
Parting Shot), after Eject Button, and also after a pivot move that was the turn's last move (the end of
the turn is still to come). A replace asked once the turn is over (for a faint, or for Emergency Exit or Wimp
Out after end-of-turn damage) is column 1, and so is a replace that the entry of such a replace forces. An
incoming Emergency Exit or Wimp Out holder taken below half by entry hazards is asked again when two members
are left to choose from. An incoming Pokémon fainting on entry hazards after a faint leaves one member at
most (four brought), and a seat with one legal pair is filled, not asked.

**Columns.** `rows` (its first 217 columns), `field`, `positions`, `last` and `actions` use the names,
order, widths and ranges of `contracts/MODEL-DOUBLES.md` 0.3 section 2.4. `rows` adds two columns after the
move slots:

| Column | Name | Contents |
|---|---|---|
| 217 | `first_turn` | on the field, not fainted, and no move tried since it came in: counted from the Pokémon's entry (a switch-in, a drag included; Ally Switch is not an entry) to its first move action, which is normally in the turn after its entry. A try counts when it was stopped (flinch, sleep, full paralysis, recharging); a move copied through Dancer counts as a try. It is the engine's entry counter, not whether a first-turn move (Fake Out, First Impression) can be chosen: it is 1 whether or not the Pokémon can act, and a Pokémon given no move action keeps 1 (a commanding Tatsugiri, as long as it commands) |
| 218 | `protect_run` | the protecting moves that worked in a row as the engine counts them for the chance of the next one (Protect, Detect, Quick Guard, Wide Guard, ...), / 3 (clip 1); 0 when the next one is sure to work |

**Filled differently from 0.3.** Both sides are filled as 0.3 fills "ours", except `brought`:

| Column | Here |
|---|---|
| `rows.own` | 1 for rows 0–5, 0 for rows 6–11 |
| `rows.brought` | one-hot brought, not brought, unknown. Ours: the truth. Theirs: brought once it has stood on the field; not brought once four of theirs have stood on the field; unknown until then |
| `rows.brought_slot` | ours only; theirs 0 |
| `rows.hp` | exact for both sides |
| `rows.stats` | true for both sides |
| `rows.mega` | is a Mega form now; can still Mega Evolve (the game's own flag, 0 once its side has Mega Evolved): 1 or 0, never 0.5. It is 1 exactly when the game offers a Mega action for the Pokémon at a turn where it chooses a move; an own Mega action's row is scored as the form that flag gives |
| `field.mega_used` | the game's own record that the side has Mega Evolved (a team that lists a Mega species is not counted) |
| `rows.known` | item known, always 1; item gone or none, the true flag; ability known, always 1 |
| `rows.moves`, `row_ids` moves | the real four moves in their real slots, with PP |
| `rows.volatiles`, `first_turn`, `protect_run` | the true ones for both sides |
| `row_ids` item, ability, form | true for both sides; column 8 is the true ability, 9 and 10 are 0 |
| Illusion | an Illusion user is its own row everywhere, also in `last` and `pos_rows`; the Pokémon it imitates is untouched |
| `positions.speed` | the speed estimate over the true stats, item, ability, status, boosts and field (section 5): lowest equals highest |
| `positions.before`, `after` | from these speeds; a tie sets neither |
| `positions.best_hit`, `actions.switch_taken` | over all their moves |
| `actions` | damage, speed and switch columns from true stats, items and abilities, for each own position by itself: the ally's choice is not counted |
| `actions` rows | filled for every single action of the position that appears in a legal pair; zeros otherwise |
| `field.seen` | how many of theirs have stood on the field / 4 |

The turn counters of weather, terrain, rooms and side conditions stay "turns since it started", and `last`
stays "what it did in the last completed turn".

**Positions with nothing to decide** (interface section 2) have one legal single action and this row:

| Case | Single action | `actions` row, `action_ids` |
|---|---|---|
| no Pokémon, fainted with no replacement, commanding, not asked in a replace | 44 | zeros, 0 |
| locked into one of its moves (Outrage, the second turn of Fly) | `m * 5 + 2` | the move at the target location the engine keeps (no target chosen for a move that takes none); the move's id |
| recharging, a forced move outside its slots, Struggle when it cannot switch | 2 | zeros, 0 |

A Pokémon left with Struggle that can switch is an ordinary position: action 2 (a zero row, id 0) beside its
switch rows. `action_ids[p][a]` is the move id of the slot exactly where a move action's row is filled.

**Ids.** `row_ids` and `last_ids` use the vocabularies of 0.3 (`obs::vocab`); `last_ids[1]` is a row, −1
none.

### 2.1 The exact column list

Generated from `obs/src/doubles/open.rs`; a test fails when this list and the code disagree
(`obs/tests/doubles_open_contract.rs`). Python: `champions_gym.doubles_open_spec()` gives the same list.
"Range" is the closed interval every value lies in.

<!-- columns:begin (generated from obs/src/doubles/open.rs) -->
| Array | Shape | dtype | Range | Contents |
|---|---|---|---|---|
| `rows` | [12, 219] | float32 | -1.5 .. 2 | one row per Pokémon: 0..6 ours, 6..12 theirs, each in roster (team preview) order |
| `row_ids` | [12, 11] | int32 | 0 .. 1000000000 | per row: species, form, item, ability, 4 moves, the ability again, 0, 0 |
| `field` | [59] | float32 | 0 .. 1 | turn, weather, terrain, rooms, both sides' conditions |
| `positions` | [4, 19] | float32 | 0 .. 4 | per position: ours left, ours right, theirs left, theirs right |
| `pos_rows` | [4] | int32 | -1 .. 11 | the row standing at each position, -1 empty |
| `last` | [12, 8] | float32 | 0 .. 1 | per row: what it did in the last completed turn |
| `last_ids` | [12, 2] | int32 | -1 .. 1000000000 | per row: the move id it used or could not use (0 none), its target's row (-1 none) |
| `context` | [3] | float32 | 0 .. 1 | one-hot: a turn; a replace with the turn over; a replace in the middle of a turn |
| `actions` | [2, 45, 46] | float32 | -1.5 .. 2 | per own position (left, right) and single action: estimates and facts; 0 where the action is in no legal pair |
| `action_ids` | [2, 45] | int32 | 0 .. 1000000000 | per own position and single action: the move id of its slot where its row is a move's (0 elsewhere) |
| `pair_mask` | [45, 45] | uint8 | 0 .. 1 | this seat's legal pairs, left * 45 + right, 1 = legal |

Batch entries (one per observation, after the arrays):

| Entry | dtype | Range | Contents |
|---|---|---|---|
| `seat` | uint8 | 0 .. 1 | whose observation this is |
| `kind` | uint8 | 1 .. 255 | 1 turn, 2 replace: the decision the game waits on; 255 a game kept after its end (every array and other entry 0) |
| `slot` | int32 | 0 .. 2147483647 | the game's index in the environment it came from |
| `episode` | uint64 | 0 .. 18446744073709552000 | which game of that slot |
| `decision` | int64 | 0 .. 9223372036854776000 | decisions asked in this game before this one, both seats together |
| `turn` | uint16 | 0 .. 65535 | the game turn (field holds it scaled) |
| `pending` | uint8 | 0 .. 1 | 1 when this is the seat the game waits on |
| `has_decision` | uint8 | 0 .. 1 | 1 when pair_mask holds two or more pairs |

`rows` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `own` | 0 .. 1 | 1 for our rows (0..6), 0 for theirs |
| 1–18 | `types` | 0 .. 1 | types (multi-hot, engine type order); on the field the current types, else the form's |
| 19–24 | `base_stats` | 0 .. 1 | base stats of the current form, hp atk def spa spd spe, /255 |
| 25–27 | `brought` | 0 .. 1 | one-hot: brought, not brought, unknown. Ours: the truth. Theirs: brought once it has stood on the field; not brought once four of theirs have; unknown until then |
| 28–31 | `brought_slot` | 0 .. 1 | ours: one-hot brought slot s (switch action 40 + s); theirs 0 |
| 32–34 | `on_field` | 0 .. 1 | on the field, at the left position, at the right position |
| 35 | `fainted` | 0 .. 1 | fainted |
| 36 | `hp` | 0 .. 1 | HP fraction, exact |
| 37–42 | `status` | 0 .. 1 | one-hot brn frz par psn slp tox |
| 43–48 | `stats` | 0 .. 2 | true stats hp atk def spa spd spe / 400 (clip 2) |
| 49–55 | `boosts` | -1 .. 1 | stat stages atk def spa spd spe acc eva as log2(multiplier) / 2 (clip -1..1); 0 off the field |
| 56–103 | `volatiles` | 0 .. 1 | volatiles (multi-hot, volatile order); on the field only. commanding: a Tatsugiri inside its ally Dondozo; commanded: that Dondozo |
| 104–105 | `mega` | 0 .. 1 | is a Mega form now; can Mega Evolve (the game's flag, 0 once its side has Mega Evolved) |
| 106–108 | `known` | 0 .. 1 | item known (always 1), item gone or none, ability known (always 1) |
| 109–216 | `moves` | -1.5 .. 2 | 4 move slots x 27: known, pp fraction (PP left / the slot's maximum PP), power x hits / 150 (clip 2), accuracy (1 never misses), priority / 5, spread, category one-hot (3), type one-hot (18); the real moves in their slots |
| 217 | `first_turn` | 0 .. 1 | on the field, not fainted, and no move tried since it came in (counted from its entry, whether or not it could act) |
| 218 | `protect_run` | 0 .. 1 | protecting moves that worked in a row as the engine counts them for the next one / 3 (clip 1); 0 when the next one is sure to work |

`field` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `turn` | 0 .. 1 | turn number / 30 (clip 1) |
| 1–4 | `weather` | 0 .. 1 | one-hot sun, rain, sand, snow |
| 5 | `weather_strong` | 0 .. 1 | the weather is Desolate Land, Primordial Sea or Delta Stream |
| 6 | `weather_turns` | 0 .. 1 | turns since the weather started / 8 (clip 1) |
| 7–10 | `terrain` | 0 .. 1 | one-hot electric, grassy, misty, psychic |
| 11 | `terrain_turns` | 0 .. 1 | turns since the terrain started / 8 (clip 1) |
| 12–16 | `rooms` | 0 .. 1 | Trick Room, Gravity, Magic Room, Wonder Room, Fairy Lock |
| 17–21 | `rooms_turns` | 0 .. 1 | turns since each of rooms started / 5 (clip 1) |
| 22–30 | `side_own` | 0 .. 1 | our side: reflect, lightscreen, auroraveil, tailwind, safeguard, quickguard, wideguard, stealthrock, stickyweb |
| 31–32 | `layers_own` | 0 .. 1 | our side: Spikes layers / 3, Toxic Spikes layers / 2 |
| 33–37 | `turns_own` | 0 .. 1 | our side: turns since it started for reflect / 8, lightscreen / 8, auroraveil / 8, tailwind / 4, safeguard / 5 (clip 1) |
| 38–46 | `side_opp` | 0 .. 1 | their side, as side_own |
| 47–48 | `layers_opp` | 0 .. 1 | their side, as layers_own |
| 49–53 | `turns_opp` | 0 .. 1 | their side, as turns_own |
| 54–55 | `mega_used` | 0 .. 1 | we have Mega Evolved; they have Mega Evolved |
| 56–57 | `alive` | 0 .. 1 | our brought not fainted / 4; theirs: 4 minus their fainted / 4 |
| 58 | `seen` | 0 .. 1 | how many of theirs have stood on the field / 4 |

`positions` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `occupied` | 0 .. 1 | a Pokémon not fainted stands here |
| 1–2 | `speed` | 0 .. 4 | effective speed / 500 (clip 4), the speed estimate over the true values: lowest equals highest |
| 3–6 | `before` | 0 .. 1 | moves before position j (positions order) at equal priority: strictly faster, Trick Room counted; a tie sets neither |
| 7–10 | `after` | 0 .. 1 | moves after position j at equal priority |
| 11–14 | `slot_conditions` | 0 .. 1 | at this position: Wish, Future Sight / Doom Desire, Healing Wish, Revival Blessing |
| 15–18 | `best_hit` | 0 .. 2 | best move on the opposing left and right positions over all its moves: expected share of the target's current HP, then the most it can deal (clip 2); no Mega Evolution of this turn counted |

`last` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0–3 | `did` | 0 .. 1 | in the last completed turn: one-hot nothing, a move, came in by its side's choice, could not move |
| 4–6 | `aim` | 0 .. 1 | its move's target: itself, its ally, a foe |
| 7 | `mega` | 0 .. 1 | it Mega Evolved in that turn |

`context` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `turn` | 0 .. 1 | the decision is a turn |
| 1 | `replace_end` | 0 .. 1 | a replace with the turn over (or before turn 1) |
| 2 | `replace_mid` | 0 .. 1 | a replace in the middle of a turn: the rest of the turn is still to be played |

`actions` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0–2 | `damage` | 0 .. 2 | expected damage as a share of the target's current HP on the foe left, foe right, our ally (clip 2); 0 where the action does not hit it; a random-target move counts each foe at its chance |
| 3–5 | `damage_max` | 0 .. 2 | the most it can deal (highest roll, most hits, no accuracy), same layout |
| 6 | `priority` | -1.5 .. 1.5 | the move's priority for this Pokémon (Prankster, Gale Wings, ...) / 5 |
| 7 | `accuracy` | 0 .. 1 | the move's accuracy (1 never misses) |
| 8 | `power` | 0 .. 2 | base power x expected hits / 150 (clip 2) |
| 9–11 | `category` | 0 .. 1 | one-hot physical, special, status |
| 12–29 | `type` | 0 .. 1 | one-hot type as used by this Pokémon (-ate abilities, Weather Ball, ...) |
| 30–31 | `effectiveness` | 0 .. 1 | type multiplier on the foe left, foe right / 4 (0 empty position or status move) |
| 32 | `spread` | 0 .. 1 | hits more than one Pokémon as things stand |
| 33–36 | `aim` | 0 .. 1 | one-hot: aimed at a foe, at its ally, at itself, no target chosen (a locked move: where the engine keeps it) |
| 37 | `mega` | 0 .. 1 | the action Mega Evolves (and is scored as the Mega form) |
| 38–39 | `switch_hit` | 0 .. 2 | switch: the incoming Pokémon's best expected share on the foe left, right |
| 40–41 | `switch_taken` | 0 .. 2 | switch: the foe left's, right's best expected share on the incoming Pokémon over all their moves |
| 42–43 | `switch_faster` | 0 .. 1 | switch: the incoming Pokémon outspeeds the foe left, right |
| 44–45 | `switch_slower` | 0 .. 1 | switch: the incoming Pokémon is outsped by the foe left, right |

Id columns:

| Array | Column | Vocabulary | Meaning |
|---|---|---|---|
| `row_ids` | 0 | species | species brought to team preview |
| `row_ids` | 1 | species | form now (Mega, other forms) |
| `row_ids` | 2 | items | item (1 holds nothing) |
| `row_ids` | 3 | abilities | ability |
| `row_ids` | 4 | moves | move slot 0 (0 empty) |
| `row_ids` | 5 | moves | move slot 1 |
| `row_ids` | 6 | moves | move slot 2 |
| `row_ids` | 7 | moves | move slot 3 |
| `row_ids` | 8 | abilities | the ability |
| `row_ids` | 9 | abilities | 0 |
| `row_ids` | 10 | abilities | 0 |
| `last_ids` | 0 | moves | move used or not used in the last completed turn |
| `last_ids` | 1 | row | its target's row |

Vocabulary sizes: species 425, moves 526, items 180, abilities 320, row 12.

Move slot columns (move slot s of `rows` starts at column 109 + 27 s; offsets inside the slot):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `known` | 0 .. 1 | the slot holds a move |
| 1 | `pp` | 0 .. 1 | PP left / the slot's maximum PP |
| 2 | `power` | 0 .. 2 | base power x hits / 150 (clip 2) |
| 3 | `accuracy` | 0 .. 1 | accuracy (1 never misses) |
| 4 | `priority` | -1.5 .. 1.5 | priority / 5 |
| 5 | `spread` | 0 .. 1 | hits more than one Pokémon |
| 6–8 | `category` | 0 .. 1 | one-hot physical, special, status |
| 9–26 | `type` | 0 .. 1 | one-hot type (type order) |

Type order (every type column): bug, dark, dragon, electric, fairy, fighting, fire, flying, ghost, grass, ground, ice, normal, poison, psychic, rock, steel, water.

Volatile order (`rows` volatiles): aquaring, attract, charge, confusion, curse, disable, dragoncheer, encore, flashfire, focusenergy, gastroacid, healblock, imprison, ingrain, leechseed, magnetrise, mustrecharge, octolock, partiallytrapped, powershift, powertrick, saltcure, smackdown, stockpile, substitute, syrupbomb, taunt, torment, uproar, yawn, trapped, protosynthesis, quarkdrive, banefulbunker, beakblast, destinybond, electrify, endure, focuspunch, followme, helpinghand, kingsshield, protect, ragepowder, roost, spikyshield, commanding, commanded.

Interface D2, spec hash `038f226ea13a1f6a`.
<!-- columns:end -->

## 3. What `doubles_open_check` tests

`cg.doubles_open_check(obs)` (Rust: `obs::doubles::open::check`) takes a batch (numpy arrays or memoryviews,
read-only allowed), compares every buffer's shape and dtype with the spec, and checks each observation; it
raises naming the first array that fails:

- `kind` 255: every array and every other entry is zero.
- `kind` 1 or 2: `seat` 0 or 1; `context` one-hot and agreeing with `kind` (1: column 0; 2: column 1 or 2);
  `turn` 1 or more (0 only with kind 2); `field.turn` equals min(turn, 30) / 30.
- Every float finite and inside its column's range; every id inside its vocabulary; `pos_rows` −1 or a row of
  its side, standing there by `rows.on_field`.
- `context`, `rows.brought` and `last.did` sum to 1; `rows.own` 1 for rows 0–5 and 0 for 6–11;
  `rows.known` item and ability 1; `rows.mega` "can Mega Evolve" 0 or 1; `row_ids` 9 and 10 zero; theirs
  `brought_slot` zero; `positions.speed` lowest equals highest.
- `pair_mask` 0 or 1 with at least one 1; `has_decision` equals (two or more pairs); `pending` 1 implies
  `has_decision` 1.
- `actions` rows and `action_ids` zero for single actions in no legal pair; an `action_ids` entry non-zero
  exactly on a filled move row.

## 4. Not in the observation

- Which of their unseen members were brought. An observation is the same whichever unseen members the other
  side brought, and whatever the other seat chose this turn (both are checked by `doubles_open_twin`, which
  also checks `rows.brought` and `field.seen` against the members the rows show entering).
- Anything the game draws and shows to no one: sleep turns left, the next damage roll, a confusion's length.
- How many turns a weather, terrain, room or screen has left.
- The other seat's choice for the decision under way.

## 5. Limits

- **Exact speed** is the estimate's speed (`players::view::speed`) over the true stats, item,
  ability, status, boosts and field. It does not model: Unburden; Slow Start; the Speed boost of
  Protosynthesis and Quark Drive; Utility Umbrella cancelling Swift Swim or Chlorophyll; an ability
  suppressed by Gastro Acid, Neutralizing Gas or an ability-ignoring move. Where these apply, `speed`,
  `before`, `after`, `switch_faster` and `switch_slower` follow the estimate, not the engine.
- **`best_hit`** does not count a Mega Evolution the other side may choose this turn; an own Mega action's
  row (actions 20–39) is scored as the Mega form.
- **Damage** columns are expected values of the estimate. They leave out redirection (Follow Me, Rage Powder,
  Lightning Rod, Storm Drain), Protect and Wide/Quick Guard, Helping Hand and ally abilities, as in 0.3.
- **Turn 0.** A replace that the leads' entry effects force before turn 1 would have `turn` 0 and context
  column 1. This engine has no start effect that switches a lead out (no Eject Pack; Emergency Exit, Wimp
  Out, Eject Button and Red Card need damage or a hit, which the start does not deal): over 200 games of
  leads built to provoke one, the tests assert that Intimidate lowered the holders of these at the start
  and that no replace is asked at turn 0. `doubles_open_check`
  still accepts turn 0 with `kind` 2.

## 6. Versions

| Item | Value |
|---|---|
| Interface | D2 (`docs/doubles-interface.md`) |
| Column tables | `obs/src/doubles/open.rs` (`INTERFACE` D2); the hash is in the generated list |
| Widths | rows 219, row ids 11, field 59, positions 19, last 8 + 2, context 3, actions 2 × 45 × 46, pair mask 45 × 45 |
| Game data | CG's engine tables, under the ruleset the environment is given (`ruleset=`) |

A change to the column tables, the move slot columns or a vocabulary size changes the hash and needs a new
interface version. The arrays and entries table of section 2 and the widths line above are compared with
the code by `obs/tests/doubles_open_contract.rs`.
