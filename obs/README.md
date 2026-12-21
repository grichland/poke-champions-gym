# obs

The observation encoders. This file describes the singles observation: `obs::observe(&Battle, ReqKind,
&mut ObsBuffers)` fills a model's input arrays from a Battle (what one player knows). The layout is
version 0.7 of `contracts/MODEL.md` and is defined by `features_proposed.csv`, one line per feature (211
features, the contract's addendum included). `src/layout.rs` is generated from the CSV by
`tools/obs/gen_layout.py`, and `src/learnsets.rs` by `tools/obs/gen_learnsets.py` from Showdown's
Champions learnsets. Rerun both after the CSV or the game data changes.

The doubles observations live in `src/doubles/` and are specified by `contracts/MODEL-DOUBLES.md` (per
position) and `contracts/MODEL-DOUBLES-OPEN.md` (per seat, open team sheets).

## Two fills

- `observe_into(b, kind, ObsOut, true)`: the player's view. Every float that is unknown, or worked out from
  something unknown, is -1 (a missing one-hot is -1 in all its columns); unknown ids are 0; empty rows and
  empty move slots stay all 0. The opponent's stats are never known, so their stats (F2-4) and effective
  speed (F5-4), their switch-in cost (F10-x), and on every row the speed flags (F5-1.x), incoming hits
  (F5-5.x), damage and KO flags (F7-19.x, F7-20.x) and turn order (F7-21.x) are -1. Their moves' real type
  and priority (F7-14, F7-17) are -1 until their ability is shown. A Pokémon is "known" when its ability is
  known (ours: unless transformed into an unknown one) and, for theirs, also its item. Chance to hit (F7-16)
  is -1 until the row's Pokémon and the opposing active are both known; effectiveness (F7-18) until the
  row's Pokémon's ability is known and the opposing active is known (the attacker's item is not needed; a
  status move's effectiveness is 0). Transform copies all stats but HP: our transformed active shows
  its own HP but -1 for the five stats it copied from theirs and for its effective speed; their active transformed into ours shows our five stats (its HP stays -1) and its effective speed
  once its item (and copied ability) is known. A transformed active's switch-in cost is its own (it enters
  again as itself). Their grounded flag (F3-13) is -1 until their item and ability are known. In the
  field: the opposing active trapped (G1-2.3) is -1 while a trap applies and their item or ability is not
  known; their Mega left (G1-8.2) while one of theirs could hold a stone not shown; turns left of the
  weather, terrain and screens (G9-4, G2-9, G3-5.1-3, G3-6.1-3) while the setter's item is not known. The
  `missing` column of the CSV (`Feature::missing`) lists the features that can be -1.
- `observe_oracle_into(b, &Truth, kind, ObsOut, true)`: with the opponent's truth (`obs::Truth`: their six
  sets by preview slot and which three were brought). The Battle is revealed (`obs::reveal`), their real
  stats are used (a transformed active's copied ones), and their brought Pokémon not yet seen fill rows
  4-5. Nothing is -1.

For one decision the two fills differ only where the player's fill is -1, an empty row, an empty move slot
or an unknown id, with named exceptions: item gone (F2-2) while the item is unknown, a revealed move
outside the set (dropped by `reveal`), Transform, Illusion (the truth does not unmask a disguised Illusion
user: the oracle fill shows the disguise, and `opp_prior` and the labels follow the Battle's attribution),
and `opp_prior` (exact with the truth). `mask`, the field's decision block and `trapped` are those of `b`. The ability-changed flag (F3-12) is read from `b` as the
player has it, so it is the same in both fills.

## Shapes

One observation is nine plain arrays, each contiguous in C order (`ObsBuffers` is `#[repr(C)]`). For a
batch, `observe_into(b, kind, ObsOut { .. }, true)` writes the same arrays into caller-provided flat
slices, so a binding can pass slices of numpy or torch arrays of shape `[N, ...]` without copying per
element.

| Array | Shape | dtype | Contents |
|---|---|---|---|
| `rows` | [6, 312] | f32 | Pokémon rows: 0..3 ours, 3..6 theirs (order below) |
| `row_ids` | [6, 8] | i32 | per row: species, item, ability, 4 moves, the active's last move used |
| `field` | [86] | f32 | field vector, starting with the decision block (G10-x) |
| `last` | [45] | f32 | last completed turn, and how each side's action went (L4-x) |
| `last_ids` | [4] | i32 | our move, our switch-in species, their move, their switch-in species |
| `mask` | [14] | u8 | our legal actions (1 = legal) in the shared space below |
| `opp_prior` | [14] | f32 | how available each opponent action is, same space (`obs::opp_prior`); exact 0/1 with the truth; always one live entry |
| `opp_preview` | [6] | i32 | the opponent's six preview species (species vocabulary), preview order |
| `opp_preview_seen` | [6] | u8 | 1 once that preview member has appeared in battle |

Action space (both players, 14): 0-3 move slot 0-3 of the side's active, 4-7 the same with Mega Evolution,
8-10 switch to the side's token row 0-2 (ours: rows 0-2; theirs: rows 3-5), 11-13 never legal. Entries
0..10 of `mask` are `battle::legal`'s eleven actions. In `opp_prior`, entry 8 (their active's row) is 0 on
a turn; entry 0 stands for Struggle, a recharge and no opponent action at this step (we replace alone).
Their active's revealed moves are live (0 if shown disabled or out of PP) and so is every empty move slot
(1): a move not shown yet can be in any of them (the labels put it in its true slot, the rest of the set
filling the empty slots in set order); each Mega entry is its slot's value times 1, 0.5 (stone possible,
item unknown) or 0. A recharge leaves only entry 0. A lock the Battle believes in but cannot be sure
still holds (a locked or charging move, Encore, a Choice lock) never narrows: a locked or charging move's
slot is live (entry 0 when it is not one of the slots) and the other entries stay. Entry 0 is live whenever Struggle is possible (no
live move is surely usable: PP known left, not disabled, nothing shown that blocks it, not a transformed
Pokémon's copied move). The environment's oracle observation does not use this computation: there
`opp_prior` is the engine's options for the opponent at that step (`env::labels::engine_prior`), exact
and never contradicted by their choice; `opp_sets` use the computation above with the given sets.

Row order (`obs::row_order`, `obs::row_order_with(b, Some(&truth))`): rows 0..3 our three brought in pick
order (lead = row 0), so switch action 8 + p is row p; before the picks they are empty. Row 3 their active
(or the one that just left), then their brought ones seen, then (with the truth only) the brought ones not
yet seen, each in preview order; without the truth a row of theirs not yet seen is empty. Our and their
not-brought Pokémon are not in the rows. The active Pokémon is marked by its is_active column (F3-9).
Matchup, damage and move-slot features are computed for each row against the opposing active, whatever
its row (a bench row as if it were the one acting).

Decision block (`obs::decision(b, kind)`, G10-x): the decision type (normal turn, our own pivot move,
forced exit, Revival Blessing choice, fainted replacement) and three flags (the opposing active has yet to
act this turn, the opponent is choosing a replacement at the same moment, the outgoing Pokémon passes
something on). A replace request read after the rows of its turn is classified from them; one asked before
them (an order a live game client can deliver, `ctx.unread`) from our own choice this turn: the two opponent flags are 0, and
the passes-on flag is still set from our choice (Shed Tail, or Baton Pass with a stat stage or a passable
volatile on our active at the turn's start).

The addendum of contract 0.7 sits at the end of each block, so the offsets of the features before it
are those of the base layout: per row F6-3 entries, F3-12
ability changed, F3-13 grounded, F4-5 HP estimated, F4-6 PP uncertain, timers F9-1.3-11 (confusion,
Disable, partial trap, Yawn, Magnet Rise, Heal Block, Throat Chop, Syrup Bomb, Uproar), and F3-14 the
last move id (`row_ids[:, 7]`); in the field G1-2.3 the opposing active trapped, G1-8.1-2 Mega left per
side, G2-8.1-3 Gravity, Magic Room, Wonder Room elapsed, G9-4 / G2-9 weather / terrain turns left,
G3-5.x / G3-6.x screens, Tailwind and Safeguard turns left; in `last` L4-1.x / L4-2.x missed, failed,
protected, hits, effectiveness, the reason it could not move, confusion self-hit and dragged in.
`env/tests/field_agreement.rs` checks the turns left, grounded and trapped columns against the engine.

Column offsets: `obs::layout` (one constant per feature id, e.g. `layout::F3_1`, `<ID>_LEN` for features
wider than one, and `FEATURES` with block, offset, size, encoding, range and `missing`). Move-slot features
sit at `MOVE_BASE + MOVE_STRIDE * slot + offset` (128 + 42 * slot).

Id vocabularies (`obs::vocab`), every one with 0 reserved:

| Vocabulary | Size | Numbering |
|---|---|---|
| species | 425 | 0 pad / unknown; `SpeciesId(i)` is i + 1 (424 species and forms, Megas included) |
| moves | 526 | 0 empty / none / unknown; `MoveId(i)` is i (525 moves) |
| items | 180 | 0 unknown; 1 known to hold nothing; `ItemId(i)` is i + 1 (178 items) |
| abilities | 320 | 0 unknown / pad; `AbilityId(i)` is i (319 abilities, "No Ability" included) |

The learnset table (M2-1) is fixed, not part of each observation: `obs::learnset_table(&mut [u8])` fills a
[425, 526] u8 table (species id x move id, 1 = can learn).
