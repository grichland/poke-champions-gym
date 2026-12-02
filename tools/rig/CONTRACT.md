# Test rig contract

The rig checks the engine against Pokémon Showdown (mod `champions`, formats `gen9championsbssregmd` and
`gen9championsvgc2026regmd`, commit `8a85dddf9`; the tapes and rig files were re-recorded there on 2 Dec 2026, after
Reg M-C at `c0845f33d`). Two programs speak the same JSON-lines protocol on stdin and stdout, one request line in,
one reply line out:

- `tools/showdown-oracle/oracle.js` (Node): Showdown in-process. The reference.
- `engine` binary `rig` (Rust): our engine.

A driver (`tools/rig/`) sends both the same battle and compares what comes back. This file is the contract
between the three. Development only: nothing the simulator ships depends on it (PROJECT.md, G3).

## 1. Conventions

- Sides are `p1` and `p2`.
- A side brings 3 of its 6. **Slot** = position in the brought order, 0, 1, 2; slot 0 is the lead. A slot
  never changes during the battle, whatever is active. (Showdown reorders its list on every switch; the
  oracle translates.)
- Ids are Showdown ids: lower case, letters and digits only (`makeitrain`, `garchompmegaz`, `focussash`).
- All HP and stats are integers. Nothing is rounded for comparison.
- A duration is the number of that side's future end-of-turn steps the effect will still be present for,
  counted after the current turn's end-of-turn step has run. 0 never appears: an effect with nothing left is
  absent. Both programs convert their own counters to this.

## 2. Requests

Every request has `op` and `id` (battle id chosen by the driver). Every reply has `ok`. On failure:
`{"ok": false, "error": "..."}`; the battle is left unchanged.

### `new`
```
{"op":"new","id":"b1","seed":[1,2,3,4],
 "teams":{"p1":[set x6],"p2":[set x6]},
 "picks":{"p1":[4,0,2],"p2":[1,5,3]}}
```
`set` is Showdown's set object: `{species, item, ability, moves:[4 names], nature, evs:{hp,atk,def,spa,spd,spe},
level:50, gender}`. `evs` holds Champions stat points. `picks` are indices into the six, lead first. Reply:
`{"ok":true,"state":S,"options":O}` with the battle at the first decision of turn 1 (after the leads'
entry effects).

### `step`
```
{"op":"step","id":"b1","choices":{"p1":"move 1","p2":"switch 2"},"force":[event,...]}
```
`choices`: `move N` (N = 0-3, position in the set's move list), `move N mega`, `switch S` (S = slot), or
omitted for a side that has no decision (`options` says who decides). `force` is optional: without it the
program draws from its own seeded generator; with it every random event must come from the list, in order
per event key (section 5), and the program fails with `error: "tape"` if it needs an event that is not
there or is left with one it did not use. Reply: `{"ok":true,"events":[...],"state":S,"options":O,"log":[...]}`.
`events` are the random events that happened (section 5). `log` is free text for people (Showdown's protocol
lines; the engine may leave it empty).

A step runs until some side has a decision: a normal turn, or a replacement after a faint or a pivot move.

### `release`
Drops the battle.

## 3. Options (`O`)

```
{"p1":{"kind":"turn","moves":[0,1,3],"mega":true,"switches":[1,2]},
 "p2":{"kind":"wait"}}
```
`kind`: `turn` (normal decision), `replace` (must switch: `switches` only), `wait` (no decision), `done`.
`moves`: positions that may be chosen now (not disabled, has PP). `mega`: every listed move may also be
chosen with Mega Evolution. `switches`: slots that may come in; empty when trapped. Struggle: `moves` is
`["struggle"]`.

## 4. Snapshot (`S`)

```
{"turn": 3, "ended": false, "winner": null,
 "weather": {"id":"sandstorm","left":3},           // id "" when none; left null when permanent
 "terrain": {"id":"","left":0},
 "rooms": {"trickroom":2},                        // also gravity, magicroom, wonderroom
 "sides": {"p1": SIDE, "p2": SIDE}}
```
`winner`: `"p1"`, `"p2"`, `"tie"` or null.

SIDE:
```
{"active": 0,                                      // slot of the active Pokémon
 "megaUsed": false,
 "conditions": {"stealthrock":1,"spikes":2,"toxicspikes":1,"stickyweb":1,
                "reflect":4,"lightscreen":2,"auroraveil":1,"tailwind":3,"safeguard":2,"mist":1},
 "wish": {"left":1,"hp":150},                      // absent when none
 "futuresight": {"left":2},                        // absent when none
 "pokemon": [MON, MON, MON]}                       // by slot
