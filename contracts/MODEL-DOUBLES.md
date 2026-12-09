# CG doubles model contract

Version 0.3, draft, 2 Dec 2026. Owned by CG. What a model receives from CG at each decision of a doubles
game (Regulation M-D: bring 4 of 6, two Pokémon on the field per side) and what it must return. Written for
whoever builds the network: it fixes the data, not the architecture. It is separate from the singles
contract (`MODEL.md`), which is unchanged; nothing here changes the meaning of anything there.

**Scope.** This contract is for games played in CG's engine (`DoublesEnv`). Reading doubles games from the
phone is out of scope: no recorded doubles games exist, and the phone-log Battle (`LIVE.md`) is singles
only. The arrays come from one function, `obs::doubles::observe_doubles`, over a seat's doubles view
(`players::doubles::view::DView`): what that seat has been shown, never the engine's full state, and no
guessing (no belief over hidden sets, no usage statistics, no rule masks).

**Mode.** This contract describes `DoublesEnv`'s default per-position mode (one position per decision). The
per-seat mode (`DoublesEnv(..., per_seat=True)`: one pair per seat decision, team preview answered by the
environment) is specified in `docs/doubles-interface.md`; `observe()` and `masks()` are not available there.
Its observation, `observe_open()`, is specified in `contracts/MODEL-DOUBLES-OPEN.md`.

## 1. What a decision is

A doubles game asks one seat about one position at a time. A request has a kind and a position:

| Kind | Code | Asked when | Answer |
|---|---|---|---|
| preview | 0 | before the battle; six Pokémon on each side shown | which four to bring and which two lead |
| turn | 1 | a normal turn, once per own position that has a choice | a move with a target, a move with Mega Evolution, a switch, or pass |
| replace | 2 | a Pokémon of ours fainted, or a pivot move (U-turn, Parting Shot, ...) needs a replacement | a switch, or pass where the game allows it |

**Asking order.** Team preview asks seat 0, then seat 1. In a game turn seat 0 is asked first, then seat 1;
within a seat the left position (0) first, then the right (1). So one game turn is up to four decisions:
seat 0 left, seat 0 right, seat 1 left, seat 1 right. Neither seat sees the other's choices of the same turn.

**Positions filled without asking.** A position with nothing to decide is not asked; the environment fills
its choice: pass (fainted with no replacement, not called on in a replace, commanding), the locked move or
recharge, and in a replace the one choice the required number of switches leaves. A filled left choice
still counts as "the left position's choice" for the right position's decision (`first_filled`, section 2).
The left choice is shown as the engine plays it: a locked move (Outrage, the second turn of Fly) at its real
move slot and the target location it keeps (0 for a move that takes none); pass when the left position uses
none of its move slots (no Pokémon, recharging, Struggle, a forced move outside its slots).

**The second position sees the first.** When the right position is asked after the left one in the same
turn, the observation holds the left choice (`context` and `context_ids`), and the right position's mask
already excludes what that choice rules out: a second Mega Evolution, a switch to the same Pokémon, and in
a replace a number of switches other than the one required.

**Refusals.** Masks offer what Showdown's request offers. A trap by an ability not yet shown (Shadow Tag,
Arena Trap, Magnet Pull) and moves disabled by an Imprison not yet shown are offered to the side's last
position in play; choosing one is refused, as the game refuses it. The seat then knows what was hidden
and is asked again from its left position: both of its choices of that turn are made again. The label of a
refused decision says so (section 5).

The game's own request tells every other position the truth: the mask of a position that is not the side's
last in play leaves out the switches a foe's not-yet-shown trapping ability forbids and the moves a
not-yet-shown Imprison disables, exactly as Showdown's request does. So a mask can reveal a hidden trap or
Imprison before the game shows it; this is the one exception to "no hidden information" (section 6).

**What a replace request shows.** A replace decision comes after the rows that led to it: the view
includes the turn so far (damage, faints, Mega Evolutions, switches). The Pokémon being replaced still
stands at its position: its row has `on_field` set and `pos_rows` points to it; if it fainted, its row
has `fainted` set and the position's `occupied` is 0. (This differs from the singles contract 0.6, where a
replace decision shows the Battle of the turn's start.)

## 2. Input arrays

