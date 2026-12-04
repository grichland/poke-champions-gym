# CG scorer contract

Version 0.1, draft, 4 Dec 2026. Owned by CG. What `lookahead` gives a caller's **scorer**, what the scorer
returns, and how `lookahead` plays with it. Written for whoever wraps a trained network as a scorer: the
network reads only the observation arrays of `contracts/MODEL.md` (0.7).

Built (phase 1): the Rust core, `env::scorer` (the `Scorer` trait, the positions, the mapping, the blend)
and lookahead's search with a scorer (`LookaheadPlayer::with_scorer`). Not built yet (phase 2): the Python
binding (section 8) and the feed of earlier decisions after a restart (section 7, marked open). Without a
scorer `lookahead` is unchanged.

## 1. What a scorer is

A scorer is asked about **positions**: one player's Battle, seen from our seat, with the opponent's three
and their builds filled in by one guess (a **world**, section 7). For each position it gives

- a **value** for us on a scale it declares (section 4), and
- **odds** of the opponent's 14 actions (MODEL.md section 5, numbered from our seat's observation).

All positions of one decision come in **one call** (a batch): every world's root and every leaf of every
world. With a scorer, lookahead searches **one turn** (depth 1).

## 2. The search with a scorer

At each of our turn and replace requests with more than one legal action:

1. **Worlds** as without a scorer (`worlds`, `builds`, `brings`, `unseen`, `sets=`, `oracle=1`; README and
   LIVE.md section 3): each a guess of their three and builds with a weight; per world an engine State.
2. **Our actions**: every legal action of the request, the rule masks and `megaonly` applied as without a
   scorer (Mega variants listed first).
3. **Their choices** in a world: every choice the world's State offers the opponent (moves, Mega moves,
   switches; with `unseen=0`, the default, switches only to members that have entered unless nothing else
   is left; `unseen=1`: to any member of the world's three). `None` alone when they do not choose.
4. **Positions**: per world its **root** (our Battle at the request, section 3) and, for each of our
   actions against each of their choices, `samples` draws of one engine step (default 1 with a scorer; seeds
   shared across our actions, as without a scorer); each step reached is a **leaf**, unless the game ended
   or the step failed (section 6). A replace request at the root is stepped the same way: the leaf is the
   position after the replacement.
5. **One call** with all positions of all worlds.
6. **A pair's value** v(i, j): the mean over its draws of the leaf values (a finished game: its fixed value;
   a failed step or a value that is not finite: the pair is left out).
7. **Reply odds** p(j) of a world: the root's 14 odds mapped onto the world's choices (section 5).
8. **An action's score in a world**: `blend` × Σ p(j) v(i, j) / Σ p(j) + (1 − `blend`) × min v(i, j), over
   the pairs not left out (p all 0 among them: equal weights). `blend` is an option, 0..1, default 0.8.
9. **An action's final score**: the worlds' weighted mean of its scores (worlds where it has none left
   out, as without a scorer). The highest wins; ties to the lower action index; the rule guard as without
   a scorer.

With a scorer, `share`, `discount`, `onehit`, `replies` and `width` have no effect. A **stated depth above
1 is refused** (`with_scorer`: "lookahead with a scorer searches one turn: depth=2 is refused (depth 1
only)"); without a stated depth it is 1. `samples` stated is kept. A scorer whose scale has no bottom
below its top is refused. When the scorer's call fails, the decision falls back to max damage as any failed
search does (counted as `fallback` and `scorer_errors`). Team preview is unchanged.

## 3. What the scorer is given

One `Batch` per call (`env::scorer::Batch`):

| Field | Type | Contents |
|---|---|---|
| `battle_key` | u64 | `Battle::key`: tells battles apart (one scorer may serve several) |
| `turn` | u16 | the Battle's turn at the decision |
| `worlds` | [W] strings | the world ids (section 7), in `notes.search.worlds` order |
| `positions` | [N] | one per position, below |
| `obs` | the MODEL.md arrays with a leading N | `rows` [N,6,312], `row_ids` [N,6,8], `field` [N,86], `last` [N,45], `last_ids` [N,4], `mask` [N,14], `opp_prior` [N,14], `opp_preview` [N,6], `opp_preview_seen` [N,6], `seat` [N], `kind` [N], `decision` [N] (and `set_fallbacks` [N], all 0) |

Per position (`env::scorer::Position`):