```
Hazards give their layer count; timed conditions give their duration; absent conditions are omitted.

MON:
```
{"species":"garchompmegaz", "baseSpecies":"garchomp",
 "types":["dragon"], "ability":"levitate", "baseAbility":"roughskin",
 "item":"garchompitez",                           // "" when none or used up
 "hp":183, "maxhp":183, "fainted": false,
 "stats":{"atk":182,"def":115,"spa":100,"spd":105,"spe":169},   // before stages and modifiers
 "status":"slp",                                  // "", brn, par, slp, frz, psn, tox
 "statusData":{"turns":2},                        // slp: turns of sleep left; tox: stage; frz: attempts left
 "moves":[{"id":"earthquake","pp":10,"maxpp":10,"disabled":false}, ...],
 "boosts":{"atk":0,"def":0,"spa":0,"spd":0,"spe":0,"accuracy":0,"evasion":0},   // active only, else zeros
 "volatiles":{"substitute":{"hp":45},"encore":{"left":2,"move":"swordsdance"},"confusion":{"left":3},
              "leechseed":{}, "taunt":{"left":2}, "choicelock":{"move":"earthquake"}, ...},
 "lastMove":"earthquake",                         // "" when none since entry
 "activeTurns": 2}                                 // 0 for benched
```
Volatiles are keyed by Showdown's condition id. Each program lists every volatile it holds on the active
Pokémon, with `left` where the condition has a duration and the extra fields Showdown's condition state
carries when they affect play (`hp`, `move`, `layers`, `counter`). Bookkeeping that never affects play is
omitted. A program that has no concept of a volatile simply never lists it: the comparer reports that as a
difference, which is the point.

## 5. Events

A random event the battle consumed, in the order consumed:
```
{"key":"accuracy","side":"p1","move":"focusblast","hit":0,"value":false}
```
`side` is the side whose action or Pokémon the event belongs to. `hit` is the hit number of a multi-hit
move, from 0. `value` is the outcome.

| key | value | when |
|---|---|---|
| `speedtie` | side that goes first | two actions tie in order |
| `accuracy` | true = hits | a move with a numeric accuracy is checked |
| `crit` | true = critical hit | each damaging hit |
| `roll` | 0-15; damage factor is `100 - value` percent | each damaging hit that rolls |
| `hits` | number of hits | a move with a variable number of hits |
| `secondary` | true = happens; with `index` (position in the move's secondary list) | each chance effect of a move |
| `fullpara` | true = cannot move | paralysed Pokémon acts |
| `thaw` | true = thaws | frozen Pokémon acts |
| `sleepturns` | number of turns | sleep starts |
| `confusionturns` | number of turns | confusion starts |
| `confusionhit` | true = hits itself | confused Pokémon acts |
| `lockturns` | number of turns | Outrage-style lock starts |
| `trapturns` | number of turns | partial trap starts |
| `protect` | true = succeeds | Protect-family move used in a row |
| `proc` | true = triggers; with `effect` (id of the ability, item or move) | any other chance trigger (Static, Quick Claw, Shed Skin, Effect Spore, ...) |
| `pick` | chosen value; with `effect` | any other random choice (random switch-in for Roar, Dire Claw's status, ...) |

Showdown draws a number even when the outcome is certain (a 100% secondary, accuracy 100, the first Protect).
The oracle reports only events with more than one possible outcome, and when forced it answers the certain
ones itself. An event the oracle cannot classify is reported as
`{"key":"raw","effect":"<current effect id>","kind":"random|chance|sample|shuffle","args":[...],"value":...}`
so nothing is lost; raw events are a to-do list for the classifier, not a failure.

Each event also carries `p`, the probability of its value, when the program knows it. The comparer uses `p`
to check probabilities (step 7's randomness check).

## 6. What the comparer reports

Per step: options equal or not (per side, per field); the snapshot fields that differ, with both values;
events one program reported and the other did not. Per run: the summary line of `tools/rig/driver.py`
(battles and steps identical, failures by kind), and with `--rows` the battle-log row comparison
(`tools/rig/rows.py`, `tools/rig/rows_report.py`).

## 7. Settled after the first build (17 Nov)

Both programs were built to sections 1 to 6. These points were unclear or could not be met as written; this
is what holds now. Where this section and an earlier one disagree, this one wins.

1. `new` accepts `force` and returns `events` and `log`, like `step` (lead entry can draw: speed ties, procs).
2. A tape error carries `detail`. In force mode `move`, `hit`, `index` and `effect` must match as well as the
   key and side.
3. `speedtie` has `side: null` and `value` = the side that goes first. A tie between two effects on one side
   gives `effect` = the id of the one that goes first.
4. A move's own guaranteed stat change that Showdown rolls for is `secondary` with `index: "self"`. A
   confusion self-hit's damage roll is `roll` with `move: "confusion"`.
5. Durations: each program reports its own raw counter. The resolver keeps Showdown's counters; its export
   is in `rig/src/newsim.rs`.
   `sleepturns` and `statusData.turns` follow Showdown's counter (the value minus one is the number of
   turns the Pokémon cannot move).
6. No weather or terrain is `{"id":"","left":0}`: the one place a 0 appears.
7. `rooms` lists every field-wide condition by Showdown id. `futuresight` sits on the target's side and
   carries `move`. Other slot conditions (Healing Wish, Lunar Dance) go into `conditions`.
8. A fainted Pokémon has status `""`. `baseSpecies` is the species it was brought as.
9. `statusData`: `turns` for sleep and freeze, `stage` for bad poison.
10. `disabled` on a move is true for any reason it cannot be chosen (Disable, Taunt, Encore, Choice lock,
    no PP). When a Pokémon is locked into Recharge or Struggle, `options.moves` is `["recharge"]` or
    `["struggle"]` and the choice is `move recharge` / `move struggle`.
11. Revival Blessing: the `replace` options list fainted slots.
12. Who owns a duration event: sleep, confusion and trap turns belong to the affected Pokémon's side; lock
    turns to the user's side.
13. The engine rig also answers `options` (current options only).
14. (Removed: `turn` and `activeTurns` were kept by the rig for the first engine, which did not track them.)

## 8. Settled after the resolver's stage 2 (17 Nov)

1. A tie between two effects on one side: `effect` is `"a+b"` (the two ids in Showdown's list order) and
   `value` is the id of the one that goes first. This replaces 7.3's wording.
2. A tie of three or more is reported as Showdown's raw shuffle draws with absolute indices. CG reproduces
   Showdown's handler list for that event, including statuses of fainted active Pokémon, so the indices mean
   the same thing in both.
3. Confusion `left` is Showdown's counter. `pick` values may be strings (an id). A move the Pokémon is locked
   into that is not one of its four moves is given by id in `options.moves`.
4. Imprison is not expressed: Showdown hides which moves it disables, offers them, and rejects the choice.
   Until the contract has a "choice refused" reply, Imprison stays out of the test pools. (CG needs that
   reply anyway: see PROJECT.md, "A choice the Battle allows but the game refuses".)
5. The snapshot does not hold everything that drives rules or draws (speed as modified, who attacked whom
   this turn, last move's result, stat-change flags, newly-switched flags, Substitute HP at a half point).
   Both programs keep these internally; a difference in them shows up one step later in fields the snapshot
   does hold, or as a tape error. Fields are added to the snapshot when a difference proves hard to trace.

## 9. Choices the game offers and refuses (stage 4, 17 Nov)

Showdown's request hides some restrictions until a player runs into them: a trap by an ability (Shadow Tag,
Arena Trap, Magnet Pull) leaves the switches offered, and Imprison leaves the moves it disables offered. Choosing
one is refused; the request is updated to show it unavailable, and the player chooses again. The game does the
same (PROJECT.md, "A choice the Battle allows but the game refuses"). Both programs express it this way:

1. `options` stays the truth: `moves` and `switches` list what is accepted now. A side with a move decision may
   also carry `"hidden": {"switches": [slots], "moves": [positions]}`: choices the request offers that will be
   refused. It is absent when both lists are empty.
2. A `step` whose choice for a side is in that side's `hidden` replies `{"ok": true, "refused": {"p1":
   "trapped"}, "events": [], "state": S, "options": O, "log": []}` (`"disabled"` for a move). Nothing is
   played, for either side: both choose again. Only what was refused is revealed: a refused switch removes the
   hidden switches, a refused move removes that move from `hidden.moves` (the others stay hidden). A new
   request (the next turn) hides them again.
3. A locked move is never hidden. When every move is disabled, some of them hidden, any move choice is
   Struggle (Showdown's chooseMove): `moves` is `["struggle"]` and `hidden.moves` is empty.
4. A move slot's `disabled` in the snapshot is the truth (7.10), hidden disables included.
5. The driver draws a hidden choice now and then (`--stage4`, `--focus4`); both programs must refuse it with the
   same reason and leave the same state and options.

## 10. Items and Mega Evolution (stage 5, 17 Nov)

1. Item volatiles carry the state that affects play, as Showdown keeps it: `choicelock` its `move`, `metronome`
   its `lastMove` (`""` before the first move) and `numConsecutive`, `gem` its `left` (it ends with the turn);
   `fling` lasts only until the next Update and is never seen at a decision.
2. The `pick` of a forced switch has `effect: "redcard"` when the attacker is the one dragged out (the oracle's
   dragIn site), otherwise the move, or `"dragin"` when no move is running (a Red Card used by Future Sight's
   hit at the end of the turn).
3. The engine rig's `coverage` reply also carries `items`: per item id, the handler runs that changed something.
4. The driver's `--stage5`, `--focus5` and `--real` battles (tools/rig/driver.py) and the scripted battles of
   `tools/rig/scenarios.py` use only the requests above.

## 11. Doubles

Doubles uses the requests above (`new`, `step`, `release`) with the additions below; nothing in sections 1 to 10
changes for singles (a singles battle is answered byte for byte as before). Format: Showdown's
`gen9championsvgc2026regmd` (`[Gen 9 Champions] VGC 2026 Reg M-D`: mod `champions`, gameType doubles, Flat Rules,
bring 6 pick 4, level 50, Item Clause, Species Clause), rules unchanged. Its Open Team Sheets rule only prints
client buttons and does not affect play; the doubles `log` leaves out those `|uhtml|` / `|uhtmlchange|` lines and
the wall-clock `|t:|` lines.

### 11.1 Positions, slots, locations

- **Slot**: index in the brought order, 0-3, never changes (section 1). `picks` has four indices into the six; the
  first two lead: `picks[0]` stands at position 0, `picks[1]` at position 1.
- **Position**: 0 = left, 1 = right; Showdown's `a` and `b` (`p1a`, `p1b`).
- **Target location** (DD3, Showdown's `getLocOf`), relative to the Pokémon choosing: `+1` the foe at position 0,
  `+2` the foe at position 1, `-1` our position 0, `-2` our position 1, `0` no target. The minus locations are
  absolute: for the Pokémon at position 1, `-1` is its ally and `-2` is itself.
- **Pokémon id** in events: `"<side>:<slot>"`, for example `"p2:1"`.

### 11.2 `new`

```
{"op":"new","id":"d1","format":"gen9championsvgc2026regmd","seed":[1,2,3,4],
 "teams":{"p1":[set x6],"p2":[set x6]},"picks":{"p1":[2,4,3,5],"p2":[0,1,3,2]}}