Per decision, twelve arrays. A batch adds a leading dimension N and four per-game entries: `seat`
(uint8), `kind` (uint8), `pos` (uint8, the position asked; 0 at preview) and `decision` (int64, unique per
game, the key of its label).

| Array | Shape | dtype | Contents |
|---|---|---|---|
| `rows` | [12, 217] | float32 | one row per Pokémon: 0–5 ours, 6–11 theirs, each in roster order |
| `row_ids` | [12, 11] | int32 | per row: species, form, item, ability, 4 moves, 3 possible abilities |
| `field` | [59] | float32 | turn, weather, terrain, rooms, both sides' conditions, Mega used, alive, seen |
| `positions` | [4, 19] | float32 | per position: ours left, ours right, theirs left, theirs right |
| `pos_rows` | [4] | int32 | the row standing at each position, −1 empty |
| `last` | [12, 8] | float32 | per row: what it did in the last completed turn |
| `last_ids` | [12, 2] | int32 | per row: that move's id, its target's row |
| `context` | [24] | float32 | kind, position asked, the left position's choice already made |
| `context_ids` | [3] | int32 | acting row, the left choice's move id, the left choice's switch-in row |
| `actions` | [45, 46] | float32 | per turn action: estimates and facts for the asked position's Pokémon |
| `action_ids` | [45] | int32 | per turn action: the move id of its slot |
| `mask` | [90] | uint8 | legal actions, 1 = legal (turn and replace use 0–44) |

All float values are finite and inside the range stated for their column (section 2.4); no further
normalisation is needed. Ints are vocabulary ids (0 reserved) or row indices (−1 none), as each column
says.

### 2.1 Rows, positions and the acting Pokémon

- **Rows are the roster, not the field.** Rows 0–5 are our six in team order (the order of the team at
  preview), rows 6–11 their six in their preview order, at every decision of the game. A row never moves.
- **Where a Pokémon stands** is in its row (`on_field`: on the field, left, right) and in `pos_rows`, which
  gives for each position (0 ours left, 1 ours right, 2 theirs left, 3 theirs right) the row standing
  there, or −1.
- **The Pokémon being asked about** is `context_ids[0]`: the row at the asked position (−1 at preview).
- **Brought and seen.** `brought` is a one-hot of brought / not brought / unknown. Ours: picked at
  preview (unknown before the picks). Theirs: seen in play is brought; once four of theirs have been seen
  the other two are not brought; otherwise unknown. Ours also carry `brought_slot`: the slot s that switch
  action 40 + s brings in.
- **The two seats are mirrors.** What one seat sees about itself in rows 0–5 the other sees in rows 6–11
  to the extent it has been shown.
- A Pokémon is naturally one token, or one token plus four move tokens: `row_ids[:, 4:8]` and the move-slot
  columns of the row line up by slot. Ours: the move slots (move action slot m is `row_ids[r, 4 + m]`).
  Theirs: moves as shown, in the order they were first shown, so their slot numbers are not their real
  slots.

- **At a preview decision** (`kind` 0): `rows` and `row_ids` hold both rosters as preview shows them (ours
  in full with `brought` unknown; theirs species, form, types, base stats, possible abilities, 100% HP,
  whether a Mega is possible); `field` has only `alive`; `positions` is zeros and `pos_rows` all −1; `last`
  says nothing shown and `last_ids` is (0, −1); `context` has only `kind`, `context_ids` is (−1, 0, −1);
  `actions` and `action_ids` are zeros; `mask` is all 90 ones.

**Target locations and positions.** Location +1 is the foe's position 0 and +2 the foe's position 1, in
the foe's own order (the `positions` rows "theirs left" and "theirs right" use the same order: row 2 is
their position 0, row 3 their position 1). −1 is our position 0 (left), −2 our position 1 (right). The
two sides face each other mirrored: their position 0 stands across from our right position, their
position 1 across from our left. In doubles every foe is adjacent to both of our positions.

```
            their position 1 (+2)    their position 0 (+1)      <- "theirs right", "theirs left"
            our position 0 (−1)      our position 1 (−2)        <- "ours left", "ours right"
```

### 2.2 Per-action features

