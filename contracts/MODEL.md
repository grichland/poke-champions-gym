# CG model contract

Version 0.7, draft, 1 Dec 2026 (Reg M-D folded in 2 Dec). Owned by CG. What a model receives from CG at each decision and what it
must return. Written for whoever builds the network: it fixes the data, not the architecture.

0.7 replaces the observation of 0.6 (never released; everything since folds into it): six Pokémon rows
instead of twelve, one action space of 14 for both players, two fills of one layout (the player's view
with −1 for what is unknown, and the same layout filled from the opponent's sets), damage as min-max
ranges, turn-order flags, and a contract for a two-stage model (section 10). An addendum (1 Dec, still
0.7) appends columns read from what the Battle already holds: entries, ability changed, grounded, more
timers, the last move id, the opposing trap, Mega left, rooms elapsed, turns left of timed field effects
and how each side's last action went. Regulation M-D (2 Dec, still 0.7: nothing has been trained on 0.7)
brings back three volatile bits (Magma Storm, Thunder Cage, Slow Start), so a Pokémon row is 312 floats,
and grows the vocabularies with the new species, moves, items and ability.

The same arrays are produced in training (Battles built from the engine's events) and live (Battles built
from the phone's battle log), by the same functions, `obs::observe_into` and `obs::observe_oracle_into`. A
model built against this contract needs no other code from CG.

## 1. What a decision is

CG asks one seat for one decision at a time. The input describes a **Battle**: what that one player knows.
It is not the engine's full state. In the player's fill (section 2) anything the game has not shown that
player is unknown, never guessed.

| Kind | Code | Asked when | Answer |
|---|---|---|---|
| turn | 1 | a normal turn | a move, a move with Mega Evolution, or a switch |
| replace | 2 | our Pokémon fainted, used a pivot move, was forced out, or we chose Revival Blessing | a switch |

- **Team preview is not a model task.** The engine keeps its preview stage, but the environment answers
  it itself, before any observation is returned: with a picker passed to `BatchEnv(..., picker=...)`
  (section 4), or by default a seeded random three. No preview request, preview mask or preview label
  reaches the model.
- **No request without a real choice.** Locked into a move, charging, recharging, and the Struggle-only
  case are answered by the environment (`auto_locked`); the model is not asked.
- **A replace decision shows the current state.** In training (`BatchEnv(..., replace_before_rows=False)`,
  the default since 0.7) a replace request comes after the rows of the turn it ends: the Battle holds the
  opponent's move, the damage, the faint, our pivot move. The decision block of `field` (section 3) says
  why the replacement is asked. Live, the phone asks before it has read those rows: the Battle is the
  turn's start and the decision type is read from our own choice (section 8). `replace_before_rows=True`
  reproduces the phone's order in training.

## 2. Two fills of one layout

Every array has one layout and two ways to fill it.

| Fill | Rust | Python | What is known |
|---|---|---|---|
| player's view | `obs::observe_into` | `oracle=False` (default) | what the game has shown this player, as on the phone |
| with the truth | `obs::observe_oracle_into` (`obs::Truth`) | `oracle=True` (the game's real sets) or `opp_sets=...` (provided sets, section 10) | also the opponent's three brought sets: moves, item, ability, nature, stat points |

**Missing values, player's fill.**

- A float that is unknown, or worked out from something unknown, is **−1**. A missing one-hot is −1 in all
  its columns. Ids unknown are **0**. Empty rows and empty move slots stay all **0**.
- Only the 38 features with `missing = yes` in the CSV (`Feature.missing`; their range starts at −1) can
  be −1 this way. Elsewhere −1 is a real value (a stat stage of −6 is −1 in F3-4.x).
- The opponent's stats are never shown, so on every row (ours and theirs): damage min and max, the four KO
  flags, incoming hits, surely faster / slower and the four turn-order flags are −1; on their rows their
  six stats (F2-4.x) and effective speed (F5-4) are −1.
- Real type and real priority of a move: −1 until the user's ability is known (ours are always known).
- Chance to hit (F7-16): −1 until the attacker and the opposing active are both known; effectiveness
  (F7-18): −1 until the attacker's ability is known and the opposing active is known. "Known" means its
  ability is known and, for theirs, also its item (the calculation reads both: Compound Eyes, No Guard,
  Wide Lens, Bright Powder, immunity abilities).
- Switch-in cost (F10-1, F10-2): ours known; theirs −1 until the truth.
- Grounded (F3-13): theirs −1 until its item and ability are known.
- Field: the opposing active trapped (G1-2.3) is −1 while a trap applies and their item or ability (Shed
  Shell, Run Away, Shadow Tag; under our Arena Trap what grounds it) is not known, or while our ability,
  copied by Transform and not shown, could trap; their Mega (G1-8.2) is −1 while one of their alive brought
  Pokémon could hold a stone not shown; turns left of the weather, terrain and screens (G9-4, G2-9,
  G3-5.1–3, G3-6.1–3) are −1 while the setter's item as the effect began (the extending rock, Terrain
  Extender, Light Clay) is not known.
- Our own stats and effective speed are known.
- Columns that do not apply (no opposing active, a fainted row) are 0 in both fills, not −1.

**With the truth** nothing is −1. The Battle is revealed (`obs::reveal`: their brought sets fill unknown
items, abilities and move slots), their real stats are used, and their brought Pokémon not yet seen fill
rows 4–5.

**Alignment, held by a test.** For one decision, every element that differs between the two fills is −1,
an empty-row or empty-slot 0, or id 0 in the player's fill, except these named cases:

- F2-2 (item gone): `reveal` makes an unknown item "gone, none" when the true set holds nothing, so F2-2
  is 1 with the truth while the player's fill shows 0 with item id 0.
- A revealed move outside the set (a called move) is dropped by `reveal`.
- Transform.
- Illusion: the truth does not unmask a disguised Illusion user (section 9), so the oracle fill shows it
  as its disguise (the disguise's set, stats, effective speed, grounded flag and turn-order flags, not the
  engine's), and `opp_prior` and the labels then follow the Battle's attribution of the active.
- `opp_prior` (exact 0 or 1 with the truth, section 6).

`mask`, the decision block and `trapped` are those of the Battle in both fills. The field and last-turn
blocks are the same in both fills but for the field's −1 columns above.

## 3. Input arrays

Per decision, nine arrays plus three scalars. In a batch each gains a leading dimension N.

| Array | Shape | dtype | Contents |
|---|---|---|---|
| `rows` | [6, 312] | float32 | one row per Pokémon: 0–2 ours, 3–5 theirs |
| `row_ids` | [6, 8] | int32 | per row: species, item, ability, moves 0–3, last move used (active only) |
| `field` | [86] | float32 | decision block, turn, weather, terrain, rooms, both sides' conditions, tendencies, pending effects, their trap, Mega left, turns left |
| `last` | [45] | float32 | what each side did in the last completed turn and how it went |
| `last_ids` | [4] | int32 | our move, our switch-in species, their move, their switch-in species |
| `mask` | [14] | uint8 | our legal actions, 1 = legal (section 5) |
| `opp_prior` | [14] | float32 | how available each opponent action is (section 6) |
| `opp_preview` | [6] | int32 | the opponent's six preview species (species vocabulary), preview order |
| `opp_preview_seen` | [6] | uint8 | 1 once that preview member has appeared in battle |
| `seat`, `kind`, `decision` | scalar | uint8, uint8, int64 | seat 0 or 1; kind 1 turn, 2 replace; decision number, unique within its game |

The old separate preview mask and `action_mask` [71] are gone: `mask` is what `act` accepts.
In Python these are the fields of `champions_gym.Tensors`, in this order: `rows`, `row_ids`, `field`,
`last`, `last_ids`, `mask`, `opp_prior`, `opp_preview`, `opp_preview_seen`, `seat`, `kind`, `decision`
(shapes and dtypes in `champions_gym.SHAPES` and `champions_gym.DTYPES`).


One fixed table, not per decision: `learnset` [425, 526] uint8, species id × move id, 1 = can learn. It may
be used as a constant buffer (for example to mask a prediction of the opponent's moves). It is the base
regulation's table, one for all rulesets.

All float values are finite and inside the range stated for their feature (mostly 0 to 1; stat stages −1
to 1; stats, damage and power up to 2; effective speed up to 4; −1 for missing). No further normalisation
is needed.

### Row order

- Rows 0–2: the three Pokémon we brought, in pick order (row 0 is our lead). Switch action 8 + p brings in
  row p.
- Row 3: their active (or the one that just left the field). Then their brought Pokémon seen so far, then
  (with the truth only) their brought Pokémon not yet seen, each in preview order. In the player's fill a
  row of theirs not yet seen is empty (all 0, ids 0).
- Pokémon not brought (our three and their three) are not in the rows. The opponent's six preview species
  are in `opp_preview`.
- The active Pokémon of each side is marked by `is_active` (F3-9, column 115).
- The two seats of one game are mirrors: what one sees in rows 0–2 about itself, the other sees in rows
  3–5 to the extent it has been shown.

### Inside a Pokémon row (312 floats)

| Columns | Group | Features |
|---|---|---|
| 0–17 | identity | F1-1 types, multi-hot over 18 |
| 18–23 | identity | F1-2.1–6 base stats hp atk def spa spd spe, /255 |
| 24 | build | F2-2 item gone |
| 25–30 | build | F2-4.1–6 stats hp..spe, /400 clip 2 (theirs −1 without the truth; a transformed active's five but HP are those of the form it copied, kept when the copied Pokémon changes form after) |
| 31 | build | F2-5 is ours |
| 32 | condition | F3-1 HP fraction (theirs in whole percent) |
| 33–38 | condition | F3-2 status one-hot: brn frz par psn slp tox |
| 39 | condition | F3-3 status counter: sleep turns lost /5, bad-poison turns /5 |
| 40–46 | condition | F3-4.1–7 stat stages atk def spa spd spe accuracy evasion, log2(multiplier)/2 |
| 47–109 | condition | F3-5 volatile bits, 63 (order of `obs/src/vols.rs` `VOLS`) |
| 110–112 | condition | F3-6.1 first turn out, F3-6.2 preparing, F3-6.3 must recharge |
| 113 | condition | F3-7 protect counter /3 |
| 114 | condition | F3-8 turns on field /10 |
| 115 | condition | F3-9 is active |
| 116 | condition | F3-11 is Mega |
| 117 | knowledge | F4-4 was lead |
| 118–120 | evidence | F6-1 biggest hit taken, F6-2.1 moved-first count /5, F6-2.2 moved-second count /5 |
| 121–122 | matchup | F5-1.1 surely faster, F5-1.2 surely slower than the opposing active |
| 123 | matchup | F5-4 effective speed /400, clip 0..4 (section 8) |
| 124–125 | matchup | F5-5.1 incoming hit min, F5-5.2 incoming hit max (section 8) |
| 126–127 | switch-in | F10-1 entry-hazard HP loss, F10-2 KO on entry (section 8) |
| 128–295 | moves | 4 slots × 42: slot s starts at 128 + 42·s |
| 296–297 | timers | F9-1.1 turns since Encore began, F9-1.2 since Taunt began, /3 clip 1 |
| 298 | evidence | F6-3 times it entered the field /4, clip 1 (as in 0.6) |
| 299 | condition | F3-12 ability changed: its ability now is not its own (Skill Swap, Role Play, Trace, Mummy, Entrainment, Worry Seed, Simple Beam, Transform...); active only; read from the rows, the same in both fills |
| 300 | condition | F3-13 grounded (`players::view::grounded`): the active as it is now, a bench row as it would enter (its own ability, no volatiles); theirs −1 until item and ability are known; 0 for a fainted row |
| 301–302 | knowledge | F4-5 HP is the Battle's estimate (a silent Regenerator heal), F4-6 PP uncertain (a lock that may have ended silently) |
| 303–311 | timers | turns since it began, active only, clip 1: F9-1.3 confusion /4, F9-1.4 Disable /4, F9-1.5 partial trap /5, F9-1.6 Yawn /2, F9-1.7 Magnet Rise /5, F9-1.8 Heal Block /2 (Psychic Noise), F9-1.9 Throat Chop /2, F9-1.10 Syrup Bomb /4, F9-1.11 Uproar /3 |

### Inside a move slot (42 columns, at 128 + 42·s + offset)

| Offset | Part | Features |
|---|---|---|
| 0–17 | facts | F7-14 real type one-hot (−ate abilities, Normalize, Weather Ball, Terrain Pulse) |
| 18–20 | facts | F7-2 category one-hot: physical special status |
| 21 | facts | F7-15.1 power at fewest hits, base power × hits /150, clip 2 |
| 22 | facts | F7-15.2 power at most hits, the same |
| 23 | facts | F7-16 real chance to hit the opposing active, 0..1 (never-miss = 1) |
| 24 | facts | F7-17 real priority, (priority + 7) / 14 |
| 25–27 | facts | F7-6.1 pivot, F7-6.2 setup, F7-6.3 heal or drain |
| 28 | state | F7-7 PP fraction |
| 29–30 | state | F7-8.1 disabled, F7-8.2 locked in (our active only) |
| 31 | damage | F7-18 real effectiveness, multiplier / 4 (ability immunities included; status moves 0) |
| 32–33 | damage | F7-19.1 damage min, F7-19.2 damage max |
| 34–37 | damage | F7-20.1 KO on min, F7-20.2 KO on max, F7-20.3 two-hit KO on min, F7-20.4 two-hit KO on max |
| 38–41 | turn order | F7-21.1 first for sure, F7-21.2 last for sure, F7-21.3 and F7-21.4 the same with Mega Evolution |

Power hits come from the move's dex data, without abilities: single-hit 1/1, fixed n n/n, 2–5 hits 2/5,
multi-accuracy moves 1/n (Triple Axel 1/6, Population Bomb 1/10). A row's moves are against the opposing
active, bench rows too (as if that Pokémon were the one acting). An empty or unknown slot is all 0 with
move id 0. The move columns of a row and that row's four move ids line up by slot, so a Pokémon is one
token, or one token plus four move tokens.

### Field (86 floats)

| Columns | Group | Features |
|---|---|---|
| 0–4 | decision | G10-1 decision type one-hot: normal turn, our own pivot move, forced exit, Revival Blessing choice, fainted replacement |
| 5–7 | decision | G10-2.1 the opposing active has yet to act this turn; G10-2.2 the opponent is choosing a replacement at the same moment; G10-2.3 the outgoing Pokémon passes something on |
| 8 | global | G1-1 turn /30 |
| 9 | global | G1-2.2 trapped (from the same options as `mask`) |
| 10–11 | global | G1-4.1, G1-4.2 alive count, ours and theirs, /3 |
| 12–26 | weather etc. | G2-1 weather one-hot (sun rain sand snow), G2-2 strong, G2-4 terrain one-hot (electric grassy misty psychic), G2-5 terrain elapsed, G2-6.1–4 Trick Room, Gravity, Magic Room, Wonder Room, G2-7 Trick Room elapsed |
| 27–40 | our side | G3-1.1–5 Reflect, Light Screen, Aurora Veil, Tailwind, Safeguard; G3-1.7–10 Stealth Rock, Spikes /3, Toxic Spikes /2, Sticky Web; G3-2.1–5 elapsed for the first five |
| 41–54 | their side | G3-3.x, G3-4.x, the same fourteen |
| 55–62 | tendencies | G6-1.1–4 ours, G6-2.1–4 theirs: switch, protect, setup, attack rate |
| 63–67 | pending | G9-1 weather turns since start; G9-2.1 our Wish, G9-2.2 our Future Sight; G9-3.1, G9-3.2 theirs |
| 68 | global | G1-2.3 the opposing active cannot switch out (section 8) |
| 69–70 | global | G1-8.1 we can still Mega Evolve, G1-8.2 they can (section 8) |
| 71–73 | rooms | G2-8.1–3 Gravity, Magic Room, Wonder Room elapsed /5 |
| 74–75 | turns left | G9-4 weather, G2-9 terrain: turns left /8 (section 8) |
| 76–85 | turns left | G3-5.1–5 ours, G3-6.1–5 theirs: Reflect, Light Screen, Aurora Veil, Tailwind, Safeguard, turns left /8 |

### Last turn (45 floats + 4 ids)

| Columns | Features |
|---|---|
| 0–7 | ours: L1-1 action one-hot (move, switch, none), L1-2.2 moved first, L1-3.1 damage taken, L1-3.2 faint count, L1-3.3 revealed item, L1-3.4 revealed ability |
| 8–15 | theirs: L1-4, L1-5.2, L1-6.1–4, the same |
| 16 | L3-2 first turn |
| 17–30 | ours, how its action went: L4-1.1 missed, .2 failed, .3 blocked by protection, .4 hits /5, .5–.7 effectiveness super / resisted / immune (all 0 for neutral or no damaging move), .8–.12 could not move: asleep, frozen, fully paralysed, flinched, another reason (Truant, attraction, recharge, Disable, Taunt, no PP ...), .13 hurt itself in its confusion, .14 dragged in |
| 31–44 | theirs: L4-2.1–14, the same |

`last_ids`: L2-1.1 our move, L2-2.1 our switch-in species, L2-1.2 their move, L2-2.2 their switch-in
species.

### Ids and vocabularies

Every vocabulary reserves 0. Use these sizes for embedding tables. They follow the engine's tables (ids of
`data/ids.json`, which a later regulation only appends to), so they grow when ids are added; existing ids
keep their meaning. A trained model then needs its embedding tables extended; `champions_gym.neural`
refuses a model whose vocabulary sizes differ from CG's.

| Vocabulary | Size | 0 means | Used in |
|---|---|---|---|
| species | 425 | pad / unknown | `row_ids[:, 0]`, `last_ids[1]`, `last_ids[3]`, `opp_preview` |
| items | 180 | unknown (1 = known to hold nothing) | `row_ids[:, 1]` |
| abilities | 320 | unknown / pad | `row_ids[:, 2]` |
| moves | 526 | empty / none / unknown | `row_ids[:, 3:7]`, `row_ids[:, 7]` (F3-14 last move used), `last_ids[0]`, `last_ids[2]` |

The possible-abilities ids of 0.6 (`row_ids[:, 7:10]`) are gone. The numbering is CG's own, stable for a
given data version (section 11); not Showdown's or poke-env's. Reg M-D appended 32 species, 10 moves,
12 items and 1 ability to the tables (species 393 → 425, moves 516 → 526, items 168 → 180, abilities
319 → 320); every earlier id keeps its meaning. The vocabulary sizes in the CSV's notes
column are stale; the sizes above (and `cg.VOCAB`) are the ones to use.

### The exact column list

The authoritative list is the generated layout: `champions_gym.FEATURES` in Python (`obs::layout::FEATURES`
in Rust) gives, for every feature id, its block, offset, size, encoding, range and `missing`. It is
generated from `obs/features_proposed.csv` (211 rows). Build the model from `FEATURES` and the array
shapes, not from hard-coded column numbers.

## 4. Where the arrays come from

`env.observe_tensors()` gives every game's arrays for the seat that must act, shaped [N, ...];
`env.act(actions)` takes one action 0–13 per game. `champions_gym.tensors(battle)` gives the same arrays
for one Battle; `Game.tensors` and `game_tensors` for games outside a `BatchEnv`. All four take
`opp_sets=` (section 10); all but `cg.tensors(battle)` also take `oracle=` (a lone Battle has no truth to
reveal; give it `opp_sets=` instead). Arrays are plain contiguous buffers; `torch.from_numpy` works on
them without a copy. `BatchEnv(..., threads=K)` steps and observes the games on K cores; the games played
are the same for any K.

- **Picker.** `BatchEnv(..., picker=...)` chooses each side's three: `None` (default) a seeded random
  three from the env seed, game index and episode (reproducible); a built-in player's name (picked in
  Rust); a callable `picker(battle) -> three roster indices, lead first` (the `Player.teampreview`
  signature); or a pair, one per seat. Preview is resolved at construction and inside every `act`, so
  `observe_tensors`, `masks` and `act` only ever see turn and replace decisions. A picker that raises
  inside `act` lets the error propagate; the games it left at preview are asked again at the start of
  the next `act`, `observe_tensors`, `masks` or `pending`, so the environment stays usable.
  Live, a Session asks its Player's `teampreview`; its `fallback` built-in player answers when the Player
  has none, raises, or gives picks that are not three different roster indices (LIVE.md, README).
  In Python: `picker=None` or `"random"`; a name in `champions_gym.BUILTIN_PLAYERS` or a `BuiltinPlayer`
  (answered in Rust); a callable, a Player's bound `teampreview`, or a Player object (its `teampreview`);
  or a pair `(seat 0's, seat 1's)` of these. `env.picker` reports each seat's. A callable's picks that are
  not three different roster indices 0–5 raise ValueError.
- **Replace order.** `replace_before_rows` defaults to False (section 1).
- **Oracle training.** With `oracle=True` the environment can be made with `rule="state"`: `mask` is then
  the engine's legal options and the field's `trapped` reads the same options. Without the oracle, and
  live, `mask` is the player's view.
- **Built-in players.** `env.builtin_actions("tower")` gives, per game, the action (0–13) tower takes at
  the pending decision; `env.act(actions, opponent="tower")` lets tower answer for every game waiting on
  the seat that is not the game's `agent_seat`. `BatchEnv(..., team_weights=...)` draws teams with given
  weights per file index; `env.team_errors` lists teams that could not be read.

```python
import champions_gym as cg
env = cg.BatchEnv("teams.json", games=256, seed=1, picker=None)
obs = env.observe_tensors(oracle=True)   # .rows .row_ids .field .last .last_ids .mask .opp_prior .opp_preview .opp_preview_seen .kind .seat .decision
env.act(actions)                          # [N] in 0..13
lab = env.labels()                        # [N, 2, ...]; use lab.valid and lab.decision
t = cg.tensors(env.battle(0))             # one Battle -> the same arrays, unbatched
cg.FEATURES["F3-1"].columns(); cg.VOCAB; cg.SHAPES; cg.learnset_table()
```

## 5. Output: the action space

One space of 14 actions for both players, from that player's side:

| Action | Meaning |
|---|---|
| 0–3 | use the move in slot 0–3 of that side's active |
| 4–7 | the same move with Mega Evolution |
| 8, 9, 10 | switch to that side's token row 0, 1, 2 (ours: rows 0, 1, 2; theirs: rows 3, 4, 5) |
| 11, 12, 13 | never legal |

- `mask` [14]: entries 0–10 are the legal actions of the request (`battle::legal`, or the engine's with
  `rule="state"`), 11–13 are always 0. An action outside the mask is refused. A turn may offer moves,
  Mega moves and switches; a replace only switches.
- Move actions refer to the move slots of the row with `is_active` set; switch action 8 + p to row p.
- A choice the game refuses despite the mask (a hidden trapping ability, Imprison on an unrevealed move)
  comes back as a new request with that action removed from the mask. A switch refused for a hidden
  trapping ability stays out of the mask while that opposing Pokémon remains on the field.
- The model returns `scores` [14] (or any action index); the gym masks and picks.

## 6. `opp_prior`: the opponent's available actions

`opp_prior` [14] is in the same space, seen from the opponent's side: 0–3 their active's move slots, 4–7
with Mega, 8 their row 3 (their active, so 0 on a turn), 9 and 10 their rows 4 and 5, 11–13 always 0. It
is an **input**: 0 impossible, 1 certain, in between an estimate.

- **`oracle=True`** (the real game's sets, `BatchEnv` and `Game`): the engine's legal choices for the
  opponent at that step, exact 0 or 1 and never contradicted by what they choose.
- **`opp_sets`** (provided sets): computed from the Battle with those sets revealed, 0 or 1. It never
  rules out a choice the real game allows, except while an Illusion is up, but it can leave live a choice
  the game would refuse (PP and locks the Battle cannot be sure of). So with the true sets fed back it can
  differ from the `oracle=True` value (section 10, item 4).
- **Player's fill.** Moves: a revealed move is 1, or 0 if shown disabled or out of PP; every empty slot is
  1 while fewer than four moves are revealed (a move not yet seen can be in any of them: the labels put it
  in its true slot, the rest of the set filling the empty slots in set order). Mega: as the plain move,
  times 1 if the stone has been shown, 0 if another item has been shown, the species has no Mega or that
  side has already Mega Evolved, 0.5 while unknown. A shown Assault Vest (not under Magic Room or Klutz)
  makes their revealed status moves 0; an item not shown rules nothing out. Switches: a seen, unfainted bench Pokémon is 1, a
  fainted one 0, an empty row 4 or 5 (a brought one not yet seen) 1. All switches are 0 while their active
  is shown trapped (our Shadow Tag, Arena Trap or Magnet Pull count once their item and ability are
  known). A lock the Battle believes in (a locked or charging move, Encore, a Choice lock) never narrows:
  its slot is live and the other entries stay. Only a recharge narrows, to entry 0. A true label never
  falls on a 0 entry of the player's `opp_prior`, except while an Illusion is up (tested).
- **Always at least one live entry.** Entry 0 stands for Struggle, a recharge, or no opposing action at
  this step, and is live whenever one of those is possible. At a replace, when they replace at the same
  moment only their replacements are live; when we replace alone, entry 0 is the only live entry.

Intended use: add log(`opp_prior`) to the opponent head's logits (`opp_scores`, section 10).

## 7. Labels

For every decision CG also gives what both players chose in that game turn. **Labels for training, never
inputs.** They are filled in once the turn has resolved, so they arrive with the next observation of that
game (or with the game's end).

| Array | Shape | dtype | Contents |
|---|---|---|---|
| `own_action` | [] | int8 | the action this seat took, 0–13 |
| `opp_action` | [] | int8 | the opponent's choice in the same 14 space, from this seat's side |
| `opp_forced` | [] | uint8 | 1 when the opponent had nothing to choose (locked, charging, recharging, Struggle) |
| `opp_move` | [] | int32 | move id of the move chosen or forced; 0 for a switch or no action |
| `opp_shown` | [] | uint8 | 1 if the battle log showed that choice to this player during the turn |
| `opp_true_slot` | [3] | int8 | preview slot (0–5) of each of their brought Pokémon |
| `opp_true_moves` | [3, 4] | int32 | four move ids; revealed moves in their slots, the rest in set order after them |
| `opp_true_item` | [3] | int32 | item id (1 = holds nothing) |
| `opp_true_ability` | [3] | int32 | ability id |
| `opp_true_nature` | [3] | uint8 | the engine's nature index 0–24 (section 10) |
| `opp_true_points` | [3, 6] | uint8 | stat points hp atk def spa spd spe |

- **No-action cases.** `opp_action` is the opponent's live `opp_prior` entry when it had no choice: the
  locked move's slot, or 0 for Struggle, a recharge, or no opposing action at this step (we replace
  alone). `opp_forced` and `opp_move` tell these apart: with no opposing action at this step both are 0;
  locked, charging or recharging gives `opp_forced` 1 and the move (0 for a recharge). A refused
  decision's label has `refused` 1, `opp_action` -1 and nothing else (`opp_true_slot` all -1).
- **Indexing of `opp_true_*`.** By their token row in the truth order: index 0 = row 3 (their active),
  then rows 4, 5 as the truth fill orders them. In the player's fill, seen Pokémon sit in the same rows;
  an unseen one's row is empty. `opp_picks` (0.6) is gone. The shapes match `opp_sets` (section 10), so
  labels can be fed back as inputs.
- **Switch labels.** Opponent action 8 + k names its token row k in the observation the label belongs to,
  in the truth order. Two unseen brought Pokémon are two empty rows in the player's fill, in preview order.
- **A chosen action is not always a performed one.** A player can choose a move and faint, flinch, sleep
  or be dragged out before using it. The label is always the choice; `opp_shown` is 0 when the log never
  revealed it. In recorded phone battles only `opp_shown` = 1 cases can be labelled: to train a head that
  will later be fitted to live games, restrict the loss to them.
- **Same turn, both seats.** Seat 0's `opp_*` labels are seat 1's choice of that same turn and the other
  way round.
- **Matching.** Every request has a `decision` number, unique within its game. `env.labels()` is called
  after `env.act(...)` and returns arrays shaped [N, 2, ...] with `valid` (1 where that seat's decision
  was completed by this `act`), `decision` (the observation the label belongs to) and `refused` (1 when
  the action was refused and the seat is asked again; such a label carries no opposing fields).
- The game's outcome (`done`, `winner`, turns) is in the environment's results, not here.

## 8. Definitions

**Damage ranges** (F7-19.x, F7-20.x, F5-5.x). Fractions of the **defender's max HP**, clipped 0..2.
- min = lowest standard roll × fewest hits (`Hit::min_frac`); max = highest roll × most hits
  (`Hit::max_frac`). No critical hits; a miss is not an outcome (accuracy is F7-16).
- KO on min: min ≥ the defender's current HP fraction; KO on max: max ≥ it. Two-hit KO: 2 × min, 2 × max.
  No healing or residual damage counted between. Current HP enters only through these flags.
- A row's moves are against the opposing active; incoming hit min / max on a row = the opposing active's
  best known move into that row by min and by max (each its own best, possibly different moves).
- Status moves: damage 0, flags 0, effectiveness 0. The damage calculation applies screens, weather,
  terrain and the abilities and items it knows (among them Choice Band and Choice Specs × 1.5, a known
  Assault Vest × 1.5 Sp. Def, Toxic Boost × 2, and Flash Fire's boost while its volatile is on, also after
  Mega Evolution or another change of ability).
- Without the truth all of these are −1. With it: min ≤ max, KO on min ⇒ KO on max, KO ⇒ two-hit KO.

**Effective speed** (F5-4, `players::view::speed`): stat stages, paralysis, Tailwind, Choice Scarf, Iron
Ball, Swift Swim / Chlorophyll / Sand Rush / Slush Rush, Surge Surfer, Quick Feet, Unburden (× 2 while
holding no item after losing it on the field), Slow Start (× 0.5 to the end of turn 5 for a lead, wherever
its entry is written, and to the end of turn T + 5 for one that came in during or after turn T),
Protosynthesis / Quark Drive when Speed is the boosted stat (× 1.5). The last three are read for the
active Pokémon only. In Reg M-D, Slow Start has a legal holder (Regigigas); Protosynthesis and Quark Drive
have none. Trick Room is not in the column; it is applied in the flags.

**Surely faster / slower** (F5-1.x): against the opposing active by effective speed, Trick Room applied.
A tie sets neither.

**Turn order** (F7-21.x): this move against **every** move the opposing active has (its known moves; with
the truth its set). Order: real priority, then effective speed, Trick Room reverses speed.
- First for sure: before every one of their moves in every case; last for sure: after every one. Ties
  and cases that depend on their choice set neither.
- If the opponent can Mega Evolve this turn (holds its stone, its side has not Mega Evolved) a flag must
  hold for both of its forms.
- F7-21.3 / F7-21.4: the move used with Mega Evolution (the Mega form's speed and ability; the fractional
  priority of the form before evolving). Equal to F7-21.1 / F7-21.2 when this Pokémon cannot Mega Evolve
  now.
- Within one priority level: Stall (every move) and Mycelium Might (status moves) move last; Quick Claw
  and Quick Draw (non-status moves) may move first at random, so a flag they could contradict is never
  set. Legal in Reg M-D: Quick Claw, Quick Draw (Galarian Slowbro), Stall (Sableye); Mycelium Might has
  no legal holder.
- Bench rows: as if that Pokémon were the one acting against the opposing active.

**Switch-in cost** (F10-x): HP lost to entry hazards on coming in, as a fraction of max HP: Stealth Rock
1/8 × Rock effectiveness, Spikes 1/8, 1/6, 1/4 for 1–3 layers when grounded (the engine's rounding, at
least 1 HP each); 0 with Magic Guard or Heavy-Duty Boots; Toxic Spikes and Sticky Web count nothing. KO
on entry: loss ≥ current HP fraction. Theirs −1 until the truth.

**Opposing active trapped** (G1-2.3): it cannot switch out by a trap on it (Mean Look and the like, a
partial trap or Octolock while its user is in, No Retreat, Ingrain), Fairy Lock, or our Shadow Tag (not
against Shadow Tag), Arena Trap (when grounded) or Magnet Pull (a Steel type), unless our ability is
suppressed by Gastro Acid; never a Ghost; Shed Shell (not under Magic Room or Klutz) and Run Away free it.
Our ability copied by Transform and not shown traps only if the copied form has a trapping ability among
its own. A locked move or a recharge is not counted here (F3-5, F3-6.3 show them). 0 with no opposing
active.

**Mega left** (G1-8.x): the side has not Mega Evolved and an alive brought Pokémon of it holds the stone of
its species. Theirs: 1 with a revealed stone on an alive one; 0 once they Mega Evolved or when none of
their alive brought Pokémon can be holding one (seen ones whose item is shown or whose species has no
Mega; while fewer than three were seen, every preview member not seen counts as possibly brought).

**Turns left** (G9-4, G2-9, G3-5.x, G3-6.x): the end-of-turn passes left, this turn's included (once this
turn's end has passed, it no longer counts), over 8; the engine's remaining duration. From the duration
and the turn it began: weather and terrain 5, 8 when the Pokémon that set it (`Timed.by`, by a move or an
ability) held the matching rock or a Terrain Extender as it began (`Timed.item`, `SideCond.item`);
Reflect, Light Screen, Aurora Veil 5, 8 with the setter's Light Clay; Tailwind 4; Safeguard 5. An effect
set before turn 1 counts from turn 1. Strong weathers never end: 1. An item lost before the effect began
does not extend it; one lost after still does. An item not shown then is learnt when it is shown later
and has not changed since; one given away unshown (Trick, a theft) stays not known (−1; the oracle fill
takes their set's item). With no setter recorded the base duration is used. Rooms have elapsed columns
only (G2-7, G2-8.x).

**Decision block** (G10-x), read from the Battle and the request:
- At a replace with the turn's rows in: Revival Blessing (our active chose it), else fainted replacement
  (our active fainted), else our own pivot move (U-turn, Volt Switch, Flip Turn, Parting Shot, Chilly
  Reception, Baton Pass, Shed Tail; also their Parting Shot our Magic Bounce reflected, which makes our
  active its user), else forced exit (Eject Button, Emergency Exit, Wimp Out, Red Card, Roar-like).
- G10-2.1: their active is on the field, alive, and has not acted this turn (on a normal turn: 1 when it is
  alive). Hurting itself in its confusion is acting. One taken out before acting by its own Emergency Exit,
  Wimp Out or Eject Button (against our pivot move both sides switch, and its action never comes) gives 0.
  G10-2.2: a fainted replacement while their active also fainted and they have Pokémon left (their switch
  at the same moment for another cause, a pivot move against our Emergency Exit, does not set it). G10-2.3:
  Shed Tail, or Baton Pass with a stat stage or a passable volatile.
- In the phone's order (replace asked before the turn's rows): Revival Blessing if we chose it, pivot if
  we chose a pivot move, else fainted replacement (a forced exit cannot be seen). The two opponent flags,
  G10-2.1 and G10-2.2, are 0; G10-2.3 is still set from our own choice (Shed Tail, or Baton Pass with a
  stat stage or a passable volatile on our active as the Battle holds it, at the turn's start).

## 9. What the model must not assume

- The player's fill has no hidden information: the opponent's stats, unrevealed moves, item and ability
  are unknown until shown, and everything worked out from them is −1. A model that plays from the
  player's fill has no damage numbers.
- −1 means missing only in features marked `missing`; 0 is not "unknown" (use −1 and id 0).
- Opposing HP has the resolution of a whole percent, in both fills; critical hits are not marked.
- Illusion is shown as its disguise: until its `-end illusion` row the opponent's Illusion user is the
  Pokémon it imitates, in both fills (the truth fills sets, it does not unmask). The illusion bit of F3-5
  is set only on our own rows, while our Illusion user is disguised.
- F3-5 has 63 volatile bits: the 24 of 0.6's 87 that nothing legal in Reg M-D can set were removed
  (`docs/investigation/findings/obs07-dead-volatiles.md`). Reg M-D brought back three that Reg M-C had
  removed: `magmastorm` and `thundercage` (partial traps by those moves) and `slowstart` (its ability
  shown and its five turns not over). A later regulation that makes another legal brings its column back,
  which changes the layout.
- Unburden's speed bit is a heuristic (the item lost while the Pokémon never left the field).
- Live Battles can be incomplete (rows the phone failed to read), and a live replace decision sees the
  turn's start. A model should not depend on any single feature being exact.

## 10. Two-stage contract

Stage 1 reads the player's fill (`oracle=False`) and predicts the opponent's build: its targets are the
`opp_true_*` labels (section 7: preview slot, moves, item, ability, nature, stat points of their three
brought, by token row). Stage 2 reads the observation filled with an opponent build and has two heads
of 14: our action and the opponent's predicted action.

The build stage 2 sees can come from any source; the gym treats them alike:

| Source | How it reaches the gym | Where |
|---|---|---|
| Simulator (the real sets) | `oracle=True`, or `opp_sets=env.labels().opp_sets(seat)` (the same arrays, guarantee 4) | training only |
| Model (stage 1) | stage 1's prediction written into `opp_sets` | training and live |
| Heuristic | any rule written into `opp_sets` (for example each species' most common set) | training and live |

Only the opponent's build comes from the source; everything else (HP, boosts, field, what has happened,
what has been revealed) is the battle's own. Training stage 2 on a mix of the real sets and stage 1's
predictions makes it robust to wrong guesses; live, only a model or a heuristic is available.

1. **Inputs.** `rows` [6, 312], `row_ids` [6, 8], `field` [86], `last` [45], `last_ids` [4], `mask` [14],
   `opp_prior` [14], `opp_preview` [6], `opp_preview_seen` [6] (sections 3, 5, 6).
2. **`opp_sets`.** An argument of `BatchEnv.observe_tensors`, `Game.tensors`, `game_tensors` and
   `cg.tensors(battle)`. Arrays indexed by their token row (index 0 = row 3, their active); a batch adds
   a leading N:

   | Field | Shape | dtype | Rule |
   |---|---|---|---|
   | preview slot | [3] | int8 | 0–5; the row's own slot for a Pokémon already seen; the three distinct |
   | moves | [3, 4] | int32 | move ids in the species' learnset; 0 empty |
   | item | [3] | int32 | item id; 1 = no item |
   | ability | [3] | int32 | one of the species' abilities |
   | nature | [3] | uint8 | the engine's nature index 0–24, below |
   | points | [3, 6] | uint8 | hp atk def spa spd spe, at most 32 each, at most 66 in all |

   In Python: `champions_gym.OppSets(slot, moves, item, ability, nature, points)`, a NamedTuple of arrays
   in this order (any sequence of six C-contiguous buffers of these dtypes is accepted). In `slot`, -1
   means not given; a game whose three slots are -1 gets the player's view. `new_opp_sets(N)` makes empty
   ones; `env.labels().opp_sets(seat)` gives the true sets of the decisions the last `act` labelled (seat:
   0, 1, or one per game). In the item field 0 means not given. `champions_gym.NATURES` lists the names in
   index order.
   Nature index (alphabetical): 0 adamant, 1 bashful, 2 bold, 3 brave, 4 calm, 5 careful, 6 docile,
   7 gentle, 8 hardy, 9 hasty, 10 impish, 11 jolly, 12 lax, 13 lonely, 14 mild, 15 modest, 16 naive,
   17 naughty, 18 quiet, 19 quirky, 20 rash, 21 relaxed, 22 sassy, 23 serious, 24 timid. The neutral
   fallback is 23 (serious).
3. **Fallbacks.** Revealed facts always win. Each fallback below counts one:
   - slot: a row the Battle shows must name its slot, the others distinct brought ones not seen yet; a
     wrong one takes the Battle's slot (or the first free one not seen) and none of that row's guesses;
   - moves: an unknown id, a move guessed twice or outside the learnset is dropped; a revealed move the
     guess leaves out is added (with four guessed: the revealed moves only); more than four: the first
     four. A revealed move left out is no fallback (it is dropped, as `oracle=True` does) when another
     of their preview Pokémon could have Illusion and learn it, or the Pokémon revealed a calling move
     (Sleep Talk, Copycat, Metronome, Assist, Me First, Mirror Move, Nature Power);
   - item: a Mega Stone of another species gives the item shown or none; an item that contradicts the
     shown one gives the shown one, except while items may have moved in that game (Trick, Switcheroo,
     Thief, Covet, Bestow, Pickpocket, Magician or Pickup on our brought sets or revealed on theirs, or
     another of their preview Pokémon could have Illusion); a Pokémon that Mega Evolved held its stone;
   - ability: one that contradicts the shown one gives the shown one (after Mega Evolution the ability
     shown is the Mega form's, which contradicts no ability of the base species); one not of the species,
     or a Mega form's ability without that Mega's stone as the item, gives the species' first;
   - nature outside 0–24: neutral (23); points over the limits: none.
   Fallbacks are counted per game and returned to the caller as `env.last_opp_sets_fallbacks` (int32
   [N], rewritten by every `observe_tensors`; 0 without `opp_sets`). `Game.tensors` sets
   `game.last_opp_sets_fallbacks`; `game_tensors(..., set_fallbacks=buf)` writes an int32 [N];
   `Game.tensors` and `cg.tensors(battle)` with `return_fallbacks=True` return `(tensors, count)`.
   The checks are those of `env/src/opp_sets.rs` and `env/src/from_battle.rs` (`opp_spec`).
4. **Guarantee, held by a test.** `opp_sets` equal to the true sets (the `opp_true_*` labels fed back in)
   gives the `oracle=True` arrays element for element, with zero fallbacks, for every array except
   `opp_prior` (there the oracle takes the engine's options and `opp_sets` the computation of section 6;
   the label's choice is live in both). It holds for legal sets; the `stage3` team mode's sets always fall
   back.
5. **Output: two heads of 14.**

   | Head | Shape | Required | Live entries | Training label |
   |---|---|---|---|---|
   | `scores` | [14] | yes | `mask` | `own_action` |
   | `opp_scores` | [14] | no | `opp_prior` | `opp_action` |

   The gym masks `scores` and picks (section 5). `opp_scores` is the opponent's predicted action in the
   same space from their side (section 6); a policy run by `champions_gym.neural` returns it in its
   `extras` as `"opp_scores"`, where it is logged and not used to choose. There is no action matrix: each
   decision labels one pair of actions, which trains two heads, not 196 cells.
6. **Edges.** At least one entry of `opp_prior` is live (a locked-in move's slot; entry 0 for Struggle,
   a recharge, or no opposing action at this step). Where the opponent had no action at this step (we
   replace alone) `opp_action` is the stand-in 0: at a replace decision (`kind` 2) entry 0 means exactly
   this, since a replacing opponent can only switch (8–10). Leave those decisions out of the `opp_scores`
   loss. A forced opponent (`opp_forced` 1) has one live entry and
   teaches nothing either. The results give the winner, for a value head.
7. **Left to the model:** how the two heads are built and combined (for example `opp_scores` feeding the
   `scores` head), how stage 1's output becomes one build (for example the most likely value of each
   field, masked to what is legal: the learnset table, the species' abilities, the stat-point limits 32
   and 66), and which build sources stage 2 trains on.
8. **Self-check.** `champions_gym.neural`'s self-check covers the 14-wide mask and scores.

The two stages train separately: the fill passes through the damage calculation, so no gradient flows
from stage 2 into stage 1. A game built by `game_from_battle(battle, opponent=guesses)` stays the tool for
stepping and searching from a guessed build; stage 2's input comes from `opp_sets`.

## 11. Versions

| Item | Value |
|---|---|
| Contract | 0.7, 1 Dec 2026: this document. 0.6, 19 Nov 2026: a replace decision before its turn's rows (now `replace_before_rows=True`) |
| Feature list | `obs/features_proposed.csv`, 211 rows, 2 Dec 2026 (with the addendum and Reg M-D's three volatile bits), sha256 `5a0c876d2b7b18616d7f9122c303b50a36c81ec5c6b261cff4fb86058cde18d0` (the file's bytes, CRLF) |
| Widths | rows 6 × 312, row ids 6 × 8, field 86, last 45 + 4, mask 14, opp_prior 14, opp_preview 6 + 6; move slot 42 at 128 + 42·s |
| Actions | 14 for both players |
| Vocabularies | species 425, items 180, abilities 320, moves 526 |
| Game data | Showdown `champions` mod at commit 8a85dddf9, format `gen9championsbssregmd` |
| Live event contract | `contracts/LIVE.md` 0.9 |

A checkpoint should record the feature-list hash and the vocabulary sizes it was trained with; CG exposes
both. A change to the feature list changes widths or meanings and bumps this contract's version.

## 12. Not final

1. 0.7 is a draft and not released. The decisions behind it are `PROJECT.md` section 11 (OB7-x).
2. Decision flags G10-2.2 and G10-2.3 never occurred in random test Battles (hand-built tests cover them),
   nor did most last-turn outcome flags (L4-x) and the Heal Block, Throat Chop, Syrup Bomb and Uproar
   timers (`obs/tests/addendum.rs` covers them).
   The phone's order cannot show a forced exit (section 8).
3. Reward and episode signals (`done`, `winner`, per-game results) are part of the environment interface,
   not of this contract.