```
`"gameType":"doubles"` without `format` means the same format. Without either, the battle is singles. Reply as in
section 2 (`state`, `options`, `events`, `log`).

### 11.3 Choices (`step`)

```
{"op":"step","id":"d1","choices":{"p1":["move 1 0","move 3 -1 mega"],"p2":["move 3 +1","switch 2"]}}
```
One string per position, position 0 first (a single comma-separated string is accepted too). Forms:

| Choice | Meaning |
|---|---|
| `move N T` | move N (0-3, position in the set's move list) at location T (`+1`, `+2`, `-1`, `-2`, `0`) |
| `move N T mega` | the same with Mega Evolution |
| `move <id> 0` | a locked move, `recharge` or `struggle` when `options` lists it by id (`move 0 0` also works) |
| `switch S` | slot S comes in (in a `replace`, it replaces the fainted or pivoting Pokémon) |
| `pass` | nothing for this position |

T must be one of the move's `targets` in `options`; T may be left out, which means 0. Within one side: at most one
`mega` per turn, the two positions never switch to the same slot, and in a `replace` exactly `need` positions
switch. A choice that breaks a rule is an error and nothing is played. Showdown's own string is the same with move
and switch numbers one-based in its own order (`move 2, move 4 -1 mega`); the oracle translates.

### 11.4 Options (`O`)

```
{"p1":{"kind":"turn","active":[POS,POS]},
 "p2":{"kind":"replace","need":1,"active":[POS,POS]}}