| Field | Root | Leaf |
|---|---|---|
| `world` | index into `worlds` | the same |
| `root` | true | false |
| `root_index` | its own index | the index of its world's root |
| `ours` | −1 | index into our searched actions (`notes.search.actions`) |
| `theirs` | −1 | index into the world's choices (`notes.search.worlds[w].theirs`) |
| `our_action` | −1 | our action, 0..10 (MODEL.md section 5) |
| `their_action` | −1 | their choice as an action of the root's observation, 0..13 (section 5) |

Order: per world, its root, then its leaves by our action, their choice and draw (finished games and failed
steps skipped). Every world has exactly one root.

**The arrays** are those `champions_gym.tensors(battle, opp_sets=S)` gives for the position's Battle, S being
the world's three as its engine State holds them (`opp_sets::true_rows` of those sets: the oracle fill,
MODEL.md section 2, with the world's guess as the truth):

- the **root**: our Battle at the request; `mask` its legal actions (before rule masks), `kind` 1 or 2;
- a **leaf**: a copy of our Battle as a Builder (`battle::Builder`), given our order, the step's events for
  our seat (`emit`, the rows the phone's log would show) and the next request as the environment sends it.
  The rows reach the Battle before the next request (`replace_before_rows=False`, the training default):
  a replace request sees the rows of its turn. `mask` and `kind` are those of that request; where we are
  not asked (section 6) `kind` is 3 and `mask` all 0, the arrays observed as for a turn.
- `seat` is 0 and `decision` −1 everywhere (the Rust Player is not told its seat or the request id).
- `opp_prior` is the one `obs` computes with the world's sets revealed (MODEL.md section 6, `opp_sets`), not
  the engine's options.

Held by a test (`env/tests/scorer.rs`, `a_searched_step_gives_the_real_next_observation`): on 240 random games
(6 seeds), replaying each real step from our Battle at the request (with the real State and outcomes), the
Battle and arrays reached equal those of our seat's real next request with the true sets, in 4,111 of 4,111
steps followed by our request (465 of them replace requests) and the Battle in all 470 steps after which we
were not asked, except 7 differences in 6 steps under an Illusion user's disguise: a fresh emitter does not
know the disguise (with the game's own emitter there are none). The search's worlds have no disguise
either: `from_battle` takes what the Battle saw as true.

## 4. What it returns; the scale

`Scorer::score(&mut self, batch, values, odds)` fills, both arriving zeroed:

- `values` f32 [N]: each position's value for us;
- `odds` f32 [N, 14]: the opponent's actions' odds. Read at the roots only (phase 1); leaves' odds are
  ignored. They need not sum to 1; an entry not finite or below 0 counts 0.

`Scorer::scale() -> (bottom, top)`: a lost game is worth `bottom`, a won one `top`, a finished game
otherwise (a tie) the middle. Values should lie inside the scale; they are used as given. A finished game is
never sent to the scorer. An error from `score` fails the decision's search (section 2).

## 5. Their actions and the engine's choices

The odds are over the 14 actions of the **root's** observation in the world (MODEL.md sections 5 and 6, the
oracle fill with the world's three): 0–3 their active's move slots, 4–7 the same with Mega Evolution, 8–10
their token rows 3, 4, 5. Each of the world's choices is one action, by the rule the training labels use
(`labels::opp_entries`, the same code path as `step_labels`; held by the test above: the opponent's real
choice maps to its label's `opp_action` in 4,581 of 4,581 labelled steps):

- **Move**: the slot of the move in their active's move slots as the oracle fill shows them (revealed moves
  of the set in their slots, the set's other moves in set order in the empty slots); with Mega Evolution
  +4. A transformed active: its copied moves' slots. Under Illusion, the slots of the row of the Pokémon
  really on the field.
- **Struggle, a recharge, or a locked move outside the slots**: 0. A locked move in the slots: its slot.
- **Switch** to the world's member in State slot p: 8 + its row − 3, its row being its place in the oracle
  rows (row 3 their active, then those seen, then the world's members not seen yet, each in preview order).
  So with `unseen=1` a switch to a member not seen yet is 9 or 10: its row in the world's truth.
- **No choice** (they do not choose this step): 0.
- **At our replace request**: only their replacement at the same moment is a choice (a switch as above);
  otherwise their one choice is "none", 0.

Then: each choice takes the odds of its action; choices that share an action share its odds evenly; odds on
actions that are no choice in the world are dropped; the rest is renormalised; when nothing is left (all 0
on the choices), the choices are equally likely (`scorer::reply_odds`).

## 6. Where a step ends

| After the step | The position |
|---|---|
| the game is over | not asked: top, bottom or middle of the scale |
| the step failed (the engine refused it) | not asked; the pair is left out |
| we must send in a replacement (a faint, a pivot move, a forced switch; also when both sides replace) | asked: our replace request, `kind` 2 |
| they alone must replace, we wait | asked, `kind` 3 (no request of ours), `mask` 0. As in today's search the line ends there: their replacement is not played, their fainted active stays in row 3 at 0 HP |
| we have no real choice next turn (locked into a move, recharging, Struggle only) | asked, `kind` 3, `mask` 0: the environment shows no request then (`auto_locked`) |
| a normal turn | asked: our turn request, `kind` 1 |

## 7. Worlds through a battle, and the scorer's history

**Ids.** A world's id is `c<three>-d<draw>-r<redraws>`, e.g. `c013-d0-r2`: the three preview indices of
the opponent's team it holds (ascending), its draw number within that three, and the number of better-keyed
builds now excluded, summed over its three. Worlds are a pure function of the Battle, the battle's key, the
player's `seed`, the builds table and the bring rates, so the same Battle gives the same worlds after a
restart (with the same table and rates).

- **What stays**: from one decision to the next a world keeps its id and its builds while nothing it holds
  is contradicted. `c013-d0` (the three and the draw) stays as long as that three is possible.
- **A redraw**: when a reveal (a move, item, ability, Mega Stone) excludes one of its builds, that member
  takes its next passing build and `r` grows; the other members keep theirs. Item Clause can move another
  member's build at the same time (an item freed or taken). In that rare case two members change and the sum
  `r` can stay equal: compare the builds in `notes.search.worlds[].three` to be exact.
- **The completions narrow**: when an opposing Pokémon enters, every world whose three lacks it disappears
  (10 possible threes once their lead is out, 4 after a second has entered, 1 after the third). The total
  stays max(`worlds`, threes), so a surviving three can gain draws: new ids `c013-d1`, `c013-d2`, ... with no
  history. Existing draws keep their builds. Weights are renormalised.
- `worlds=1` (and `sets=`, `oracle=1` without `worlds`): one world with the fixed fill; its three is the
  lead, the others shown, then the lowest unseen preview indices, so its id follows what has been shown.

**History (built in phase 1): the scorer keeps it.** A network that reads its last 16 decisions needs, for a
leaf, that world's earlier observations. At every searched decision the batch carries each world's root (our
Battle at the request with that world's builds) with the world's id and `battle_key`. A scorer keeps one
history per `(battle_key, stable id)`, the stable id being `c<three>-d<draw>`:

- append the root of each world at each call; a leaf's window is its world's history, then the leaf;
- an id seen for the first time (the first decision, a new draw after the completions narrowed) has no
  history; a scorer may start it from the same three's `d0` history (same position, other builds) or empty;
- a stable id with a new `r` (a redraw): the earlier entries hold the old build of one member; keep them or
  drop them (the scorer's choice; an exact rebuild is the open proposal below);
- a stable id no longer present: its three is impossible now; drop its history;
- a new `battle_key`: a new battle.

What CG passes is only the current decision's roots. Two gaps remain, both **open**:

1. **Decisions not searched.** A request with one legal action, or one where the search failed and max
   damage answered, sends no batch, so its root never reaches the scorer; nor does a request answered
   without asking (a restart's replay). Training windows (`BatchEnv`) do hold such requests. Proposal: an
   optional `Scorer::observe(batch)` given the roots alone (no leaves, no answer expected) at each such
   request.
2. **A restart.** The Rust Player keeps nothing per battle. A live Session replays every earlier request
   of the battle into its Player's `observe(battle, action, how)` hook with the Battle as it was at that
   request (LIVE.md section 3; `champions_gym.live`). Proposal for phase 2: the Python lookahead-with-scorer
   player builds, for each replayed Battle, that request's worlds and roots (the same ids and arrays as at
   the time: worlds are a pure function of the Battle and key) and passes them to `Scorer.observe`, so the
   scorer rebuilds its histories as if it had not restarted. CG can rebuild: every earlier Battle (from the
   Session's record), the worlds of each, and the roots' arrays exactly. CG cannot rebuild: what the scorer
   computed itself, or worlds drawn with another builds table or bring rates than now. An alternative that
   makes the scorer stateless: CG keeps our Battles of the battle's requests and sends, per current world,
   the last 15 roots re-observed with that world's current builds (exact after a redraw too); measured at
   about 11 µs per root (4.4 µs for the view, 6.7 µs for the arrays), about 1.7 ms per decision for 10
   worlds × 15 roots. Not decided.

## 8. Naming from Python (phase 2, not built)

As the neural player names its policy:

```python
Session(player="lookahead@worlds=5,blend=0.8", player_args={"scorer": "package.module:attr", "scorer_args": {...}})
```

`package.module:attr` is imported and called with `scorer_args` to give an object with `scale` (a pair or a
method returning it) and `score(batch) -> (values [N], odds [N, 14])`, `batch` holding the fields of section
3 with the arrays as numpy arrays (a `champions_gym.Tensors` with a leading N) and the positions as arrays.
Optional: `observe(batch)` (section 7) and `info` as for a policy (contract and layout hash, checked
against this build). The binding, its checks and its errors are phase 2.

## 9. `notes.search` with a scorer

The reply's `notes.search` (LIVE.md section 3) keeps all it has; `matrix` holds the pair values v(i, j)
(null where left out) and `scores` the world's blended scores. Added with a scorer:

```
"worlds": [{"id": "c013-d0-r0", ..., "theirs": [...],
            "odds": [0.61, 0.09, 0.30], "opp_actions": [1, 0, 9], "value": 0.12}, ...],
"scorer": {"value": 0.08, "scale": [-1.0, 1.0], "blend": 0.8, "positions": 151, "ended": 4,
           "obs_ms": 2.31, "scorer_ms": 0.92}
```

- per world: `odds`, the reply odds used, lined up one to one with `theirs` (after the mapping and
  renormalising of section 5); `opp_actions`, each choice's action (0..13) in the root's observation; `value`,
  the root's value (null when not finite);
- `scorer.value`: the value of the current position, the worlds' weighted mean of their roots' values;
  `positions`: positions asked; `ended`: leaves not asked because the game was over; `obs_ms`: building the
  positions (the steps, their events and the arrays); `scorer_ms`: the call; `scale` and `blend` as used.
  `ms` (the whole decision) and `steps` (leaf steps) as before.

**The odds each world gave to the action the opponent then took** are logged, not used, and need no state
in the player: the next reply's Battle shows what they did in that turn (the training labels' rule, section
5, applied to the events of the turn); its action in `opp_actions` of the earlier reply's world with the same
id gives the index into that world's `odds`. A world whose id changed in between (a redraw) is matched on its
stable part `c<three>-d<draw>` when the change came from the reveal of that very turn.

## 10. Cost (measured 4 Dec 2026, one thread)

`bench/src/scorer_cost.rs` on 4,062 searched decisions of `lookahead` against tower (500 games, seed 1,
rig pool), every position built as the search builds it (worlds as the default, depth 1, one draw):

| Per decision | mean | median | p90 | p99 | max |
|---|---|---|---|---|---|
| our actions A | 5.2 | 5 | 9 | 10 | 10 |
| their choices B per world (`unseen=0`) | 3.9 | 4 | 8 | 8 | 9 |
| their choices B per world (`unseen=1`) | 4.9 | 5 | 8 | 10 | 10 |
| worlds W | 6.5 | 5 | 10 | 10 | 10 |
| positions (`unseen=0`) | 157.5 | 105 | 370 | 770 | 810 |
| positions (`unseen=1`) | 201.6 | 130 | 490 | 970 | 1010 |
| CG's time to build them, ms | 2.77 | 1.72 | 6.51 | 15.27 | 25.91 |

Per leaf: 11.4 µs for the step with its events and the next request (the plain engine step alone 5.0 µs) and
6.7 µs for the arrays (1.8 µs without the damage estimates). The scorer's own time comes on top.

## 11. Versions and open questions

| Item | Value |
|---|---|
| Contract | 0.1, 4 Dec 2026, draft: phase 1 |
| Observation | `contracts/MODEL.md` 0.7 |
| Live replies | `contracts/LIVE.md` 0.10 (`notes.search`) |

Open: the feed of unsearched and replayed decisions and the restart (section 7); whether `unseen` should
default to 1 with a scorer (it stays 0); leaves' odds (asked, not used, until deeper search); a leaf asked
where we are not asked (`kind` 3) is a position no training request shows; at our replace request asked
before the rows of its turn (the live order), the root Battle lacks those rows and so do its leaves (the
test above covers the training order only).