`actions[a]` describes turn action `a` (section 4) for the Pokémon at the asked position; a row of zeros
where the action is not legal. For a move action: the expected damage and the most damage as a share of
each target's current HP on the foe left, foe right and our ally (0 where the action does not hit it), the
move's priority for this Pokémon, accuracy, power, category, type as used (with -ate abilities, Weather
Ball), type multiplier on each foe, whether it hits more than one Pokémon as things stand, where it is
aimed, and whether the action Mega Evolves (then everything is computed for the Mega form). For a switch
action: the incoming Pokémon's best expected share on each foe, each foe's best expected share on it from
the moves they have shown, and whether it surely outspeeds or is surely outsped by each. `action_ids[a]`
is the move id of the action's slot.

The estimate is CG's constant-time damage estimate (the one the built-in players use) in doubles mode:
screens at 2732/4096 and the 0.75 spread modifier for a move that hits more than one target. A move at a
foe position that is empty, or holds a commanding Tatsugiri, goes to the other foe, as in the game; a
commanding Tatsugiri takes nothing from any move, though it still makes a spread move spread. A move at a
random foe counts each foe it can hit at its chance. Unknown opposing sets follow a fixed rule: neutral
nature, no stat points, no item unless shown.

### 2.3 Ids and vocabularies

Every vocabulary reserves 0. Sizes come from CG's tables, not constants: `doubles_obs_spec()["vocab"]` in
Python, `obs::vocab` in Rust. They are the singles contract's vocabularies (same numbering).

| Vocabulary | Size now | 0 means |
|---|---|---|
| species | 425 | pad / unknown |
| items | 180 | unknown (1 = known to hold nothing) |
| abilities | 320 | unknown / pad |
| moves | 526 | empty / none / unknown |

A later regulation appends rows to these tables (DD10): old ids keep their meaning, sizes grow. Build
embedding tables from the sizes the environment reports, and check them at load time. A trained model
then needs its embedding tables extended with the new rows (old rows kept); retraining on the old sizes is
not enough, and `champions_gym.neural` refuses a model whose vocabulary sizes differ from CG's. The singles
`learnset` table (`cg.learnset_table()`), if used, is the base regulation's table, one for all rulesets.

### 2.4 The exact column list

Generated from `obs/src/doubles/layout.rs`; a test fails when this list and the code disagree
(`obs/tests/doubles_contract.rs`). Python: `champions_gym.doubles_obs_spec()` gives the same list.
"Range" is the closed interval every value lies in.

<!-- columns:begin (generated from obs/src/doubles/layout.rs) -->
| Array | Shape | dtype | Range | Contents |
|---|---|---|---|---|
| `rows` | [12, 217] | float32 | -1.5 .. 2 | one row per Pokémon: 0..6 ours, 6..12 theirs, each in roster (team preview) order |
| `row_ids` | [12, 11] | int32 | 0 .. 1000000000 | per row: species, form, item, ability, 4 moves, 3 possible abilities |
| `field` | [59] | float32 | 0 .. 1 | weather, terrain, rooms, both sides' conditions, turn |
| `positions` | [4, 19] | float32 | 0 .. 4 | per position: ours left, ours right, theirs left, theirs right |
| `pos_rows` | [4] | int32 | -1 .. 11 | the row standing at each position, -1 empty |
| `last` | [12, 8] | float32 | 0 .. 1 | per row: what it did in the last completed turn |
| `last_ids` | [12, 2] | int32 | -1 .. 1000000000 | per row: the move id it used or could not use (0 none), its target's row (-1 none) |
| `context` | [24] | float32 | 0 .. 1 | the decision: kind, position asked, the left position's choice already made |
| `context_ids` | [3] | int32 | -1 .. 1000000000 | acting row (-1 at preview), the left choice's move id (0 none), the left choice's switch-in row (-1 none) |
| `actions` | [45, 46] | float32 | -1.5 .. 2 | per turn action 0..45: estimates and facts for the asked position's Pokémon; 0 where the action is not legal |
| `action_ids` | [45] | int32 | 0 .. 1000000000 | per turn action: the move id of its slot (0 for switch, pass and illegal actions) |
| `mask` | [90] | uint8 | 0 .. 1 | legal actions, 1 = legal: turn and replace use 0..45, preview all 90 |