```
Side `kind` as in section 3 (`turn`, `replace`, `wait`, `done`). `need` (replace only) = how many positions must
switch: the positions flagged to switch, capped by the Pokémon left on the bench; a Revival Blessing position always
counts. POS by `kind`:

| POS kind | Fields | When |
|---|---|---|
| `move` | `moves`, `targets`, `mega`, `switches`, `trapped`, optional `hidden` | a normal decision |
| `switch` | `switches`, optional `pass: true` | this position must be replaced (faint, pivot move, Revival Blessing) |
| `pass` | none | nothing to decide: fainted with no replacement, not flagged in a replace, or commanding |

- `moves`: as in section 3 (positions, or an id for a locked move / `recharge` / `struggle`).
- `targets`: parallel to `moves`; for each move the locations Showdown accepts, ascending. `[0]` for a move that
  takes no target (self, spread, side and field moves, locked moves, Struggle). For a targeted move it is
  Showdown's `validTargetLoc` over `-2,-1,+1,+2`: `normal` gives both foes and the ally; `any` adds nothing more in
  doubles; `adjacentAlly` the ally only; `adjacentAllyOrSelf` the ally and itself; `adjacentFoe` both foes. A foe or
  ally location is legal even when the Pokémon there has fainted (Showdown retargets or fails at use).
- `mega`: this position may Mega Evolve with any listed move. Both positions can show `true`; only one may use it.
- `switches`: bench slots that may come in (empty when trapped). The same slot is listed for both positions.
- `trapped`: Showdown's request says this Pokémon is trapped.
- `hidden`: section 9, per position. Showdown hides trap and Imprison information only from the side's last
  active Pokémon (position 1, or position 0 when position 1 is fainted); the other position is told the truth.
- `pass: true` on a `switch` position: more positions are flagged than Pokémon can come in, so this one may pass.
- Revival Blessing: that position's `switches` lists fainted slots.

### 11.5 Snapshot (`S`)

As section 4, with SIDE:
```
{"active":[2,0],                                   // slot at position 0 and 1; null only if Showdown has none
 "megaUsed":false,
 "conditions":{"tailwind":3,"reflect":4,...},      // side conditions, as section 4
 "slotConditions":[{},{"wish":{"left":1,"hp":90},"futuresight":{"left":2,"move":"futuresight"},"healingwish":1}],
 "pokemon":[MON,MON,MON,MON]}                      // by slot
```
- A fainted Pokémon stays in `active` at its position until it is replaced; with no replacement it stays there for
  the rest of the battle (its MON has `fainted: true`). Showdown keeps it in place: locations still point at it.
- `slotConditions[i]` belongs to position i (not to the Pokémon): Wish, Future Sight, Healing Wish, Revival
  Blessing. Singles puts these on the side (`wish`, `futuresight`, `conditions`); doubles puts them here.
- MON is unchanged; `boosts` and `volatiles` are those of a Pokémon on the field and travel with it (Ally Switch).

### 11.6 Events

All section-5 keys keep their meaning, with two more fields in doubles:

- `slot`: brought slot of the Pokémon the event belongs to (the user for move events, the holder for ability,
  item, status and volatile events; absent for side and field effects).
- `target`: Pokémon id of the target on per-target draws: `accuracy`, `crit`, `roll`, `secondary` (not `index:
  "self"`). A confusion self-hit has `target` = itself.

A spread move draws `accuracy` for every target first (Showdown's target order: allies, then foes, by position),
then per target `crit` and `roll`, then per target its `secondary` draws. `pick` values that are Pokémon are
Pokémon ids; a forced switch's `pick` (Roar, Red Card) keeps slots of the dragged side, with `slot` = the Pokémon
dragged out. `speedtie` is never used in doubles; every tie is a `shuffle`. New keys:

| key | value | fields | when |
|---|---|---|---|
| `target` | Pokémon id | `move` (or `effect`), `slot` of the user | a random target: `Battle.getRandomTarget` or `Side.randomFoe` with two or more candidates |
| `shuffle` | the tied entries in their new order | `what`, `items`, `draws` | every `PRNG.shuffle` (speed ties in `speedSort`), any number tied |
| `insert` | how many tied actions it goes after (0 = before all) | `item`, `among` | an action inserted mid-turn among actions it ties with |

`shuffle`:
```
{"key":"shuffle","side":null,"what":"action","items":["p2:0:move","p1:0:move"],"draws":[1],
 "value":["p1:0:move","p2:0:move"],"p":0.5}