`rows` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `own` | 0 .. 1 | 1 for our rows (0..6), 0 for theirs |
| 1–18 | `types` | 0 .. 1 | types as shown (multi-hot, engine type order); on the field the current types, else the form's |
| 19–24 | `base_stats` | 0 .. 1 | base stats of the shown form, hp atk def spa spd spe, /255 |
| 25–27 | `brought` | 0 .. 1 | one-hot: brought, not brought, unknown. Ours: picked at preview. Theirs: seen in play; not brought once four of theirs are seen |
| 28–31 | `brought_slot` | 0 .. 1 | ours: one-hot brought slot s (switch action 40 + s); theirs 0 |
| 32–34 | `on_field` | 0 .. 1 | on the field, at the left position, at the right position |
| 35 | `fainted` | 0 .. 1 | fainted |
| 36 | `hp` | 0 .. 1 | HP fraction: ours exact, theirs the shown whole percent / 100 |
| 37–42 | `status` | 0 .. 1 | one-hot brn frz par psn slp tox |
| 43–48 | `stats` | 0 .. 2 | ours: stats hp atk def spa spd spe / 400 (clip 2); theirs 0 (unknown) |
| 49–55 | `boosts` | -1 .. 1 | stat stages atk def spa spd spe acc eva as log2(multiplier) / 2 (clip -1..1); 0 off the field |
| 56–103 | `volatiles` | 0 .. 1 | shown volatiles (multi-hot, order VOL_NAMES); on the field only. commanding: a Tatsugiri inside its ally Dondozo (it cannot be hit and does not act); commanded: that Dondozo (+2 to five stats once, cannot switch out) |
| 104–105 | `mega` | 0 .. 1 | is a Mega form now; Mega Evolution possible (ours: 1 or 0; theirs: 1 stone shown, 0.5 item unknown and the species has a Mega, else 0; 0 once its side has Mega Evolved) |
| 106–108 | `known` | 0 .. 1 | item known, item known to be gone or none, ability known |
| 109–216 | `moves` | -1.5 .. 2 | 4 move slots x 27 (layout below): known, pp fraction (PP left / the slot's maximum PP; 0 for theirs), power x hits / 150 (clip 2), accuracy (1 never misses), priority / 5, spread (hits more than one), category one-hot (3), type one-hot (18). Ours: the move slots; theirs: moves shown, in the order shown |

`field` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `turn` | 0 .. 1 | turn number / 30 (clip 1); 0 at preview |
| 1–4 | `weather` | 0 .. 1 | one-hot sun, rain, sand, snow |
| 5 | `weather_strong` | 0 .. 1 | the weather is Desolate Land, Primordial Sea or Delta Stream |
| 6 | `weather_turns` | 0 .. 1 | turns since the weather was seen to start / 8 (clip 1) |
| 7–10 | `terrain` | 0 .. 1 | one-hot electric, grassy, misty, psychic |
| 11 | `terrain_turns` | 0 .. 1 | turns since the terrain was seen to start / 8 (clip 1) |
| 12–16 | `rooms` | 0 .. 1 | Trick Room, Gravity, Magic Room, Wonder Room, Fairy Lock |
| 17–21 | `rooms_turns` | 0 .. 1 | turns since each of F_ROOMS was seen to start / 5 (clip 1) |
| 22–30 | `side_own` | 0 .. 1 | our side: reflect, lightscreen, auroraveil, tailwind, safeguard, quickguard, wideguard, stealthrock, stickyweb |
| 31–32 | `layers_own` | 0 .. 1 | our side: Spikes layers / 3, Toxic Spikes layers / 2 |
| 33–37 | `turns_own` | 0 .. 1 | our side: turns since seen for reflect / 8, lightscreen / 8, auroraveil / 8, tailwind / 4, safeguard / 5 (clip 1) |
| 38–46 | `side_opp` | 0 .. 1 | their side, as side_own |
| 47–48 | `layers_opp` | 0 .. 1 | their side, as layers_own |
| 49–53 | `turns_opp` | 0 .. 1 | their side, as turns_own |
| 54–55 | `mega_used` | 0 .. 1 | we have Mega Evolved; they have Mega Evolved |
| 56–57 | `alive` | 0 .. 1 | our brought not fainted / 4; theirs: 4 minus their fainted / 4 |
| 58 | `seen` | 0 .. 1 | how many of theirs have been seen / 4 |

`positions` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0 | `occupied` | 0 .. 1 | a Pokémon not fainted stands here |
| 1–2 | `speed` | 0 .. 4 | effective speed lowest, highest / 500 (clip 4): ours exact; theirs from no stat points and a lowering nature to all points and a raising nature, the highest x1.5 while no item is known |
| 3–6 | `before` | 0 .. 1 | surely moves before position j (j in positions order) at equal priority: speed ranges do not overlap, Trick Room counted |
| 7–10 | `after` | 0 .. 1 | surely moves after position j at equal priority |
| 11–14 | `slot_conditions` | 0 .. 1 | at this position: Wish, Future Sight / Doom Desire, Healing Wish, Revival Blessing |
| 15–18 | `best_hit` | 0 .. 2 | best known move on the opposing left and right positions: expected share of the target's current HP, then the most it can deal (clip 2) |

`last` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0–3 | `did` | 0 .. 1 | in the last completed turn: one-hot nothing shown, a move, came in by its side's choice, could not move |
| 4–6 | `aim` | 0 .. 1 | its move's target: itself, its ally, a foe |
| 7 | `mega` | 0 .. 1 | it Mega Evolved in that turn |

`context` columns (last axis):

| Columns | Name | Range | Meaning |
|---|---|---|---|
| 0–2 | `kind` | 0 .. 1 | one-hot preview, turn, replace |
| 3–4 | `position` | 0 .. 1 | one-hot left, right: the position asked (0 0 at preview) |
| 5 | `first_made` | 0 .. 1 | the right position is asked and the left one's choice of this turn is made |
| 6–8 | `first_kind` | 0 .. 1 | the left choice as the engine plays it: one-hot move (a locked move at its real slot), switch, pass (no Pokémon, recharging, Struggle, a forced move outside its slots) |
| 9–12 | `first_slot` | 0 .. 1 | the left choice's move slot (one-hot) |
| 13–17 | `first_target` | 0 .. 1 | the left choice's target location one-hot -2, -1, 0, +1, +2 (a locked move: the location it keeps) |
| 18 | `first_mega` | 0 .. 1 | the left choice Mega Evolves |
| 19 | `first_filled` | 0 .. 1 | the environment filled the left choice (a locked move, recharging, no Pokémon to command, the one replace choice left) |
| 20–23 | `first_switch` | 0 .. 1 | the left choice's switch target, brought slot one-hot |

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
| 33–36 | `aim` | 0 .. 1 | one-hot: aimed at a foe, at its ally, at itself, no target chosen |
| 37 | `mega` | 0 .. 1 | the action Mega Evolves (and is scored as the Mega form) |
| 38–39 | `switch_hit` | 0 .. 2 | switch: the incoming Pokémon's best expected share on the foe left, right |
| 40–41 | `switch_taken` | 0 .. 2 | switch: the foe left's, right's best expected share on the incoming Pokémon (moves shown only) |
| 42–43 | `switch_faster` | 0 .. 1 | switch: the incoming Pokémon surely outspeeds the foe left, right |
| 44–45 | `switch_slower` | 0 .. 1 | switch: the incoming Pokémon is surely outsped by the foe left, right |

Id columns:

| Array | Column | Vocabulary | Meaning |
|---|---|---|---|
| `row_ids` | 0 | species | species brought to team preview |
| `row_ids` | 1 | species | form as shown now (Mega, other forms); the preview species until seen |
| `row_ids` | 2 | items | item: 0 unknown, 1 known to hold nothing |
| `row_ids` | 3 | abilities | ability: 0 unknown |
| `row_ids` | 4 | moves | move slot 0 (0 empty or unknown) |
| `row_ids` | 5 | moves | move slot 1 |
| `row_ids` | 6 | moves | move slot 2 |
| `row_ids` | 7 | moves | move slot 3 |
| `row_ids` | 8 | abilities | possible ability 1 of the shown form (ours: the known one) |
| `row_ids` | 9 | abilities | possible ability 2 (0 none) |
| `row_ids` | 10 | abilities | possible ability 3 (0 none) |
| `last_ids` | 0 | moves | move used or not used in the last completed turn |
| `last_ids` | 1 | row | its target's row |
| `context_ids` | 0 | row | the acting Pokémon's row (the Pokémon at the asked position; -1 at preview or an empty position) |
| `context_ids` | 1 | moves | the left position's chosen move (0 none) |
| `context_ids` | 2 | row | the left position's switch-in (-1 none) |

Move slot s of `rows` starts at column 109 + 27 s; inside a slot: known 0, pp 1, power 2, accuracy 3, priority 4, spread 5, category 6–8, type 9–26.

Type order (every type column): bug, dark, dragon, electric, fairy, fighting, fire, flying, ghost, grass, ground, ice, normal, poison, psychic, rock, steel, water.

Volatile order (`rows` volatiles): aquaring, attract, charge, confusion, curse, disable, dragoncheer, encore, flashfire, focusenergy, gastroacid, healblock, imprison, ingrain, leechseed, magnetrise, mustrecharge, octolock, partiallytrapped, powershift, powertrick, saltcure, smackdown, stockpile, substitute, syrupbomb, taunt, torment, uproar, yawn, trapped, protosynthesis, quarkdrive, banefulbunker, beakblast, destinybond, electrify, endure, focuspunch, followme, helpinghand, kingsshield, protect, ragepowder, roost, spikyshield, commanding, commanded.
<!-- columns:end -->

## 3. Where the arrays come from

```python
import champions_gym as cg
env = cg.DoublesEnv(None, games=1024, seed=1, threads=8)   # None: the 2,500 shipped teams (M-D open team sheets)
spec = cg.doubles_obs_spec()        # arrays, columns, id columns, vocabularies, volatile order
obs = env.observe()                 # cg.DoublesObs of [N, ...] arrays: rows ... mask, seat, kind, pos, decision
env.act(actions)                    # one action per game: 0..44 at turn/replace, 0..89 at preview
lab = env.labels()                  # decision id each action answered, and refused
obs = env.observe(out=obs)          # write into the same arrays
```

Arrays are numpy arrays when numpy is installed, otherwise typed `memoryview`s with the same shapes;
the extension writes into them directly and `torch.from_numpy` works on them without a copy. `observe`
runs on the environment's worker threads; the arrays are the same for any thread count. In Rust:
`DoublesEnv::observe_batch` (flat arrays for all games), `DoublesEnv::observe_game` (one game into an
`obs::doubles::DObs`), and `obs::doubles::observe_doubles(&DView, &Decision, first, &mut DObs)`.

## 4. Output: the action space

One number per decision (PROJECT.md DD8).

| Actions | Meaning | Legal for |
|---|---|---|
| 0–19 | move slot m at target t as `m * 5 + t`, t = 0..4 meaning locations −2, −1, 0, +1, +2 | turn |
| 20–39 | the same with Mega Evolution | turn |
| 40–43 | switch to brought slot 0–3 | turn, replace |
| 44 | pass | where the game offers it |
| 0–89 (preview) | `lead_pair * 6 + back_pair` | preview |

Target locations are Showdown's: +1 and +2 the foe's left and right positions, −1 and −2 our own left and
right positions (so for our left Pokémon −1 is itself and −2 its ally), 0 no target chosen (spread moves,
self moves, moves at a random foe). The mask allows only the locations the move can take. Struggle or a
forced move outside the move slots is action 2 (slot 0, location 0), then the only legal move action.
When the engine's options say the asked position's only move is Struggle (or a move outside its slots),
`actions[2]` is all zeros and `action_ids[2]` is 0: the action stands for no move slot. Otherwise action 2
is move slot 0 with no target and its row describes that move.

Preview: lead pair = one of the 15 unordered pairs of roster indices in ascending order, (0,1), (0,2), ...,
(4,5); back pair = one of the 6 unordered pairs of the remaining four, as indices into them in ascending
order: (0,1), (0,2), (0,3), (1,2), (1,3), (2,3). The leads stand left and right in roster order. Brought
slots are the leads (slots 0, 1) then the two in the back (slots 2, 3), each pair in roster order.
`cg.doubles_preview_action` and `cg.doubles_preview_picks` convert.

Worked examples:

- Our left Pokémon uses its second move (slot 1) on the foe's right position: 1 × 5 + 4 = **9**; the same
  with Mega Evolution: **29**.
- Earthquake in slot 2 (hits everything adjacent, no target chosen): 2 × 5 + 2 = **12**.
- Our right Pokémon uses Follow Me (slot 0, a self move): **2**. Our left Pokémon uses Pollen Puff (slot 3)
  on its ally: location −2, 3 × 5 + 0 = **15**.
- Switch to brought slot 3: **43**. Pass: **44**.
- Preview, leads roster 0 and 3, back roster 1 and 5: lead pair (0,3) is pair 2; the remaining four are
  1, 2, 4, 5 and the back pair is their indices (0,3), pair 2: 2 × 6 + 2 = **14**.

An action outside the mask raises an error before any game moves. A legal action the game refuses
(section 1) comes back as a new request.

## 5. Labels

Labels are kept minimal in 0.1: `env.labels()` after `env.act(...)` gives per game the `decision` id the
action answered (the `decision` of the observation it was chosen from) and `refused` (1 when the game
refused it and the seat is asked again). The action itself is the one passed to `act`. The opponent's
choices of the same turn are not given as labels in 0.1 (section 8). The game's outcome for value targets
is in `env.results()` (done, winner, turns, truncated), not here.

## 6. What the model must not assume

- No hidden information is present, with one exception: the mask of a position that is not the side's last
  in play tells the truth about a foe's not-yet-shown trapping ability or Imprison, as the game's own
  request does (section 1). The opponent's stats, unshown moves, item and ability are unknown until shown;
  their HP has the resolution of a whole percent; their stat columns are 0.
- Unknown is not zero-valued information: use `brought`, the `known` columns, id 0 and the move slots'
  `known` flag to tell "unknown" from "none".
- Damage, speed and switch features are estimates under the fixed rule for what is unknown (neutral
  nature, no stat points, no item unless shown; the speed range from no points and a lowering nature to all
  points and a raising nature, x1.5 while no item is known). They leave out redirection (Follow Me, Rage
  Powder, Lightning Rod, Storm Drain), Protect and Wide/Quick Guard, Helping Hand and ally abilities.
- `before` and `after` compare speed only; priority is per action (`actions` priority column).
- Their move slots are in the order shown, not their real slots.
- Rows of Pokémon not brought (ours) or not seen (theirs) exist; theirs hold only what preview shows.
- `last` is per Pokémon, its target given as a row (not a location): the target's position may have
  changed since.
- An opposing Illusion user is shown as the Pokémon it imitates (that row is marked brought and on the field,
  with the HP, status and boosts the game shows; its own row stays as before) until the disguise breaks or
  the imitated Pokémon comes in itself. Then the imitated row is put back as it was, and the Illusion
  user's row is seen, with the moves, item and ability it showed meanwhile. A disguised Pokémon that faints
  is shown as the imitated one fainting.

## 7. Versions

| Item | Value |
|---|---|
| Contract | 0.3 (2 Dec 2026: Commander. Two volatile columns, `commanding` on a Tatsugiri inside its ally Dondozo and `commanded` on that Dondozo, so rows are 217 wide; a move aimed at a commanding Tatsugiri is scored on the other foe. 0.2, 30 Nov 2026: the left choice is shown as the engine plays it; 0.1 showed a filled one as action 2) |
| Column tables | `obs/src/doubles/layout.rs` (`CONTRACT_VERSION` 0.3) |
| Widths | rows 217, row ids 11, field 59, positions 19, last 8 + 2, context 24 + 3, actions 46, mask 90 |
| Game data | CG's engine tables (as `MODEL.md` section 7), format `gen9championsvgc2026regmd`, Showdown `8a85dddf9` |
| Action layout | PROJECT.md DD8 |

A checkpoint should record the contract version, the widths and the vocabulary sizes it was trained with.
A change to the column tables changes widths or meanings and bumps this contract's version.

## 8. Not final

1. The opponent's choices of a turn are not labels yet (the singles contract has `opp_action`, `opp_prior`
   and truth labels); doubles has only `decision` and `refused`.
2. No availability prior for the opponent's actions (the singles `opp_prior`).
3. The doubles view does not show Perish Song counts (the engine writes no start row for it that the view
   reads), so no volatile column carries them.
4. The damage features leave out what section 6 lists.
5. Replace timing differs from singles 0.6 (section 1).
6. The column tables are a first proposal and will change with use.
7. Illusion: whom the Illusion user imitates is read from the party order after the step it came in, not
   at the moment it came in; the two differ only when both of that side's positions switch in that step
   and the second switch reorders the party behind it. When the Pokémon it would imitate stands on the
   field, it is shown as itself (Showdown would show two of the same Pokémon).