```
- `what`: `action` (the turn queue), `pokemon` (Pokémon ordered by speed: `eachEvent`, `runSwitch`) or `handler`
  (event handlers: switch-in abilities, residuals, `fieldEvent`).
- `items`: the tied entries in Showdown's list order before the shuffle. Action `"<side>:<slot>:<choice>"`
  (`move`, `switch`, `megaEvo`, `runSwitch`, ...; actions without a Pokémon by their choice), Pokémon by id,
  handler `"<effect id>@<holder>"` with holder a Pokémon id, `p1`/`p2`, `field` or `battle`.
- `draws`: Showdown's Fisher-Yates draws relative to the first tied entry: draw k (from 0) is in `[k, n)` and swaps
  entries k and draw k. `n - 1` draws for n tied.
- `value`: `items` in the order after the shuffle. `p` = 1/n!.
- Forcing: by `draws` when present, else by `value` (the oracle derives the draws; entries must be distinct).
  `what` and `items`, when given, must match. The engine reproduces Showdown's tie groups; its list order may
  differ, so it should apply `value` (the order) rather than replay `draws` on its own list.

`insert`: `{"key":"insert","side":null,"item":"p1:1:runSwitch","among":["p2:0:runSwitch"],"value":1,"p":0.5}`. On
the tapes every `insert` is a `runSwitch` after replacements (20 of them).

`target`: `{"key":"target","side":"p1","move":"earthquake","slot":0,"value":"p2:1","p":0.5}`. Candidates: the
living foes for a foe-side draw (`randomFoe`), the adjacent allies for `adjacentAlly` moves.

`moot`: a `target` or `shuffle` event whose value cannot change anything carries `"moot": true` (rule in 11.7).
The engine does not draw it and skips it when forced.

Force mode as in section 2: one queue per key and side (`shuffle` and `insert` have side `null`), and every other
field the oracle sets must match. Moot events are optional in the list: when the oracle meets a moot draw it takes
the next event of that key and side only if that event is moot, and otherwise answers the draw itself (a `target`
with the first candidate, a `shuffle` with no swaps). A list without its moot events (what the engine produces)
therefore forces the oracle to the same log, snapshots, options and real events. A moot event left unused is still a
tape error.

### 11.7 Where Showdown draws in doubles, and which draws are moot

Verified on the tapes and by stack traces:

1. **Random targets at queue time.** When the choices are committed, every move action whose choice has no target
   location (location 0) gets one from `getRandomTarget` in `BattleQueue.resolveAction`; so does an action queued
   mid-turn without one (Encore replacing the queued move goes through `insertChoice` -> `resolveAction`).
   `getRandomTarget` returns the user without a draw for `self`, `all`, `allySide`, `allyTeam`,
   `adjacentAllyOrSelf`; `adjacentAlly` samples the allies (one in doubles: no event); every other target type
   draws a living foe (`Side.randomFoe`), spread (`allAdjacent`, `allAdjacentFoes`), `foeSide` (Stealth Rock),
   `allies` and `randomNormal` included. The location is stored in the action (`targetLoc`, `originalTarget`).
2. **Random targets again in `getActionSpeed`.** `getActionSpeed` calls `getTarget` and passes the result only to
   the ModifyPriority handlers (Grassy Glide, Prankster, Gale Wings, Triage), none of which reads it. For a move whose
   stored location is not a valid target of its type, `getTarget` draws again. This happens at queue time (right
   after 1) and, in Gen 9, for every queued move action after every action of the turn (`runAction` recomputes all
   queued actions' speed and re-sorts the queue).
3. **At use.** `runMove` calls `getTarget(targetLoc, originalTarget)`: with a valid stored location it uses it; with
   Stalwart, Propeller Tail or a `tracksTarget` move it uses `originalTarget` (the queue-time pick) when that
   Pokémon is still active; otherwise (`randomNormal` always, spread and side moves, a fainted foe, a location the
   move cannot target) it draws. Encore overriding the move draws again. The result is the move's target, or for a
   spread or side move the target the log's move line names (`|move|p1a: X|Earthquake|p2b: Y|[spread] p2a,p2b`).
   `getMoveTargets` draws when the target fainted; Dragon Darts draws when its chosen target fainted.
4. **Turn order is re-drawn after every action.** After each action the queue is re-sorted (`queue.sort` ->
   `speedSort`): two tied Pokémon get a fresh `shuffle` each time, so their relative order can flip mid-turn.
5. **`Update` after every action and every hit** (`eachEvent('Update')` in `runAction` and in
   `hitStepMoveHitLoop`) sorts the active Pokémon by speed: any speed tie among them draws a `shuffle` (`what:
   "pokemon"`) each time. Same for weather start and residual `eachEvent`s.
6. Protect-family moves: the user's `stall` volatile and the move's own handler can tie (`shuffle` of
   `stall@p1:0`, `protect@p1:0`).

**The moot rule** (what the engine implements; everything not listed is real and must be drawn):

| Draw | Moot when |
|---|---|
| `target` in `getActionSpeed` (2) | always |
| `target` at queue time (1) | the move's target type is `randomNormal`, `allAdjacent`, `allAdjacentFoes`, `foeSide` or `allies`, the move does not track its target, and no Pokémon on the field, nor the Mega form of any Pokémon whose choice this turn Mega Evolves, has Stalwart or Propeller Tail |
| `shuffle` of `what: "pokemon"` from `eachEvent(E)` (5) | at most one of the tied Pokémon has a handler for E (Showdown's `findEventHandlers(pokemon, E)` is empty for all but one: its status, volatiles, ability, item, species, slot, side and field conditions, and the `onAlly`/`onFoe`/`onAny`/`onSource` handlers that reach it) |

Real, so the engine draws them: every `target` at use (3), including the move line's target of spread and side
moves; a queue-time `target` for `normal`, `any`, `adjacentFoe`, `scripted` (Counter, Mirror Coat, Metal Burst)
moves and for Encore's replacement, and any queue-time draw while a Stalwart or Propeller Tail Pokémon is on the
field (or about to Mega Evolve into one); the hit of a Ghost's Curse aimed at the user (the move keeps the user as
its target, `onHit` picks a random foe); the recharge turn's random foe (none when the user has Stalwart and its
original target is still in); `target` draws by effects (`Side.randomFoe` outside a move); every
`shuffle` of actions and handlers, and of Pokémon outside `eachEvent` (`runSwitch`) or with two or more handlers;
every `insert`.

The Stalwart part is deliberately wider than needed: the queue-time pick is read only if the user tracks targets when
it moves, and an ability can be gained in between (Mega Evolution, Skill Swap, Role Play, Doodle, Entrainment,
Trace, Receiver, Wandering Spirit), always from a Pokémon on the field or Mega Evolving that turn. A Stalwart
Pokémon arriving mid-turn and passing its ability on in the same turn is not covered (not seen on any tape).

**The experiment** (`tools/rig/doubles_check.py --perturb moot`): every step of every tape that has moot events is
replayed from the tape's own state with each moot `target` answered by the other candidate and each moot `shuffle`
with its first draw changed; log, snapshot, options and the real events must stay identical.
`--perturb real` does the converse for real `target` draws. Results are in 11.10.

### 11.8 Requests and refusals in doubles

- Showdown auto-passes a fainted (or commanding) position in a move request and an unflagged position in a switch
  request; the contract still sends `pass` for it.
- A refused choice (section 9) refuses the whole side. Showdown checks positions in order and stops at the first
  refused one. Unlike singles, a refused **move** reveals every move that Pokémon cannot use (all of them become
  `disabled` in the request, `hidden.moves` empties); a refused switch reveals the trap (`trapped: true`).
- The locked move's request entry has no target type; the location given is ignored by Showdown and must be 0.
- `{"op":"requests","id":"d1"}` returns Showdown's own request per side (without the team list), for debugging.

- `trapped` in a request is also cleared when no Pokémon could switch in; a Pokémon already queued to switch in does
  not count for `canSwitch`.
- The engine's `refuse_doubles` marks what a refusal reveals (the trap, or every move the Pokémon cannot use) in
  `sides[seat].revealed`, as the gym did by hand; the plain refusal is unchanged.

### 11.9 Worked example: one turn

From `tools/rig/data/doubles/tapes/battle-0078.jsonl.gz`, step 0. p1 brought Primarina, Charizard (Charizardite Y),
Archaludon, Cinderace (slots 0-3); p2 Sylveon, Baxcalibur (Baxcalibrite), Dragonite, Quaquaval. Primarina and
Sylveon have the same speed.

Options before the step (p1; p2 is alike):
```
{"kind":"turn","active":[
  {"kind":"move","moves":[0,1,2,3],"targets":[[-2,1,2],[0],[-2,1,2],[0]],"mega":false,"switches":[2,3],"trapped":false},
  {"kind":"move","moves":[0,1,2,3],"targets":[[-1,1,2],[-1,1,2],[-1,1,2],[-1,1,2]],"mega":true,"switches":[2,3],"trapped":false}]}
```
Primarina's moves: Moonblast (normal), Sparkling Aria (allAdjacent), Aqua Jet (normal), Calm Mind (self).

Request:
```
{"op":"step","id":"d78","choices":{"p1":["move 1 0","move 3 -1 mega"],"p2":["move 3 +1","move 0 +2"]}}
```
p1: Primarina uses Sparkling Aria (no target); Charizard Mega Evolves and uses Flamethrower on its ally (-1).
p2: Sylveon uses Yawn on p1's position 0 (+1); Baxcalibur uses Glaive Rush on p1's position 1 (+2). Showdown gets
`move 2, move 4 -1 mega` and `move 4 +1, move 1 +2`.

Events, in order (with where each comes from):
```
{"key":"target","side":"p1","move":"sparklingaria","slot":0,"value":"p2:0","p":0.5,"moot":true}   resolveAction (spread: moot)
{"key":"target","side":"p1","move":"sparklingaria","slot":0,"value":"p2:0","p":0.5,"moot":true}   getActionSpeed at commit
{"key":"shuffle","side":null,"what":"action","items":["p2:0:move","p1:0:move"],"draws":[1],"value":["p1:0:move","p2:0:move"],"p":0.5}
{"key":"shuffle","side":null,"what":"pokemon","items":["p2:0","p1:0"],"draws":[1],"value":["p1:0","p2:0"],"p":0.5,"moot":true}   x4: eachEvent sorts (Update, weather) around the Mega Evolution
{"key":"target","side":"p1","move":"sparklingaria","slot":0,"value":"p2:1","p":0.5,"moot":true}   speeds recomputed after the Mega action
{"key":"shuffle","side":null,"what":"action","items":["p1:0:move","p2:0:move"],"draws":[1],"value":["p2:0:move","p1:0:move"],"p":0.5}   queue re-sorted
{"key":"crit","side":"p1","move":"flamethrower","hit":0,"slot":1,"target":"p1:0","value":false,"p":0.9583333333333334}
{"key":"roll","side":"p1","move":"flamethrower","hit":0,"slot":1,"target":"p1:0","value":8,"p":0.0625}
{"key":"secondary","side":"p1","move":"flamethrower","hit":0,"index":0,"slot":1,"target":"p1:0","value":false,"p":0.9}
... three moot "pokemon" shuffles (Updates after the hit and the action), a moot target draw and an action shuffle
    again, Glaive Rush's crit and roll on p1:1, three moot "pokemon" shuffles, a moot target draw and an action
    shuffle (Primarina now first), then Sparkling Aria:
{"key":"target","side":"p1","move":"sparklingaria","slot":0,"value":"p2:0","p":0.5}        runMove -> getTarget (real: the move line names it)
{"key":"crit","side":"p1","move":"sparklingaria","hit":0,"slot":0,"target":"p2:0","value":false,"p":0.9583333333333334}
{"key":"roll","side":"p1","move":"sparklingaria","hit":0,"slot":0,"target":"p2:0","value":13,"p":0.0625}
{"key":"crit","side":"p1","move":"sparklingaria","hit":0,"slot":0,"target":"p2:1","value":false,"p":0.9583333333333334}
{"key":"roll","side":"p1","move":"sparklingaria","hit":0,"slot":0,"target":"p2:1","value":14,"p":0.0625}
... nine moot "pokemon" shuffles (Update after each action and hit, end-of-turn eachEvents)
```
(38 events in all, 24 of them moot: the engine draws the other 14. The tape has the full list.) Log:
```
|detailschange|p1b: Charizard|Charizard-Mega-Y, L50, M
|-mega|p1b: Charizard|Charizard|Charizardite Y
|-weather|SunnyDay|[from] ability: Drought|[of] p1b: Charizard
|move|p1b: Charizard|Flamethrower|p1a: Primarina
|-resisted|p1a: Primarina|1
|-damage|p1a: Primarina|117/187
|move|p2b: Baxcalibur|Glaive Rush|p1b: Charizard
|-damage|p1b: Charizard|0 fnt
|-singlemove|p2b: Baxcalibur|Glaive Rush|[silent]
|faint|p1b: Charizard
|move|p1a: Primarina|Sparkling Aria|p2a: Sylveon|[spread] p2a,p2b
|-resisted|p2b: Baxcalibur|1
|-damage|p2a: Sylveon|176/201
|-damage|p2b: Baxcalibur|188/222
|move|p2a: Sylveon|Yawn|p1a: Primarina
|-start|p1a: Primarina|move: Yawn|[of] p2a: Sylveon
|-weather|SunnyDay|[upkeep]
|-heal|p2a: Sylveon|188/201|[from] item: Leftovers
|upkeep
```
Snapshot after (p1): `"active":[0,1],"megaUsed":true,"slotConditions":[{},{}]`; slot 0 Primarina 117/187 with
`"volatiles":{"yawn":{"left":1}}`; slot 1 `charizardmegay`, `"hp":0,"fainted":true`. Options after: p1 `{"kind":
"replace","need":1,"active":[{"kind":"pass"},{"kind":"switch","switches":[2,3]}]}`, p2 `{"kind":"wait"}`.

### 11.10 Tools and what was checked

- `tools/rig/doubles_record.py`: seeded random doubles battles on the oracle alone, one tape per battle, uniform or
  weighted choices (`tools/rig/data/doubles/README.md`). `tools/rig/gen/doubles_teams.py` (with
  `tools/rig/gen/doubles_pool.js`): 300 validated Reg M-C doubles teams covering every doubles-relevant legal move and
  ability. `tools/rig/gen/doubles_scenarios.py`: 37 scripted scenario tapes. `tools/rig/doubles_summary.py`: coverage
  of the tape sets (`tools/rig/results/doubles-tapes-summary.md`).
- `tools/rig/doubles_check.py`: every tape of the three sets (200 ladder, 400 doubles-pool, 13 scenarios) replays
  identically forced as recorded, with shuffles forced by order only, and with all moot events left out.
- Moot experiment (`--perturb moot`), every step that has moot events: ladder 550 steps (1,586 moot `target`, 1,751
  moot `shuffle`), pool 3,353 steps (18,546 / 2,794), scenarios 11 steps (25 / 73); 0 steps changed. Two earlier,
  narrower rules failed it and were widened: Encore re-queuing a single-target move (its queue-time draw is real),
  and Skarmory Mega Evolving into Stalwart after its spread move was queued (hence the Mega form check).
- Converse (`--perturb real`, all real `target` draws of a step at once): every such step changed (ladder 303 of
  303, pool 3,098 of 3,098, scenarios 3 of 3). This shows the real draws matter step by step, not that each single
  real draw does.
- `tools/rig/oracle_same.py`: singles replies of two oracle builds compared line by line (the oracle before doubles
  against this one: 10,024 of 10,024 identical).
- Held-out batches (battles the engine was not fitted to): `tools/rig/results/doubles-heldout.md`.
- Checked by hand only (no tape): refusals of a hidden trap (Shadow Tag) and of Imprison's hidden disables.
- Not on any tape: Spotlight, Propeller Tail, Dancer, Lunar Dance and Eject Pack (no legal holder), 4-way ties
  among handlers, a
  Stalwart Pokémon arriving mid-turn and passing its ability on in the same turn, `target` draws by an effect
  outside a move.

### 11.11 Notes from the doubles passes

Found while fitting and checking the engine against the tapes; each was checked on Showdown's source.

- Future Sight's slot condition has no `left` in the snapshot.
- A Ghost's Curse aimed at the user keeps the user as the move's target; its hit picks a random foe (a real draw,
  11.7).
- The recharge turn has no move: `getTarget` draws a random foe at use, except when the user has Stalwart (or
  Propeller Tail) and the original target is still in.
- Counter's and Mirror Coat's redirect to the last attacker's slot runs after Follow Me and Rage Powder.
- Encore changing a queued move (`queue.changeAction` -> `resolveAction` with no location): the turn-start
  callback's action draws its own target first (Counter, Mirror Coat), then the move's action draws.
- A two-turn move called by another move (Copycat) keeps the defender's location in its volatile (`targetLoc`); the
  second turn uses it with no draw.
- Flash Fire sets `move.accuracy = true` when it takes a Fire move: the later targets of that spread move skip the
  accuracy check (no `accuracy` event).
- Anger Point reads the crit of its own target (`getMoveHitData(target).crit`), not the last hit's.
- Heal Block on the target of an ally's Pollen Puff: the user gets `cant|...|move: Heal Block|Pollen Puff` (Showdown
  marks the wrong message FIXME) and the move line becomes `[still]`.
- The veil abilities (Aroma Veil, Sweet Veil, Flower Veil, Pastel Veil) name their holder with `[of]` when they
  protect an ally; the engine writes the holder's Ability row (`of` = the protected Pokémon) right before its
  Blocked row, which `rig_doubles --rows` folds into one blocked row with `of`.
- Helping Hand used again on the same Pokémon (Instruct) writes the same `-singleturn` line as the first.
- A move line marked `[still]` (`attrLastMove('[still]')`: a failed move, a charge turn, a move blocked by Queenly
  Majesty, Armor Tail, Dazzling or Damp, a Substitute stopping a status move, Teatime with no Berry eaten) shows no
  target. In doubles the engine's move row then has no target either (`rig/rows_doubles.py` compares it); singles
  rows keep it.
- Magnetic Flux raises every Pokémon of the user's side with Plus or Minus (`side.allies()`), in position order.
- A trapper (Mean Look, Block) is linked to every Pokémon it traps; each stays trapped until the trapper leaves.
- The sure-hit check of `hitStepAccuracy` reads the active move's target after ModifyMove: a non-Ghost's Curse is
  `self` there and runs no Accuracy event.
- `AfterMoveSecondary` after a spread hit is one runEvent over all targets: their handlers in one order by
  priority (Eject Button's 2 before Berserk's 0), then by the holders' speed (`speedSort`, ties drawn; only
  Invulnerability, TryHit, DamagingHit and EntryHazard keep left-to-right order). Found on the Reg M-D pool's
  tapes: two Color Change foes, the slower one in position 0.
- Legal Reg M-C had no holder of Costar, Propeller Tail, Storm Drain, Dancer, Lunar Dance or Eject Pack. Reg M-D
  has Costar (Flamigo), Storm Drain and Commander (Tatsugiri, with Dondozo); all three are on the tapes of
  `tapes-regmd-pool` (Commander activating in 39 of its 500 battles).

