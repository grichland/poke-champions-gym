# CG scorer contract

Version 0.8, draft, 7 Dec 2026. Owned by CG. What `lookahead` gives a caller's **scorer**, what the scorer
returns, and how `lookahead` plays with it. Written for whoever wraps a trained network as a scorer: the
network reads only the observation arrays of `contracts/MODEL.md` (0.7).

Built: the Rust core (`env::scorer`, `LookaheadPlayer::with_scorer`) and the Python binding
(`champions_gym.scorer`: `ScorerPlayer`, a live `Session` naming a scorer, `play_games`). Without a scorer
`lookahead` is unchanged. 0.2 replaces 0.1's history kept by the scorer with a history CG sends (section 7),
and plays every pending replacement on to our next turn request (sections 2 and 6). 0.3 adds our replace
requests inside a line (`between` positions, section 3, option `rowsfirst`), the marker of who answered on
every reply and the player's status (section 9). 0.4 adds the search deeper than one turn (`depth` 2 to 4,
section 2.1): one call per searched turn, the odds of every position searched further, pruning from depth 3
(`rootkeep`, `keeptheirs`, `mass`, a worst-reply guard, `keepours`) with our own action odds as an optional
answer (`ours`, section 4), a time budget (`budget_ms`, default 7000 ms for live play), the position fields
`level` and `parent` and the batch fields `call` and `offset` (section 3), and the depth notes (section 9).
0.5 (CG 0.9.0.dev7) adds **team preview with the scorer** (section 2.2): one call holding one position per
(our three and lead, their three and lead), each our Battle at our first turn request, chosen by the same
blend; the batch field `preview` (section 3), the options `previewscorer` and `previewms`, the preview's
`notes.search` and counts (section 9).
0.5.1 keeps the budget by predicting the scorer's time from its earlier calls: depth 2 prunes its second
level before dropping it, and `notes.search.budget` says what the budget did (section 2.1 step 7).
0.5.2 adds `previewdraws` (section 2.2 step 6a): more independent build draws of their worlds at preview.
0.5.3 (CG 0.9.0.dev9) draws the worlds' builds so that each Pokémon's build shares across the worlds follow
the table's counts (section 7, "Draws"), and adds `table` and `item_shares` to `notes.search` (LIVE.md
section 3); the lookahead options `recent` and `since` keep only the table's most recent teams or sightings.
0.6 adds preview by playouts (section 2.3, options `previewplayouts` and `previewturns`): after section 2.2's
call, our options are played out against their worlds with the scorer's odds as both sides' policy, one call
per playout turn, with successive halving of our options within `previewms`; the playout batches (section 3),
the notes' `playouts` block and the playout counts (section 9).
0.7 makes the turn search cheaper and changes its pruning (section 2.1, steps 8 and 9): the worlds' positions
are **built in parallel** (`threads`, default the machine's threads less one, at most 8; the batches, scores
and notes are the same on any number of threads); a **transposition cache** within a decision (`cache`,
default 0, opt-in) asks a position reached again in a world and call, on the same line of `between` positions
and from the same parent, once and searches its subtree once (scores unchanged, fewer positions;
`notes.search.cache`, the count `scorer_cache_hits`); **`keepswitches`** (default 1, a change of the search)
keeps every switch of the opponent at a pruned position, their moves pruned as before (it costs about 2.8
times the positions at depth 3: section 2.1 step 5); `keepourswitches` (default 0) keeps our switches below the root
besides our `keepours` best. 0.7 is CG 0.9.0.dev11's, which also changes the worlds (Item Clause without
exception, the evidence facts `sitrus_berry` and `focus_sash`: section 7, "Item rules") and a playout's
refused replacement (section 2.3 step 2, `replace_fixed`).
0.7.1 (CG 0.9.0.dev12) bounds a decision's **memory** (`memory_mb`, default 4096 MiB or the environment
variable `CG_LOOKAHEAD_MEMORY_MB`; section 2.1 step 10): a level that would not fit is pruned or dropped as
the time budget does, a first call that would not fit leaves out its lowest-weight worlds, `notes.search.budget`
says so (`cut_reason` "memory", `memory_mb`, `memory_estimated_mb`, `worlds_left_out`, `memory_over`) and `scorer_memory` counts
it; a scorer may give its memory per position (`memory_per_position`, section 8; Rust
`Scorer::position_bytes`). **`keepswitches` defaults to 0 again** (until tuning shows it helps; 1 is 0.7's
search).
0.7.2 (CG 0.9.0.dev13) adds two options of the deeper search, both off by default (the search of 0.7.1 bit for
bit): **`innerblend`**, the blend of the values backed up below the root (section 2.1 step 6; default `blend`),
and **`rootmargin`** with **`rootmax`**, which search a root action deeper also when its depth-1 score is within
`rootmargin` of the best one's (section 2.1 step 5; default 0, none); `notes.search.scorer` gains `innerblend`
and `root_margin_added` (section 9).
0.8 (CG 0.9.0.dev15, pcsa's request Q) adds **`rewardmix`** W (0..1, default 0.1 since the owner's word of 7 Dec 2026; 0: off, the search of 0.7.2 bit for
bit) with **`rewardscale`** (default 11): each line end's value is mixed with the built-in reward of its line,
(1 − W) × the scorer's value + W × the reward on the scorer's scale (section 2 step 6, section 2.1 step 6);
with W above 0 the notes carry each score's two parts (section 9). Nothing a scorer is given or returns changes.
CG 0.9.0.dev13 also (with no change of this contract) makes the table drawn from the pool in use or the shipped pool
count the live sightings of its `pcsa-ladder` teams (`seenweight`, notes `table.seenweight` and `table.seen`;
a member's build alternatives at their shares): README "Weighted teams, build alternatives and brings".
It also adds evidence to the worlds, on by default with the contract's fields unchanged: one-sided turn-order
facts, a Choice Scarf in the speed repair and damage facts that down-weight builds (section 7, "More evidence").

## 1. What a scorer is

A scorer is asked about **positions**: one player's Battle, seen from our seat, with the opponent's three
and their builds filled in by one guess (a **world**, section 7). For each position it gives

- a **value** for us on a scale it declares (section 4), and
- **odds** of the opponent's 14 actions (MODEL.md section 5, numbered from our seat's observation).

At depth 1 (the default with a scorer) all positions of one decision come in **one call** (a batch): every
world's history, root and leaves. At depth d (2..4) the search makes **at most d calls**, one per searched
turn (section 2.1).

## 2. The search with a scorer

At each of our turn and replace requests with more than one legal action:

1. **Worlds** as without a scorer (`worlds`, `builds`, `brings`, `unseen`, `sets=`, `oracle=1`; README and
   LIVE.md section 3): each a guess of their three and builds with a weight; per world an engine State.
2. **Our actions**: every legal action of the request, the rule masks and `megaonly` applied as without a
   scorer (Mega variants listed first).
3. **Their choices** in a world: every choice the world's State offers the opponent (moves, Mega moves,
   switches; with `unseen=0`, the default, switches only to members that have entered unless nothing else
   is left; `unseen=1`: to any member of the world's three). `None` alone when they do not choose.
4. **Lines**: for each of our actions against each of their choices, `samples` draws (default 1 with a
   scorer; seeds shared across our actions) of one engine step, then **every pending replacement played
   on**, ours and theirs, until our next turn request, a turn where we have no choice, or the end of the
   game (section 6). Each end that is not a finished game is a **leaf**. At a replace request the root's
   actions are our replacements and the line is played on the same way.
5. **Positions**: per world its history (section 7), its **root** (our Battle at the request) and its
   leaves. **One call** with all positions of all worlds.
6. **A line's value**: a leaf's value; a finished game's fixed value; where replacements were played,
   over our replacements the best (we choose), over theirs `blend` × mean + (1 − `blend`) × worst with
   equal odds; a value that is not finite, a failed step or a line past the cap is left out.
   With **`rewardmix`** W above 0 (0.8) a leaf's value v is, once the scorer has answered, (1 − W) × v +
   W × f(R) (section 2.1 step 6, "The reward mix"); a finished game keeps its fixed value.
   **A pair's value** v(i, j): the mean over its draws (left out when one draw is).
7. **Reply odds** p(j) of a world: the root's 14 odds mapped onto the world's choices (section 5).
8. **An action's score in a world**: `blend` × Σ p(j) v(i, j) / Σ p(j) + (1 − `blend`) × min v(i, j), over
   the pairs not left out (p all 0 among them: equal weights). `blend` is an option, 0..1, default 0.8.
9. **An action's final score**: the worlds' weighted mean of its scores (worlds where it has none left
   out). The highest wins; an exact tie goes to the first in the order of our actions, which lists the Mega
   variants first (as without a scorer); the rule guard as without a scorer.

With a scorer, `discount`, `onehit`, `replies` and `width` have no effect, and `share` only enters the
worst-reply guard and the fallback ranking of section 2.1 (the built-in position one step ahead); with
`rewardmix` above 0 (0.8) `share`, `discount` and `onehit` also make the reward that is mixed in. **Depth**:
without a stated depth it is 1; 1 to 4 are searched (section 2.1); a **stated depth above 4 is refused**
("lookahead with a scorer searches at most 4 turns: depth=5 is refused (depth 1..4)"). `samples` stated is
kept. A scorer whose scale has no bottom below its top is refused.

### 2.1 Deeper: depth 2 to 4

Depth 1 is the search above, unchanged bit for bit (held by `env/tests/scorer_depth.rs`,
`depth_one_is_unchanged`: the digests of every batch and every score over 424 decisions in three
configurations equal those of 0.9.0.dev4's code). From depth 2:

1. **Call 1** is the depth-1 batch (history, roots, the root's lines played on to their leaves). Its leaves
   that are positions of ours (a turn request, or a turn where we have no choice) are the level-1 positions.
2. **Expanding** a position of ours P (level L, below the depth): our actions there (every action its request
   allows, Mega variants first, actions 0..10 in our observation at P; where we are not asked, our one
   forced choice: the engine's automatic one, or none) against the opponent's choices there (section 2 step
   3's rule; the switch rule keeps the root's set of members that have entered), `samples` draws each, one
   engine step, then every pending replacement played on exactly as from the root (section 6, `MAX_AFTER`,
   between positions included). The ends that are positions of ours are level L + 1. Draw seeds:
   mix(mix(s, 0xd00), 64 j + k) for their choice j and draw k, s the seed of the step that reached P (shared
   across our actions). P's reply odds: P's own 14 odds mapped onto its choices (section 5's rule with P's
   Battle and State, `scorer::reply_odds`).
3. **One call per level**: call L + 1 holds every position of level L + 1 of every world (and their between
   positions); nothing else. A finished game stays a fixed value at any level.
4. **Depth 2: no pruning.** Every root action against every choice, every level-1 position expanded with all
   our actions against all their choices.
5. **Depth 3 and 4: pruned.**
   - `rootkeep` (default 3, 1..11): after call 1, the root actions are ranked by their depth-1 score (section
     2's step 9); only the best `rootkeep` are searched deeper. **Only they can be chosen**: the others keep
     their depth-1 scores in the notes (`scorer.kept` false), for information only; a depth-1 score is not
     compared with the deeper scores of the kept actions. When nothing was searched deeper (every line from
     the root ended, or the budget dropped level 2) every action keeps its depth-1 score and every one can be
     chosen.
   - **Near ties at the root** (0.7.2, `rootmargin`, a number 0..1000 on the scorer's scale, default 0; and
     `rootmax`, 1..11, default 6): besides the best `rootkeep`, every root action whose depth-1 score is
     within `rootmargin` of the best depth-1 score is searched deeper too, the best first, until `rootmax`
     are kept in all (never fewer than `rootkeep`; an action with no depth-1 score is never kept). Depth-1
     scores sit well below the deeper ones and their ranking is noisy, so a near tie at the cut would
     otherwise be settled by one turn. The added actions are counted (`root_margin_added`) and can be chosen
     as any kept one. `rootmargin=0` is the rule before, whatever `rootmax` is. Applied wherever the root is
     pruned (depth 3 and 4, and depth 2's level 2 when the budget prunes it). Cost: each added root action
     adds about a `rootkeep`-th of the deeper positions, and with a budget or the memory bound the extra
     positions can drop the last level (`bench/results/2026-12-06-innerblend-rootmargin.md`).
   - `keeptheirs` (default 3, 1..14) and `mass` (default 0.9, above 0 to 1): at every expanded position (the
     root included, for its kept actions) the opponent's choices are kept most likely first (ties to the lower
     index) until their odds reach `mass` or `keeptheirs` are kept (at least one).
   - **Their switches** (0.7, `keepswitches`, 0 or 1, default 0 since 0.7.1: 1 in 0.7): at every pruned position (depth 3 and up,
     and depth 2's level 2 when the budget prunes it, step 7), the root included, **every switch** among the
     opponent's choices there is kept besides the choices `keeptheirs` and `mass` keep, for every kept action
     of ours; their moves (Mega moves included) are pruned as before. We are more likely to be wrong about a
     switch than about a move when the build is right, and a switch the odds miss is the line a pruned
     search most often gets wrong. A switch kept this way takes its own odds in the blend (step 6: the odds
     renormalised over the kept replies, as for every kept reply), so a switch the scorer gives no odds
     enters through the worst-case part of the blend. Counted: `switches_added` (per kept action of ours,
     the switches the odds did not keep). `keepswitches=0` prunes switches as moves (0.6's search, bit for
     bit). **Cost** (`bench/results/2026-12-05-search-speed.md`, pcsa's options with 24 worlds and
     `unseen=1`): about 2.8 times the positions at depth 3 (the ratio of the sums; 1.8 to 5 times per
     decision) and 3.3 times at depth 4 (3 to 10 times per decision); with a scorer at 0.1 ms
     per position and `budget_ms=9000`, depth 3 reaches 2.5 turns on average (level 3 dropped in half of the
     heavy decisions) where `keepswitches=0` reaches 3. Too slow: pass `keeptheirs=2` (fewer of their moves
     kept, to pay for the switches) or `keepswitches=0`.
   - **Worst-reply guard**: per kept action of ours at that position, its reply that is worst for us by the
     built-in position (`lookahead::position`, `share`) one engine step ahead (one draw, the seed of their
     first draw) is kept too when it was not (counted: `guard_added`). Low odds do not make a punishing reply
     harmless. So an action keeps at most `keeptheirs` + 1 replies besides their switches.
   - `keepours` (default 2, 1..11): at expanded positions below the root our actions are ranked by **our
     odds** there (`ours`, section 4: entries not finite or below 0 count 0) and the best `keepours` kept
     (ties: the order of our actions, Mega variants first). Where the scorer gave no usable odds of ours
     (none given, or all 0 on our actions), the built-in one-turn worst case ranks them instead (per action,
     the least built-in position one step ahead over all their choices), counted as `ours_missing`.
   - **Our switches** (0.7, `keepourswitches`, default 0, 0 or 1): with 1, at pruned positions below the root
     every switch of ours (actions 8..10) is kept besides our `keepours` best (counted: `our_switches_added`);
     the root is ranked by `rootkeep` as before. For tuning: it searches more of our lines, not other ones.
6. **Values backed up**, deepest first: at a position of ours P with kept actions A, each action's score is
   the blend of section 2 step 8 over its **kept** replies (P's odds renormalised over them; a pair's value
   the mean of its draws; over replacements as section 2 step 6), and P's value is the best of A's scores.
   Below the root (P at level 1 and deeper: the second turn on) the blend is **`innerblend`** (0.7.2, 0..1,
   default `blend`), both over P's replies and over the opponent's replacements in the lines from P; the root
   (its actions' scores, the replacements in its own lines, and the depth-1 scores that rank `rootkeep`)
   keeps `blend`. The worst-case term of a blend below 1 is applied again at every level, so at depth 3 a
   rare reply two turns ahead can pull a line down twice; `innerblend` above `blend` keeps the root's caution
   without compounding it. It changes no position asked, only the values backed up (no cost).
   P keeps the scorer's own value when every line from it was left out. A position not expanded (the depth
   reached, the budget hit) keeps the scorer's value. The root: as at depth 1 with these values (a kept root
   action blends over its kept replies only), each world's scores, then the worlds' weighted mean.
   **The reward mix** (0.8, CG 0.9.0.dev15, pcsa's request Q): with **`rewardmix`** W above 0 (0..1, default
   0.1) every leaf's value v, once its call is answered, becomes **(1 − W) × v + W × f(R)**, once, before
   anything reads it:
   - R is the built-in reward of the leaf's line from the decision's root, as the search without a scorer
     sums a line: per turn t of the line the change of `lookahead::position` (ours less theirs, `share`)
     counted by `lookahead::counted` (a gain times `discount`^(t − 1), a loss in full), the replacements
     played on inside a turn part of its change, less the leaf's `lookahead::one_hit` with `onehit` (as
     the search without a scorer ends a line). t is the level; at a replace root the level less one (at
     least 1): the replacement and the next turn both count as the first, as without a scorer.
   - f(R) = mid + half × tanh(R / **`rewardscale`**), mid and half the middle and half the width of the
     scorer's scale; `rewardscale` above 0 to 1000, default **11** (one full Pokémon, `mon_value(1, share)`).
     On (−1, 1): tanh(R / 11), so a 50% hit on a full Pokémon (R ≈ −2.7) gives −0.24, a knockout from full
     (−11) −0.76, two knockouts −0.96; within 5% of linear up to |R| ≈ 4.5. Bounded, so a line that does not
     end the game stays strictly inside the scale: a loss below everything, a win above.
   - A position searched further is not mixed twice: its value is overwritten by the backup of its
     children, whose rewards hold the whole line from the root (their one hit replacing its own). A
     position not expanded keeps its own mixed value, its one hit included.
   - Unchanged: finished games (their fixed values at every W), the positions asked, the engine steps
     (none added: the reward reads States the search already holds), the guard and the fallback ranking
     (the built-in one step ahead), the memory bound and the time budget. The blends (`blend`,
     `innerblend`), the worst term, the best of our actions, the depth-1 scores that rank `rootkeep` and
     `rootmargin`, and the worlds' mean all act on the mixed values; so from depth 3 the root actions kept
     can differ from W = 0's. `value` (the root's) stays the scorer's. With `cache=1` a leaf found again by
     its arrays is the same only with the same reward bit for bit.
   - W = 1 is the built-in reward alone **on the scorer's tree** (its odds, blends, play-on through
     replacements, `samples` 1), not the search without a scorer. W = 0 skips all of this: the search of
     0.7.2 bit for bit.
   - Cautions: R leans negative (losses in full, gains discounted, a one hit at every line end), so a line
     that ends earlier can look better than a deeper sibling; one draw makes R noisy, and the worst term can
     catch an unlucky draw (`samples` 2 or more, or a `blend` near 0.8); `one_hit` is pessimistic and
     ignores the foe's pending Mega (`onehit=0` or `discount=1` are knobs); with W above 0 `score` is no
     longer a win estimate. A scorer's value that is not finite still leaves its line out.
   - Cost: per leaf one `position` and one `one_hit` (a few damage estimates, about 1 to 3 µs), per
     expanded position one `position`; about 40 bytes per position, not counted by the memory bound. Suggested to replay: W 0.1 to 0.3.
7. **Time budget** `budget_ms` (default **7000**, the live setting for a phone; 0 = no limit: nothing is
   predicted or cut). The clock starts when the decision's search starts (before its worlds are built).
   - **The prediction** (0.5.1). CG measures each call of the scorer (positions, ms) and each level it
     builds (positions, ms building them: steps, events, arrays), the latest 16 of each, kept **across
     decisions** by the player (reset when its scorer is set), so a decision's first call is predicted too.
     A call of P positions is predicted to take `a + b x P` ms: the least-squares line through the calls
     kept, its per-call part `a` held between 0 and the quickest call's ms (0 when every call had one size),
     `b` the rest of the calls' ms over their positions. A margin is kept: a tenth of the budget, at least
     100 ms but at most half the budget (so budgets under 200 ms can still search deeper). A level **fits**
     when the ms elapsed + its positions x (ms building a position + `b`) + `a` + the margin is at most
     `budget_ms`.
   - **A level's size is estimated before it is built**: the frontier positions that can be searched
     further x the children per such position. Level 2 unpruned: the roots' children in the first call (per
     root all our actions x all their choices x the draws, with the between positions). Pruned and no
     pruned level built yet: that x min(`keepours` + S, A) / A x min(`keeptheirs` + 1 + U, T) / T, A and T
     the roots' counts of our actions and of their choices (averaged over the worlds; `mass` keeps fewer, so
     this tends to be high), U the roots' count of their switches with `keepswitches` (else 0), S of our
     switch actions with `keepourswitches` (else 0). Later levels: the children per position searched further of the level before.
   - **The first call is always made**; when it is predicted not to fit (from earlier decisions' calls),
     `first_over` says so.
   - **Depth 2**: when the full level 2 does not fit, level 2 is built with the pruning of depth 3 (`rootkeep`,
     `keeptheirs` and `mass` with the guard, `keepours`; only the kept root actions can then be chosen): cut
     `pruned_level_2`. When that does not fit either, level 2 is dropped: cut `dropped_level_2`, depth
     reached 1.
   - **Depth 3 and 4**: a level that does not fit is dropped, and none deeper is searched, so every frontier
     position keeps the scorer's value of one level (the depth stays uniform): cut `dropped_level_N`, depth
     reached N - 1.
   - **While a level is built**, before each position searched further: when the ms elapsed + the predicted
     call for the positions built so far + the margin pass `budget_ms`, the building stops; at depth 2 the
     level is then built pruned if that fits, else dropped (not asked). With several builder threads (step 8)
     "built so far" counts every thread's positions, and the first thread to find the level past the budget
     stops them all. The building's rate (ms per position) is the level's wall time over its positions, so
     the prediction measures the real, parallel build either way.
   - The call under way is not cut: the budget holds as well as the prediction does (a scorer much slower
     than in its recent calls, say on a machine suddenly loaded, can still pass it). `budget_stopped` and
     `depth_reached` say a level was dropped, `notes.search.budget` (section 9) what was predicted and cut.

   **Pass a smaller budget for training and simulation** (`budget_ms=50` to 200 is about right for many
   games), or 0 for an exact, repeatable search. With a budget the depth reached depends on the machine's
   speed and load: **a search is deterministic for a seed only with `budget_ms=0`** (or a budget never
   reached: then the prediction changes nothing).
8. **Parallel building** (0.7, `threads`, 1..64; default: the machine's threads less one, at most 8). The
   worlds are independent: each world's positions of a call (history, root and the root's lines in call 1;
   the positions of ours searched further, with the guard's and the fallback ranking's steps, in the later
   calls; the root's guard steps when the root is cut) are built by one thread of a pool the player keeps,
   the worlds handed out in turn, and then put one after the other **in world order**, so each batch is the
   one a single thread builds, position for position (decision indices, `root_index`, `prev`, `parent`, the
   arrays), and so are the scores, the notes and the counts. The scorer is still called once per level, on
   the calling thread (a Python scorer keeps the GIL; the builders are Rust threads that never need it).
   `threads=1` builds on the calling thread alone. The builders share the CPU with the scorer's own threads
   (a network on a CPU has its own, e.g. pcsa's 6): they do not run at the same time within a decision (the
   building of a level, then its call), but other work on the machine (a second game, the controller)
   competes with both. The budget's prediction (step 7) measures the build as it really ran (from after the
   pool's threads are started, at the first search). Players run side by side in simulation or a tuning
   sweep should pass `threads=1` (each player keeps its own pool): by name, or for every player of a process
   with the environment variable `CG_LOOKAHEAD_THREADS=1`, which sets the default.
9. **Transposition cache** (0.7, `cache`, 0 or 1, **default 0**: opt-in). Within a decision, per world and
   per call, a position reached again is not asked again: a later line that reaches it takes the earlier
   position's decision index, so its value and odds are shared, and when it is a position of ours that is
   searched further its subtree is built and asked once (the frontier holds it once). Two positions are the
   same only by exact equality, a hash being only the bucket, and only when their lines agree on all a
   scorer may read beside the arrays: **the same `between` chain** (`prev`, followed back: the between
   positions are themselves shared only on the same chain, so the same `prev` is the same chain of the same
   arrays) **and the same `parent`** (in call 1 the same world's root), so the position's window (its
   world's history and root, the parent's sequence, its between positions) is the same for every line that
   reaches it. Beside that: a position that may be searched further needs the same State, the same view of
   our seat in full (`views::Views`: our Battle, the request, the emitter, the rows held) and the same draw
   seed (its search's draws depend on it), compared before it is observed; a position of the last level and
   a `between` position, whose only use is the scorer's answer, the same arrays bit for bit, compared once
   they are written (the cache is per world, so two worlds with other builds never share). A position found
   again is not in the batch at all: the batch stays compact and keeps every invariant of section 3 (one
   root per world, `root_index` its world's root, `prev` an earlier between position of the same world,
   `parent` among the earlier calls; held by `env/tests/search_speed.rs`,
   `cached_batches_keep_the_invariants`). The scores are those of `cache=0` bit for bit, also for a scorer
   that reads the chain and the parent; only the positions asked, the steps and the line counts of a shared
   subtree (`ended`, `capped`) are fewer. "The same scores" holds for a scorer whose answer for a row does
   not depend on the rest of its batch (the Rust ones here); a network evaluated in batches on a CPU or GPU
   can differ in the last bits with the batch's size, so with it the scores agree to within that rounding,
   not bit for bit. What differs between the lines that share a position is its own
   `ours`, `theirs`, `our_action`, `their_action` and `after`: they are those of the first line. **`cache=1`
   is for scorers that read only the arrays, the windows (history, `prev`, `parent`) and these
   invariants**; one that values a position by its per-line fields keeps the default 0. Where it hits:
   lines from one position that end the same whatever one side chose (a faster side's knock-out before the
   other moves, a move that fails), and the same replacement after them. `notes.search.cache` (section 9)
   and the count `scorer_cache_hits` say how often.
10. **Memory bound** (0.7.1, `memory_mb`, 0..1048576 MiB, 0 = none; default 4096, or the environment variable
   `CG_LOOKAHEAD_MEMORY_MB` when set). A decision's turn search holds, per call, the positions' arrays
   (8,334 bytes a position, `scorer::ARRAY_BYTES`), the leaves kept to be searched further (their State and
   our view, at most 24 KiB each, `lookahead::KEPT_BYTES`), a little per position asked (its values and odds,
   its lines' nodes), and while the scorer reads a call, the scorer's own memory per position
   (`Scorer::position_bytes`; the Python binding: the batch's copy into bytes plus the scorer's
   `memory_per_position`, else 160 KiB: pcsa's network measured up to 137 KiB a position in a call, sampled
   every 5 ms, so a little more at its true peak, with room). Before each
   call CG estimates its peak: the larger of its building (the parts of the worlds growing, then put together:
   twice the arrays, the frontier's kept leaves still held) and its asking (the arrays and the scorer's share),
   beside what earlier calls left (the positions asked, the frontier's leaves).
   - **The first call**: its positions are known before it is built but for the lines through replacements
     (half again allowed for them); while it would not fit, worlds are left out, **the lowest weight first**
     (equal weights: the later world first), one always kept (at most about 2,500 positions with
     `samples=16`); the worlds kept keep their order. Built, it is checked again with its real size, and
     worlds still left out by the same rule if needed. `worlds_left_out` counts them; `memory_over` (as the
     time budget's `first_over`) says the one world left was still estimated past the bound (it is searched
     all the same).
   - **Later levels**, as the time budget's (step 7): a level whose predicted size does not fit is pruned at
     depth 2 (`pruned_level_2`) or dropped (`dropped_level_N`); while it is built, before each position
     searched further, the positions built so far are checked, and the building stops when they no longer
     fit; a level built in full is checked by its size. So a level is cut exactly when its own size does not
     fit: **the same cut on any number of threads** (the building can pass the bound by at most the positions
     of one search step per builder thread, before any call, and the steps of a building the bound stopped
     are not counted). The leaves not searched further are freed as each level starts.
   - **Not covered**: team preview with the scorer (section 2.2) and its playouts (section 2.3) are not bounded
     by `memory_mb` (their batches are a few thousand positions; the soaks below stayed within the turn
     search's peaks).
   - `notes.search.budget.cut_reason` is "memory" when the bound made the cut or left worlds out ("time" for
     the budget), `memory_estimated_mb` the search's estimated peak (its largest call), and `scorer_memory`
     counts the decisions the bound cut. Without a cut the search is unchanged, bit for bit.
   Measured (bench/results/2026-12-05-dev12.md): the peak allocated in a decision stays under the estimate
   (at most 0.94 of it, `env/tests/memory.rs`), and with pcsa's network the whole Python process stays under
   3 GB with the default in the worst cases that crashed 0.9.0.dev11 (depth 4, 24 worlds, `keepswitches=1`,
   no budget: 0.9.0.dev11 grew past what the machine could commit, and torch then wrote to memory it could
   not commit: an access violation, exit 139).

Held by `env/tests/search_speed.rs` (0.7): on 2, 3 and 4 threads every batch, score, matrix and count of
depth 2, 3 and 4 equals one thread's (with and without the cache and `keepswitches`); the cache changes no
score, kept reply or choice at depth 1 to 4 and asks fewer positions; with the opponent's switches at no
odds every switch is kept at the pruned root for every kept action, and below it (`keepswitches=0`: pruned
as moves); `keepourswitches`; the options. Held by `env/tests/scorer_depth.rs`: depth 2 equals a plain recursion written in the test with the material
scorer (every pair value and score, 70 decisions, 10 at replace requests); calls = levels and the fields
below relate as stated; the pruning bounds; the guard keeps the built-in worst reply; the fallback ranking
without our odds; the budget; determinism with `budget_ms=0`; 0.7.2: depth 2 equals that recursion also with
`innerblend` other than `blend` (the root's blend at the root, `innerblend` below it), the kept root actions are
those of `rootmargin` and `rootmax` over a depth-1 search's scores, and `innerblend` equal to `blend` or
`rootmargin=0` give the pinned digests of 0.7.1 (`env/tests/scorer_budget.rs`). `env/tests/scorer_budget.rs` holds 0.5.1: with
a scorer of 5 ms per call and 0.2 ms per position each decision keeps a 600 ms budget at depth 2 and 4, depth
2 prunes before it drops, the notes and counts, and `budget_ms=0` gives the search of 0.4 bit for bit.
When the scorer's call fails, the decision falls back to max damage as any failed search does (counted as
`fallback` and `scorer_errors`). Team preview: section 2.2.

### 2.2 Team preview (0.5)

With a scorer, team preview asks it too (option `previewscorer`, default 1; `previewscorer=0`: the matchup
preview of the README, as without a scorer, which stays exactly as it was: held by
`env/tests/scorer_preview.rs`, `without_a_scorer_the_preview_is_unchanged`, the picks of 800 previews equal
0.9.0.dev6's).

1. **Our options**: every three of ours that `onemega` allows (all 20 of six without it), each with each of
   its members as lead: **60 options**, 30 with `onemega=1` and one Mega Stone holder (36 with two). `lead=`:
   in a three that holds one of the listed species, only the first listed one leads it (`lead=a+b` with
   both in a three: a). An option's picks are its lead, then the other two in ascending index. Order: by
   three ascending, then by lead, except that the **matchup preview's pick** (its three and lead) is first.
2. **Their worlds**: every possible three of their six (20, `worlds::completions`), weighted by the bring
   rates (`brings`: per three the product over their six of the rate of those in it and 1 − the rate of those
   left out, normalised; all equal without a file); each three's builds as the turn search draws them
   (section 7: `worlds` 2 or more gives max(`worlds`, 20) worlds, so one draw per three by default; `worlds=1`
   the fill's builds per three), every member complete (`complete::problems`, counted in
   `builds_incomplete`); then each world with **each of its members as lead** at a third of the world's
   weight: **60 worlds** by default. Sorted by weight, heaviest first (ties keep that order). A preview
   world's id is its world's id, `-l` and its lead's preview index: `c013-d0-r0-l1`. With the lookahead
   option `theirmega` W below 1 (CG 0.9.0.dev14; default 0.3, 1 off) a three whose drawn builds do not hold
   exactly one Mega Stone holder weighs W times as much before the leads are split, the worlds' weights
   renormalised to their sum; W = 0 leaves it out, since in step 5 a world kept at any weight counts in full
   in the worst term (README, option `theirmega`).
   Then two rules of the owner (CG 0.9.0.dev14, 7 Dec 2026; team preview only, the turn search unchanged)
   cut those (world, lead) entries, every `previewdraws` draw and `worlds=1` alike: first `theirlead`
   (species ids joined by `+`, default `grimmsnarl+ninetales+ninetalesalola`, `none` off): when one of
   their six (its preview species, or its species) is listed, only the entries whose lead is a listed species
   present are kept (with several present, any of them leads); then `previewmega` (0|1, default 1): the
   entries whose three holds no Mega Stone holder (`worlds::stone_holder`, as `theirmega` counts them) are
   left out; two or more stay (`theirmega` weights them). A rule that would leave no entry, or only entries
   of weight 0, changes nothing.
   The entries kept keep their order and weights, which are not renormalised: step 5 divides by the
   weights' sum, the worst term and step 6 see only the entries kept, and section 2.3 draws its worlds by
   weight over them. Rule counts `theirlead` and `previewmega` (previews where the rule removed entries);
   with an option on the notes carry it (below).
3. **Positions**: per world in that order, per option, our Battle at **our first turn request** with that
   three and lead of ours against that three and lead of theirs: our Battle at team preview as a Builder, our
   picks, the game started from our team (our sets as the Battle holds them) and the world's builds, the
   leads' entry rows and the turn-1 request, as the environment sends them (`scorer::turn_one`). The engine
   draws nothing before turn 1 but what the leads' entry effects draw; those draws come from a seed fixed per
   world (mixed from the battle's key and `seed`), shared by every option. The arrays as a root's: `kind` 1,
   `mask` our legal actions, the world's three as the truth (section 3). Held by
   `turn_one_gives_the_real_first_turn_request`: on 300 real games (both orders of the environment), the
   Battle and arrays built from the preview Battle, both sides' picks and the opponent's true sets equal our
   seat's real first turn request in 300 of 300.
4. **One call** with every position (the batch's `preview` true, `call` 1, `offset` 0). One value per
   position is read; odds are not read. **No turn is searched** (pcsa's question 6, below).
5. **An option's score**: `blend` × Σ weight(w) v(o, w) / Σ weight(w) + (1 − `blend`) × min v(o, w), over
   the worlds where v(o, w) was built and is finite (`scorer::blended` with the worlds' weights as the odds:
   the turn search's rule). The highest wins; an exact tie goes to the first option, so to the matchup
   preview's pick whenever it ties for best (a scorer that cannot tell the options apart, such as the
   material one, whose values are all equal at turn 1, keeps today's picks).
6. **Time budget** `previewms` (default **5000**, 0 = no limit): before each world after the first, past
   `previewms` ms since the preview began, no further world is added and the call is made with the worlds
   built (notes `budget_stopped`, `worlds_used` below `worlds_available`): the worlds kept are the heaviest.
   The call itself is not cut, so the answer can pass the budget by the scorer's time. Deterministic only
   with `previewms=0` or a budget not reached (held by `a_preview_without_a_budget_is_deterministic`).
6a. **Build draws** `previewdraws` N (1..8, default **1**; with `worlds` 2 or more): their worlds are
   drawn N times independently (draw 0 is the draw of `previewdraws=1`, so 1 is unchanged), each world at 1/N
   of its weight; a later draw's worlds are numbered after the earlier ones of the same three (`d` in the id),
   so ids stay distinct; positions grow N-fold. The turn search's worlds are not affected. With `worlds` 1 the
   fill is fixed, so there is one draw whatever N. The scorer block of the notes gives `previewdraws`.
7. **Failure**: the call fails (an error or a panic in the scorer or the preview), or no position could be
   built (fewer than three of ours, no opposing preview): the matchup preview answers, counted as
   `preview_fallback` (not in `fallback`), a failed call also as `scorer_preview_errors`; the reply's
   `notes.search` is `{"answered_by": "fallback", "reason": "preview: scorer: ..."}`. `KeyboardInterrupt`
   and `SystemExit` raised in `score` reach the caller and are not counted.

**Question 6 (pcsa): one turn-1 value per pairing, no search.** The opening position already holds what a
turn deeper would look at (both leads, both benches, every build): a value network trained on whole games
prices the matchup there, and its value is what the blend needs. A turn deep per pairing would multiply the
positions by the lines of turn 1 (about 5 of our actions × 4 of theirs, plus replacements played on): some
72,000 positions instead of 3,600, about 1.3 s of building alone at the measured 18 µs per position before
the network's own time, for a choice made once per battle from values that differ little at depth 1. One
value per pairing is the request as asked; searching a turn deep can be added as an option later if turn-1
values prove too flat to rank the options.

**How long a preview may take in a live Session.** The Session answers a `preview_request` when the Player
returns; CG sets no deadline of its own. The preview costs the building of its positions (about 66 ms for
3,600 positions on one thread with the material scorer, section 10) plus the scorer's call on 3,600
positions (with pcsa-modeling's network on CPU, batched, the call is the part to measure). `previewms` bounds
the building only; pcsa waits for the answer up to its own deadline less its tap reserve, so set
`previewms` below that by at least the scorer's time on 3,600 positions.

### 2.3 Team preview by playouts (0.6)

With a scorer and `previewplayouts=1` (default 0), team preview plays our options out after section 2.2.
`previewplayouts=0` is section 2.2's preview bit for bit (held by `env/tests/scorer_playouts.rs`,
`without_playouts_the_preview_is_unchanged`: the picks, notes and batches of 120 previews over three
configurations digest as 0.9.0.dev8's). `previewscorer=0` keeps the matchup preview with or without it.

1. **Section 2.2 first**: its options (step 1), its worlds (steps 2 and 6a), its call and its pick. That pick
   is the fallback and the tie-break below; a failure there is section 2.2's (step 7: the matchup preview).
   Its building stops at `previewms` as in step 6, and its time counts in the limit of step 6 below.
2. **A playout**: one (option, world) pairing played from our first turn request (built as in section 2.2
   step 3, from the playout's own seed) to the end of the game, without search, with the scorer's odds as
   the policy of **both sides**. At each request where either side has more than one choice, our seat's
   position (our Battle as the environment would show it, the world's three as the truth: the arrays of a
   leaf, section 3) goes to the scorer:
   - **ours**: the action with the highest `ours` odds among our legal actions (ties to the first in the
     turn search's order: Mega variants, moves, switches). None given (`score_with_ours` false, or all 0 on
     our actions): the built-in one-turn worst case `keepours` falls back to (section 2.1: each of our
     actions one engine step against each of their choices, by the built-in position; the best worst),
     counted `ours_missing`. An action the engine refuses (our Battle's options can allow a switch out of a
     trap the Battle has not shown) gives way to the next best;
   - **theirs**: the same position's `odds` (their 14 actions in our observation's numbering) mapped onto
     their choices as at a root (section 5, `labels::opp_entries`, shared evenly by choices of the same
     action), the highest (ties to the first choice; all 0: the first choice);
   - the **best, not a draw from the odds**: a network's greedy policy is its best guess of each side's play
     (pcsa's former preview search played greedy too); the playouts already differ by their worlds and the
     engine's draws, and sampling would add the policy's own noise to results that few playouts per option
     must separate. A scorer with flat odds (the material one) plays their first choice every time;
   - steps where neither side has a choice are played without asking; replace requests (faints, pivots, on
     either side or both) are played the same way: our position at our replace request (`kind` 2), or where
     we are not asked (`kind` 3, `mask` 0) when only they replace.

   Each step draws from the playout's seed and its step count; a playout's seed is shared by every option
   that plays the same world draw (common draws).
3. **A result** on the scale: the top for a win, the bottom for a loss, the middle for a tie (section 4). A
   playout that has played `previewturns` turns (1..200, default 40) is cut there and takes the scorer's
   value of its position (`turn_cap_hits`); one the time limit stops takes the value of its last position
   asked (`cut`); a playout with nothing valued (a failed step; a value not finite and none before) has no
   result (`failed`). At a replace request our Battle, which in the live order has not read the turn's rows
   yet, can offer a replacement the engine refuses (one that came in during the turn and fainted): the game
   would refuse it and ask again, so the engine's first replacement stands in (0.7, CG 0.9.0.dev11; counted in
   `replace_fixed`); any other choice the engine refuses fails the playout.
4. **Batched**: one call per playout turn holding every playout in flight in the round (all its options,
   all its world draws). The batch: `preview` true, `call` 2 and up (the preview's call number, section
   2.2's being 1; 255 from the 255th on), `offset` the positions of the preview's earlier calls, `worlds`
   every world of section 2.2 (all available), `turn` the preview Battle's. Positions: `world` its world,
   `ours` its option (into `notes.search.options`), `root` 1 and `root_index` its own index, `level` the
   turns its playout has played (at most 255), `theirs`, `our_action`, `their_action`, `prev` and `parent`
   −1, `history` and `between` 0, `after` 0; by option, then by world draw. `values`, `odds` and `ours` are
   read at every position.
5. **Rounds** (successive halving): round 1 plays every option against K world draws, drawn by weight with
   replacement (seeded from the battle's key and `seed`; the same draws for every option of a round). After
   a round the better half, rounded up, of the options left is kept by their scores so far (step 7; ties to
   section 2.2's score, then the lower index), and the next round draws its own worlds. The rounds end with
   the round whose halving would leave one option (60 options: 60, 30, 15, 8, 4, 2, six rounds; 36: 36, 18,
   9, 5, 3, 2), when no option has a result, or when the time is up; the options of the last round played
   are the **options left**.
6. **K and the time limit**: `previewms` (0..3600000, default 5000; **with `previewplayouts=1` pcsa should
   pass 25000**, the game giving about 90 s at team preview) bounds the **whole** preview, section 2.2 and the
   scorer's time included, predicted as `budget_ms` is for turns (section 2.1 step 7: the scorer's ms per
   position and per call from its latest calls, the turns' and section 2.2's call included; the ms building a
   position; the same margin, a tenth of the limit, at least 100 ms, at most half):
   - a round's K: 0.9 of the time left less the margin, shared evenly by the rounds still needed, less the
     predicted ms of the round's calls (the most calls a round took so far, `previewturns` + 6 before any,
     times the ms per call), over the predicted ms of an option's playout (its positions, the mean of the
     playouts finished so far, 30 before any, times the ms building and scoring a position); at least 1 in
     round 1 and the previous round's K after, at most what fits in the time left, at most 4,096 playouts in
     a round. **A round predicted not to fit with K = 1 is not started**;
   - **before each playout turn** the turn is predicted (its positions built and scored, the call); when it
     would end past the limit less the margin, the round stops (`budget_stopped`) and its unfinished
     playouts take the value of their last position asked (step 3);
   - `previewms=0`: no limit; K is 4 in round 1 and doubled each round (4, 8, 16, ...), so a preview by
     playouts is a pure function of the Battle, the options and `seed` (held by
     `playouts_without_a_time_limit_are_deterministic`).

   The playouts' times are not kept for the turns' predictions.
7. **An option's score**: over its playouts so far, per world drawn the mean of its playouts' results; the
   mean over its playouts (the worlds were drawn by weight, so each playout counts once: the weighted mean)
   and the worst of its worlds; `blend` × mean + (1 − `blend`) × worst, the turns' rule.
8. **The choice**: among the options left, the best score. A tie for the best: the tied option with the best
   section 2.2 score (section 2.2's pick whenever it is among them; `chosen_by` "turn_one", reason "tie"). No
   option left with a result: section 2.2's pick (reason "no result"). The picks are the chosen option's (the
   matchup preview's own picks when it is that option, as in section 2.2).
9. **Failure**: a scorer error (or a panic) in a playout call: section 2.2's pick answers, counted as
   `preview_fallback` and `scorer_preview_errors`; the reply's `notes.search` is the whole preview's with
   `answered_by` "fallback" and `reason` "preview: playouts: scorer: ..." (Python: also in
   `ScorerPlayer.errors`). `KeyboardInterrupt` and `SystemExit` reach the caller as in section 2.2.

Held by `env/tests/scorer_playouts.rs` and `python/tests/test_scorer.py` (`test_preview_by_playouts`,
`test_preview_playouts_that_fail_keep_section_2_2s_pick`): playouts reach the game's end; both sides follow
scripted odds; one call per playout turn with every playout in flight, each option of a round on the same
draws; halving as by hand; the cap's value; the limit kept with a scorer that spends a known time per position
and per call; ties and no result keep section 2.2's pick; determinism with `previewms=0`; failure. Cost:
section 10.

## 3. What the scorer is given

One batch per call (`env::scorer::Batch`; in Python `champions_gym.scorer.ScorerBatch`):

| Field | Type | Contents |
|---|---|---|
| `battle_key` | int (u64) | `Battle::key`: tells battles apart (one scorer may serve several) |
| `turn` | int | the Battle's turn at the decision |
| `worlds` | list of str [W] | the world ids (section 7), in `notes.search.worlds` order |
| `call` | int | the call of this decision, 1 first (depth d: at most d; at a preview by playouts, section 2.3, section 2.2's call then one per playout turn, 255 from the 255th on) |
| `offset` | int | the positions of the decision's earlier calls: this batch's position i is the decision's position `offset` + i (its **decision index**); 0 in call 1 |
| `preview` | bool | 0.5: true for a team preview's batch (section 2.2, positions below; 0.6: also the playout calls of section 2.3, `call` 2 and up); false at every turn and replace request |
| per position | [N] each | `world`, `root`, `root_index`, `ours`, `theirs`, `our_action`, `their_action`, `history`, `after`, `between`, `prev`, `level`, `parent` (below) |
| `obs` | MODEL.md arrays with a leading N | `rows` [N,6,312], `row_ids` [N,6,8], `field` [N,86], `last` [N,45], `last_ids` [N,4], `mask` [N,14], `opp_prior` [N,14], `opp_preview` [N,6], `opp_preview_seen` [N,6], `seat` [N], `kind` [N], `decision` [N] |

| Position field | History entry | Root | Between | Leaf |
|---|---|---|---|---|
| `world` | index into `worlds` | the same | the same | the same |
| `root` | 0 | 1 | 0 | 0 |
| `history` | 1 | 0 | 0 | 0 |
| `between` | 0 | 0 | 1 | 0 |
| `root_index` | its world's root | its own index | its world's root | its world's root |
| `ours` | −1 | −1 | the line's pair | index into our searched actions (`notes.search.actions`) |
| `theirs` | −1 | −1 | the line's pair | index into the world's choices (`notes.search.worlds[w].theirs`) |
| `our_action` | −1 | −1 | the line's pair | our action, 0..10 (MODEL.md section 5) |
| `their_action` | −1 | −1 | the line's pair | their choice as an action of the root's observation, 0..13 (section 5) |
| `after` | 0 | 0 | replacement steps before it | replacement steps played on after the step (0: none) |
| `prev` | −1 | −1 | the `between` before it in its line, −1 none | the last `between` before it in its line, −1 none |
| `level` | 0 | 0 | its line's level | 1 in call 1 |
| `parent` | −1 | −1 | its line's | −1 in call 1 |

**Positions of a preview batch** (0.5, `preview` true): one per (their world, our option), by world (the
order of `worlds`, heaviest first), then by option; each our Battle at our first turn request (section 2.2),
read like a root: `world` the index into `worlds` (their three and lead), `root` 1, `root_index` its own
index, `ours` the index into our options (`notes.search.options`), `history`, `between` 0, `theirs`,
`our_action`, `their_action`, `prev`, `parent` −1, `after` and `level` 0; `turn` is the Battle's at preview
(0). Its odds are not read. A playout call's positions (0.6, `call` 2 and up): section 2.3 step 4.

**Positions of call 2 and up** (depth 2 and up) are leaves and between positions only, all of level c in
call c. Each batch is self-contained (`prev` and the arrays index within it), and these fields relate it to
the earlier calls of the decision:

- `parent`: the decision index of the position of ours it was reached from by one searched turn (a leaf of
  the call before, same world, level c − 1);
- `ours`, `theirs`: our action's index among the parent's actions (Mega variants first) and their choice's
  index among the parent's opposing choices; `our_action`: that action in the parent's observation (0..10,
  −1 where we were not asked at the parent), `their_action`: their choice as an action of the parent's
  observation (0..13);
- `root_index`: the decision index of its world's root (in call 1, so also its index there);
- `after`, `between`, `prev`: as in call 1, within its own line from the parent.

A deeper leaf's window is: its world's history, the root, then for each level its between positions and its
leaf in order (follow `parent` and `prev`). A scorer that wants those earlier positions keeps the batches of
the decision (one `battle_key`, `turn`, and `call` counting up from 1); CG does not send them again.

A **between** position is one of our replace requests inside a line (a faint or a pivot of ours during the
step, or a replacement that itself fainted): our Battle at that request in the **environment's order**
(option `rowsfirst`, default 0: the live order, the turn's rows not yet shown; `rowsfirst=1`: the rows
first, `BatchEnv(replace_before_rows=False)`), `kind` 2, its values and odds not read. One is sent per such
request and shared by every line that answers it; a leaf's `prev` and then each between's `prev` give our
replace requests between the root and the leaf, latest first. A leaf's window is then: its world's history,
the root, its between positions in order, the leaf.

Order: per world, its history entries oldest first, its root, then its lines by our action, their choice
and draw (within a line: a between position before the lines that answer it, then our replacement and
theirs). Every world has exactly one root, in call 1. In call 2 and up: by parent (in decision index order),
then by our kept action, their kept choice and draw. In Python the
position fields are int32 arrays [N] (`root` and `history` 0 or 1), numpy when installed (read-only), else
typed memoryviews; every field and every `obs` array is read as an attribute (`batch.rows`, `batch.root`,
`batch.obs.rows`) or by key (`batch["rows"]`); `worlds` is a list of str, `battle_key`, `turn` and `n` ints.

**The arrays** are those `champions_gym.tensors(battle, opp_sets=S)` gives for the position's Battle, S being
the world's three as its engine State holds them (MODEL.md section 2's fill with the truth, the world's guess
as the truth):

- a **root** or a **history entry**: our Battle at that request **as the environment gave it**, in whatever
  order it ran (in the live order a replace request comes before the rows of its turn, MODEL.md section 1);
  `mask` its legal actions (before rule masks), `kind` 1 or 2;
- a **leaf**: a copy of the root's Battle as a Builder (`battle::Builder`), given our orders, each step's
  events for our seat (`emit`, the rows the phone's log would show) and the requests as the environment sends
  them, played on to our next turn request (`kind` 1) or to a turn where we have no choice (`kind` 3, `mask`
  all 0, observed as for a turn). A leaf never ends at a replace request, so it is the same Battle in both
  orders of the environment: **the scorer needs no order setting**;
- `opp_prior` everywhere is MODEL.md section 6 computed from the Battle with the world's sets revealed (the
  `opp_sets` case: 0 or 1; a 0 there is an action that is no choice in that world's sets), not the engine's
  options;
- `seat` is 0 and `decision` −1 everywhere (the Player is not told its seat or the request id).

Held by tests (`env/tests/scorer.rs`): (a) `a_searched_step_gives_the_real_next_observation`: on 240 random
games, replaying each real step from our Battle at the request with the real State and outcomes, the Battle
and arrays reached equal our seat's real next request with the true sets in 4,111 of 4,111 steps (465 of
them ending at replace requests, rows applied first) and the Battle in all 470 steps after which we were not
asked, except 7 differences in 6 steps under an Illusion user's disguise, which a fresh emitter does not know
(with the game's own emitter there are none; the search's worlds have no disguise either: `from_battle` takes
what the Battle saw as true). (b) `played_on_to_the_next_turn_request_in_both_orders`: from each turn
request of ours through every step to our next turn request (our replacements and theirs between), with the
real States, outcomes and emitter: equal Battle and arrays in 2,708 of 2,708 (589 through replacements) with
`replace_before_rows=False` and 2,703 of 2,703 (582) with `True`; and at our replace requests inside those
lines, played with `rowsfirst` matching the environment, the between position's Battle and arrays equal the
real request's in 315 of 315 (`False`) and 302 of 302 (`True`).

## 4. What it returns; the scale

Rust: `Scorer::score(&mut self, batch, values, odds)` fills, both arriving zeroed, `values` f32 [N] and
`odds` f32 [N, 14]; `Scorer::scale() -> (bottom, top)`; `Scorer::history()` (section 7, default 0);
`Scorer::notes()`, its own notes on the last call as JSON text (default none); `Scorer::position_bytes()`
(0.7.1, default 0), the memory one of its calls takes per position beside the batch (section 2.1 step 10).
The search calls
`Scorer::score_with_ours(&mut self, batch, values, odds, ours) -> Result<bool, _>`, which also may fill `ours`
f32 [N, 14] (arriving zeroed) and returns whether it did; its default calls `score` and returns false, so a
scorer of 0.3 works unchanged. Python: section 8.

- `values`: each position's value for us. Read at leaves and roots (a root's value is the world's value of
  the current position in the notes); not read at history and between positions.
- `odds`: the opponent's actions' odds. Read at the roots and, from depth 2, at every position searched one
  turn further (section 2.1), each against its own observation, and at every position of a preview's playout
  calls (section 2.3); others are ignored (returning zeros there is fine). They need not sum to 1; an entry not finite or below 0 counts 0.
- `ours` (optional): our own 14 actions' odds in each position's observation (the entries of `mask`, MODEL.md
  section 5). Read at depth 3 and up, at expanded positions below the root, to keep our `keepours` best
  actions, and at every position of a preview's playout calls, where our best by them is played (section
  2.3); an entry not finite or below 0 counts 0; none given, or all 0 on our actions at a position: the
  built-in fallback ranks them there (section 2.1).
- The scale: a lost game is worth `bottom`, a won one `top`, a finished game otherwise (a tie) the middle.
  Values should lie inside the scale (a scorer may clamp into it); they are used as given. A finished game
  is never sent to the scorer. An error from `score` fails the decision's search (section 2).

## 5. Their actions and the engine's choices

The odds are over the 14 actions of the **root's** observation in the world (MODEL.md sections 5 and 6, the
fill with the world's three as the truth): 0–3 their active's move slots, 4–7 the same with Mega Evolution,
8–10 their token rows 3, 4, 5. Each of the world's choices is one action, by the rule the training labels use
(`labels::opp_entries`, the same helpers as `step_labels`; held by test (a): the opponent's real choice maps
to its label's `opp_action` in 4,581 of 4,581 labelled steps):

- **Move**: the slot of the move in their active's move slots as that fill shows them (revealed moves of the
  set in their slots, the set's other moves in set order in the empty slots); with Mega Evolution +4. A
  transformed active: its copied moves' slots. Under Illusion, the slots of the row of the Pokémon really on
  the field.
- **Struggle, a recharge, or a locked move outside the slots**: 0. A locked move in the slots: its slot.
- **Switch** to the world's member in State slot p: 8 + its row − 3, its row being its place in the rows of
  that fill (row 3 their active, then those seen, then the world's members not seen yet, each in preview
  order). With `unseen=1` a switch to a member not seen yet is 9 or 10: its row in the world's truth.
- **No choice** (they do not choose this step): 0.
- **At our replace request**: only their replacement at the same moment is a choice (a switch as above);
  otherwise their one choice is "none", 0.

Then: each choice takes the odds of its action; choices that share an action share its odds evenly; odds on
actions that are no choice in the world are dropped; the rest is renormalised; when nothing is left (all 0
on the choices), the choices are equally likely (`scorer::reply_odds`).

## 6. Where a line ends

| After a step | Then |
|---|---|
| the game is over | not asked: top, bottom or middle of the scale |
| the step failed (the engine refused it) | not asked; the line is left out |
| a replacement is pending: ours, theirs or both (a faint, a pivot move, a forced switch, a double KO) | played on: one step per combination of our replacement and theirs (all their remaining members of the world's three may come in); over ours the best, over theirs `blend` × mean + (1 − `blend`) × worst with equal odds; a double KO is at most 2 × 2 lines per draw. A replacement that itself faints and needs another is played on by the same rule |
| more than 4 replacement steps after the step (`MAX_AFTER`) | the line is left out and counted (`capped`) |
| we have no real choice next turn (locked into a move, recharging, Struggle only) | a leaf, `kind` 3, `mask` 0: the environment shows no request then (`auto_locked`) |
| a normal turn | a leaf at our turn request, `kind` 1 |

## 7. Worlds through a battle, and the history

**Ids.** A world's id is `c<three>-d<draw>-r<redraws>`, e.g. `c013-d0-r2`: the three preview indices of
the opponent's team it holds (ascending), its draw number within that three, and the number of builds its
draws passed over that are now excluded, summed over its three. When `speedfix` repaired a member's nature and Speed points to
fit the turn order seen, the id ends in `-s` and four hex digits of the repairs (`c013-d0-r2-s3fa1`,
`World::id`). Worlds are a pure function of the Battle, the battle's key, theplayer's `seed`, the builds table and the bring rates: the same Battle gives the same worlds after a restart
(with the same table and rates).

- **What stays**: from one decision to the next a world keeps its id and its drawn builds while nothing it
  holds is contradicted. `c013-d0` (the three and the draw) stays as long as that three is possible.
- **A repair**: a new turn-order fact of ours can change, add or remove a repair without any reveal; the
  `-s` suffix changes with it, so an id can change while no build was replaced.
- **A redraw**: when a reveal (a move, item, ability, Mega Stone) excludes one of its builds, that member
  takes the next build its draw reaches (below) and `r` grows; Item Clause can move another member's build at the same time,
  and in that rare case the sum `r` can stay equal: compare `notes.search.worlds[].three` to be exact.
  A member with no build in the table keeps the fixed rule (revealed moves plus placeholders), which changes
  as moves are revealed without changing the id.
- **The completions narrow**: when an opposing Pokémon enters, every world whose three lacks it disappears
  (10 possible threes once their lead is out, 4 after a second has entered, 1 after the third). The total
  stays max(`worlds`, threes), so a surviving three can gain draws: new ids `c013-d1`, ... Weights are
  renormalised. From 0.5.3 the draws are then made again over the worlds left (below), so a surviving
  world can keep its id while a member's build changes: compare `three` to be exact.
- `worlds=1` (and `sets=`, `oracle=1` without `worlds`): one world with the fixed fill.

**Draws (0.5.3).** Per opposing Pokémon, the worlds holding it are laid one after another on [0, 1), each
over a length its weight's share (in an order of its own per Pokémon, from the battle's key), and its point
is the middle of its length, all moved by one offset; its builds are laid on [0, 1) by count (times the
damage facts' factor, CG 0.9.0.dev13: below), grouped by item. A world takes the build under its point; when that build is excluded (a reveal, an evidence check,
Item Clause), the point's place inside that build's interval is read on [0, 1) again, until a build that
passes. So each build's share of the worlds' weight is its count share among the builds that pass, within
about one world's weight (the exponential race of 0.5.2 and before drew each world on its own: 16 worlds gave
a Glimmora with 55% Focus Sash in the table Focus Sash in 28% of their weight), and a world's build changes
only when a build on its draw's way is excluded, as before.

**Item rules and two more checks (0.7, CG 0.9.0.dev11).** Item Clause holds without exception in every world:
no member holds an item another of theirs is known to have had (shown, used up such as a spent Focus Sash
or an eaten Berry, knocked off, or its Mega Stone) while items cannot have changed hands (its holder holds
it in every world, an Illusion possible or not), nor one a teammate drew in that world (always: the draws
are the team as brought); once items may have moved, an item shown is held against teammates only as
before. Before, the rule was dropped when every build that passed the other tests held that item.
Now that build is still drawn, keeps its moves, ability (unless only its Mega form has it), nature and
points, and its item is replaced by the fill's next choice (the species' items in the table by count, then
the fill's generic ones, never a Mega Stone), one that agrees with the evidence and speed facts (a speed
repair is made again for the new item; when none fits, the member's speed facts are dropped)
(`notes.search` member
`replaced: {"item", "why"}`; `clause=0` restores the old rule). Mega Stones are not limited: a world may hold
any number of stone holders, the engine lets one Mega Evolve per side, and once one of theirs has, the
others keep their stones in their base forms and every world's State has the side's Mega spent (members
holding their stone show `can_mega`). Two evidence facts join the others: `sitrus_berry` (on the field at
48% HP or less and above 0 from one action row to the next with no Sitrus Berry row) and `focus_sash` (our
move's first hit took it from surely full HP to 0 with no Focus Sash row); options `berry` and `sash`. A
world's id is unchanged by a replaced item; a new fact can change a member's build without a reveal, as a
speed fact can.

**More evidence (CG 0.9.0.dev13; the contract's fields unchanged).** A turn where their plain move came first
and ours, whose recorded choice was a plain move of the same priority, was stopped before it acted (it
fainted in their move's rows, flinched, or could not move) is a turn-order fact too (lookahead option
`speed_one`). When no nature and Speed points fit a member's speed facts, a drawn build whose item was not
shown, with four damaging moves, of a species the table shows with a Choice item and with no Choice Scarf
known on another of theirs is given a Choice Scarf before the facts are dropped (`scarf`: the member's
`repaired` names `item_before` and `item`, and the id's `-s` part changes with it); points a repair frees go
to HP, then Def, then SpD (`speedhp`). Damage facts (`damage`): each damaging hit between the actives with its
context (the newest four per Pokémon); a build that could not have dealt or taken it by CG's damage estimate
over the whole roll range has its count in the draws multiplied by 0.05 per hit it fails. The factor is the
build's own, so a reveal of another Pokémon moves no interval; a new hit can move a world's build without a
reveal, as a speed fact can. `damage_hard=1` excludes such builds instead while another passes every hit.
With `speed_one=0,scarf=0,speedhp=0,damage=0` the worlds and the batches are those without this evidence bit
for bit (CG 0.9.0.dev12's on the same pool: the digests in `env/tests/scorer_budget.rs` and `scorer_depth.rs`).

**History: CG sends it; the scorer keeps nothing.** A scorer declares how many earlier requests it wants
(`history`, default 0; a network reading its last 16 decisions asks for 15). At every call, for every
current world, CG puts up to that many earlier requests of ours in this battle before the world's root,
oldest first, each our Battle as it was at that request **re-observed with that world's current builds**
(the same fill as the root). A root's window is its history, then the root; a leaf's window is its world's
history, the root, then the leaf.

- **Which requests**: every request of our seat that a training window (`BatchEnv`) holds, in order, ending
  just before the root: turn and replace requests, those with a single legal action and those answered by
  the max damage fallback included; not the turns where we are not asked (`auto_locked`). A request asked
  again after the game refused our choice appears once (the later one); a request seen again (a resend, a
  replay) is not added twice.
- **Why stateless**: the owner's rule for this network is to recompute the memory from scratch when a build
  guess turns out wrong, and its training sequences hold one build from the first decision to the last. A
  scorer that held arrays could not refill them after a redraw; re-observing every earlier request with the
  world's current builds does exactly that, and needs no per-world state in the scorer.
- **Where the store lives**: in the player (`LookaheadPlayer`, kept only when the scorer wants a history),
  one entry per battle and side: the key is `Battle::key` with a hash of our team as brought to preview, so
  one player on both seats of a game keeps the two apart (unless both seats brought the very same six: then
  they share an entry, a known limit). An entry holds our Battle and request kind at each request, about
  5.3 KB each (with the evidence facts the Battle holds; 3,401 bytes before CG 0.9.0.dev13's damage and
  one-sided speed facts); a battle of 30 requests of ours is about 160 KB.
- **When an entry is cut or dropped**: a request equal to a stored one (a resend, a replay, the same game
  played again with the same seed) cuts the entry back to that request, so what follows is stored again in
  order; a request of an earlier turn than the last stored one starts the entry afresh; a team preview drops
  every entry of that battle's key (a new game: `play_games` and `players_run` need no call); the Python
  player drops all entries at `battle_end` and at a `battle_start` that is not a resend. At most 1,024
  entries are kept: past that, a new battle drops the least recently used entry, whose history is then empty
  if that battle comes back.
- **How requests reach it**: `choose_move` stores the request before anything else (single legal action
  included). A request answered without asking it (a live restart's replay with `played`, a resend) reaches
  it through the Session's `observe(battle, action, how)` hook with the Battle as it was at that request
  (LIVE.md section 3), which `ScorerPlayer.observe` stores.
- **Exact after a restart**: a request's search draws from a source seeded `mix_seed(seed, battle.decision)`,
  so it does not depend on what was asked before; with the store rebuilt from the replayed requests, a
  Session restarted mid-battle gives its scorer the same batches as one that did not restart
  (`python/tests/test_scorer.py`, `test_restart_gives_the_same_batches`: 4 battles, every batch after the
  restart equal, each with a non-empty history). In a simulation every request of ours is asked, so the
  store is complete by construction (`env/tests/scorer.rs`, `history_and_lines_played_on`: the history has
  min(15, earlier requests) entries in every world of 319 decisions, and for a world whose builds did not
  change, its last entry equals the root it had then, 1,932 times).
- **Not covered**: the store is per player object; two players do not share it. An Illusion disguise is not
  known to the leaves (section 3). The same game played again by the same player gives the same batches
  (`history_store_on_a_rerun_and_both_seats`), and so does a fresh player.

## 8. From Python

```python
from champions_gym.scorer import ScorerPlayer
p = ScorerPlayer("lookahead@worlds=5,blend=0.8,rowsfirst=1", scorer="package.module:attr", scorer_args={...})
cg.play_games(p, "tower", 300)   # play_games' BatchEnv delivers the rows first: rowsfirst=1
Session(player="lookahead", player_args={"scorer": "package.module:attr", "scorer_args": {...}})
```

As the neural player loads its policy: `package.module:attr` is imported; a class or factory is called with
`scorer_args`; an object with `score` is used as it is (then `scorer_args` is refused). `player_args` of a
lookahead name may also hold `builds` and `brings`. The scorer object:

- `scale`: (bottom, top), or a method returning it (required);
- `history`: an int or a method (optional, default 0);
- `memory_per_position` (0.7.1, optional): the bytes one of its calls takes per position of the batch, beyond
  the batch's arrays (its own copies and working memory), for `memory_mb` (section 2.1 step 10); default
  160 KiB;
- `info`: a dict or a method (optional): checked as a policy's (`champions_gym.neural.check_info`: `contract`
  "0.7", `layout_hash`, `shapes` and `vocab` must all agree with this build; a mismatch raises
  `ModelMismatch`);
- `score(batch) -> (values, odds)` or `(values, odds, notes)`, or a dict with `"values"`, `"odds"` and
  optionally `"notes"` and `"ours"`: values [N], odds [N, 14], ours [N, 14] (numpy arrays or nested
  sequences, checked by shape as odds are), `notes` an optional dict put under `notes.search.scorer.notes`
  (with several calls, the last call's). A scorer returning a tuple gives no `ours`.
- the batch also carries `call`, `offset` and the position fields `level` and `parent` (section 3), and
  (0.5) `preview`, a bool: True for a team preview's batch (section 2.2).

Threading: the search runs on the calling thread with the GIL held, one decision at a time per player (a
lock); `score` is called from one thread at a time, once per searched turn of a decision (`call` 1, 2, ...)
and once per team preview (`ScorerPlayer.teampreview`, `preview` True).
`play_games` interleaves many games through one player
(the history store is per battle key). There is no multi-threaded search with a Python scorer.

The batch's arrays are copied once into Python (bytes, then read-only numpy views): about 8 KB per position.

## 9. `notes.search` and the status with a scorer

**Who answered, on every reply.** With a scorer every order reply carries `notes.search`, also where no
search ran, with `answered_by` and `reason`:

| `answered_by` | When | `reason` |
|---|---|---|
| `scorer` | the search answered | null |
| `single` | one legal action: no search | null |
| `fallback` | the search failed and max damage answered | the cause, at most 200 characters: the scorer's error (`"scorer: RuntimeError: ..."`), no State (`from_battle`'s refusal), a panic, every line left out, or the search's action not legal |
| `none` | no legal action | `"no legal action"` |

A reply answered without a search holds only these two fields, e.g. `"search": {"answered_by": "fallback",
"reason": "scorer: RuntimeError: flaky scorer failed on call 3"}`.

**Status.** The Session's `status` answer (LIVE.md section 3) has `player_status` from `ScorerPlayer.status()`:

```
{"name": "lookahead", "scorer": "mypkg.scorer.Net", "info": {"model_id": "...", "model_hash": "...", ...},
 "history": 15, "scale": [-1.0, 1.0], "blend": 0.8, "decisions": 8, "searched": 7, "scorer_calls": 7,
 "scorer_errors": 2, "fallback": 2, "last_error": "scorer: RuntimeError: ..."}
```

`info` is the scorer's own as it gave it (null without one); `decisions` our requests answered, `searched`
those searched, `scorer_errors` failed calls (a panic inside the search counts too; the scorer stays in
place), `fallback` answers by max damage (each failed call or panic, and any other failed search),
`last_error` the cause of the latest fallback answer, as its `reason` gave it. The counts run over the
player's life. 0.5 adds `previews` (team previews asked of the scorer), `preview_errors` (their failed calls)
and `preview_fallback` (team previews the matchup preview answered; 0.6: or section 2.2's pick after a failed
playout call, section 2.3 step 9); `decisions`, `searched`,
`scorer_calls`, `scorer_errors` and `fallback` count turn and replace requests only. `ScorerPlayer.errors`
keeps the causes of the last 100 fallback answers, team previews' included (prefixed "preview: "),
`error_count` counts them all (equal to `fallback` + `preview_fallback`). `KeyboardInterrupt` and `SystemExit` raised in `score` are not
failures: they reach the caller and no count or error records them.

**What `score` returns** is checked by shape: values [N] and odds [N, 14] (a numpy array of another shape,
odds as [14, N] say, is refused as a failure). The scorer's notes are made JSON-safe (numpy numbers and
arrays to plain ones, numbers that are not finite to null); notes that still cannot be written become the
text `"notes not serialisable: ..."` and the decision keeps the scorer's answer. A team preview reply carries
its own preview's notes (0.5, below; none of the battle before); the Session's `seed` reaches the player (each
request's source is `mix_seed(seed, battle.decision)`).

**The search.** `notes.search` keeps all it has (LIVE.md section 3); `matrix` holds the pair values v(i, j)
(null where left out) and `scores` the world's blended scores. Added with a scorer:

```
"worlds": [{"id": "c013-d0-r0", ..., "theirs": [...],
            "odds": [0.61, 0.09, 0.30], "opp_actions": [1, 0, 9], "value": 0.12}, ...],
"answered_by": "scorer", "reason": null,
"scorer": {"value": 0.08, "scale": [-1.0, 1.0], "blend": 0.8, "positions": 250, "history": 28, "between": 40,
           "replaced": 73, "capped": 0, "ended": 6, "obs_ms": 4.31, "scorer_ms": 1.20, "notes": {...}}
```

- per world: `odds`, the reply odds used, lined up one to one with `theirs` (after the mapping and
  renormalising of section 5); `opp_actions`, each choice's action (0..13) in the root's observation;
  `value`, the root's value (null when not finite);
- `scorer.value`: the value of the current position, the worlds' weighted mean of their roots' values;
  `positions`: positions asked, all kinds; `history`: of them history entries; `between`: of them our
  replace requests inside lines; `replaced`: of them leaves
  reached through replacements played on; `capped`: lines left out at the cap; `ended`: lines that ended in
  a finished game (not asked); `obs_ms`: building the positions (the steps, their events, the arrays);
  `scorer_ms`: the call; `scale` and `blend` as used (0.7.2: `innerblend`, the blend below the root, equal
  to `blend` unless given; 0.8, only with `rewardmix` above 0: `rewardmix` and `rewardscale`); `notes`: the
  scorer's own, when it gave some.
- `rewardmix` above 0 (0.8): each action gains **`score_scorer`** and **`score_reward`**, the two parts of
  its `score` on the scorer's scale (`score` = (1 − W) × `score_scorer` + W × `score_reward`; both null
  where `score` is): the same choices the mixed values made (the best of our actions, the worst reply, the
  odds, the worlds' weights) applied to the scorer's values alone and to f(R) alone (a finished game: its
  value in both). Which part decided: compare each part's gap between two actions. Each world gains
  **`scores_scorer`** and **`scores_reward`** beside `scores`, its `matrix` holds the mixed pair values and
  its `value` stays the scorer's. With W = 0 none of these keys is written.
  `ms` (the whole decision) and `steps` (engine steps of the lines) as before.
- the depth (0.4; at depth 1 too): `depth` the depth asked for, `depth_reached` the turns searched (also
  `notes.search.depth`), `calls` the calls made, `level_positions` the positions of each call (summing to
  `positions`; `obs_ms` and `scorer_ms` are summed over the calls, `between`, `replaced`, `capped` and
  `ended` over all levels), `level_expanded` the positions of ours searched one turn further per level (level
  0: the worlds' roots; empty at depth 1), `replies_kept` the replies kept summed over the kept actions of
  every expanded position and of them `guard_added` those the guard added (0.7: and `switches_added` those
  `keepswitches` added; with `keepswitches=1` a worst reply that is a switch is already kept as a switch,
  so it counts under `switches_added`, not `guard_added`: `guard_added` is lower than in runs before 0.7 for
  the same search), `pruned_theirs` the replies left
  out, `pruned_root` the root actions not searched deeper, `pruned_ours` our actions left out below the
  root (0.7: `our_switches_added` our switches `keepourswitches` kept besides; 0.7.2: `root_margin_added` the
  root actions `rootmargin` kept besides the best `rootkeep`), `ours_missing` the positions
  where our odds were missing (the fallback ranked our actions), `threads` (0.7) the threads that built this
  decision's positions (`threads`, at most one per world: 1 with one world), `budget_stopped`, and `kept`, per root action whether it was searched to the depth reached (only those can
  be chosen; all true at depth 1, at depth 2 unless the budget pruned level 2, and when nothing was searched
  deeper);
- `notes.search.budget` (0.5.1, beside `notes.search.scorer`): `ms` the budget (0: none), `predicted_ms` the
  decision's ms predicted before its last call (null when the scorer had never been called before),
  `cut` null, `"pruned_level_2"` or `"dropped_level_N"` (section 2.1 step 7), `scorer_ms_per_position` and
  `scorer_ms_per_call` the scorer's rates as predicted after the decision, `first_over` the first call was
  predicted not to fit; 0.7.1: `cut_reason` null, "time" or "memory" (what made the cut or left worlds out),
  `memory_mb` the bound (0: none), `memory_estimated_mb` the search's estimated peak in MiB, `worlds_left_out`
  the worlds the bound left out of the first call (the lowest weight first), `memory_over` the first call's one
  world left was still estimated past the bound (section 2.1 step 10);
- `notes.search.cache` (0.7, beside `budget`): `on` (`cache`), `positions_unique` the positions asked (=
  `scorer.positions`), `hits` the positions the transposition cache found again in a world and call and
  did not ask again, `positions_total` their sum (section 2.1 step 9; the lines inside a shared subtree are
  not counted again);
- per world from depth 2: `kept`, per action the replies its score was taken over (indices into `theirs`;
  null where the action was not searched deeper). `matrix` then holds the backed-up pair values (depth-1
  values for pairs not searched deeper) and `scores` each action's score as used.

Counts (`ScorerPlayer.counts()`, `Player::fired`): 0.4 appends `scorer_levels` (depth reached, summed over
decisions), `scorer_expanded`, `scorer_guard`, `scorer_ours_missing` and `scorer_budget` (decisions the budget
changed: level 2 pruned or a level dropped); `scorer_calls` counts every call of the turn search, so it equals `scorer_decisions` only at
depth 1. 0.5 appends the team preview's own: `scorer_previews` (previews asked, one call each),
`scorer_preview_positions`, `scorer_preview_obs_us` and `scorer_preview_us` (building, in the scorer),
`scorer_preview_errors` and `scorer_preview_budget` (previews `previewms` cut short), and the rule count
`preview_fallback`; none of them enters the turn counts above. 0.6 appends the preview by playouts' own:
`scorer_playout_previews` (previews that played out), `scorer_playouts` (playouts started),
`scorer_playout_calls`, `scorer_playout_positions`, `scorer_playout_obs_us` and `scorer_playout_us` (building,
in the scorer), `scorer_playout_capped`, `scorer_playout_cut`, `scorer_playout_budget` (previews the limit
stopped) and `scorer_playout_ours_missing`; a failed playout call counts in `scorer_preview_errors` and
`preview_fallback` (section 2.3 step 9). 0.7 appends `scorer_playout_replace_fixed` (CG 0.9.0.dev11: the
playouts' `replace_fixed` summed, section 2.3 step 2) and `scorer_cache_hits` (the turn search's
`cache.hits` summed). 0.7.1 appends `scorer_memory` (decisions the memory bound cut, section 2.1 step 10).

**The team preview's notes (0.5).** With a scorer the picks reply carries `notes.search` too:

```
"search": {"preview": true, "ms": 70.21, "world_count": 60, "chosen": 0, "picks": [2, 0, 4],
  "options": [{"picks": [2, 0, 4], "mons": ["garchomp", "rotomwash", "kingambit"],
               "score": 0.12, "mean": 0.15, "worst": -0.02}, ...],
  "worlds": [{"id": "c013-d0-r0-l1", "weight": 0.0167, "used": true, "lead": "pelipper",
              "three": [{"mon": "pelipper", "shown": false, "item": "damprock", ...}, ...]}, ...],
  "matrix": [[0.11, 0.09, ...], ...],
  "answered_by": "scorer", "reason": null,
  "scorer": {"positions": 3600, "worlds_used": 60, "worlds_available": 60, "left_out": 0,
             "budget_stopped": false, "previewms": 5000, "obs_ms": 65.8, "scorer_ms": 1.4,
             "blend": 0.8, "scale": [-1.0, 1.0], "notes": {...}}}
```

`options` in the order of section 2.2 (the first is the matchup preview's pick), each with its picks (our
team indices, lead first), species, score, and the weighted mean and worst of its values; `chosen` the index
of the option sent and `picks` the picks sent; `worlds` every world available, heaviest first, with `used`
(the first `worlds_used` were asked), `lead` and `three` (members as at turns, the lead first); `matrix[o][w]`
the value of option o against used world w (null where not built or not finite); `world_count` the worlds
used; `scorer.positions` the positions asked, `left_out` pairings that could not be built, `obs_ms` building,
`scorer_ms` the call, `ms` the whole preview. With `theirlead` on (the default), `theirlead`: null when it
removed nothing, else `{"leads": [the listed species among their six], "removed": N}`; with `previewmega` on
(the default), `previewmega`: null when it removed nothing, else the number of entries removed (section 2.2
step 2; CG 0.9.0.dev14, 7 Dec 2026). A preview answered by the matchup preview after a failure
carries `answered_by` "fallback" and `reason` only (section 2.2 step 7). Without a scorer, or with
`previewscorer=0`, a preview reply carries no `notes.search`.

**Preview by playouts (0.6).** With `previewplayouts=1` the picks reply's `notes.search` is section 2.2's,
`chosen` and `picks` being the answer, with a `playouts` block (section 2.3):

```
"playouts": {"policy": "best", "previewturns": 40, "previewms": 25000,
  "rounds": [{"options": 36, "worlds_per_option": 12, "playouts": 432, "positions": 9800, "calls": 52,
              "ms": 2950.1, "predicted_ms": 3120.4, "stopped": false}, ...],
  "options": [{"playouts": 24, "results": 24, "mean": 0.25, "worst": -1.0, "score": 0.0}, ...],
  "left": [7, 21], "playouts": 2400, "ended": 2310, "turn_cap_hits": 40, "cut": 50, "failed": 0,
  "positions": 61000, "calls": 290, "ours_missing": 0, "obs_ms": 3100.2, "scorer_ms": 17000.5,
  "budget_stopped": false, "stop": "final_round",
  "turn_one_chosen": 3, "chosen": 21, "chosen_by": "playouts", "reason": null,
  "trace": {"playout": {"option": 0, "world": 5, "end": "ended", "result": 1.0, "turns": 17},
            "decisions": [{"call": 2, "index": 0, "turn": 1, "ours": 4, "theirs": 1,
                           "their_entries": [0, 1, 8, 9]}, ...]}}
```

`rounds` in order: the options in it, the world draws per option, its playouts, positions and calls, its ms,
its predicted ms (null without a limit) and whether the limit stopped it; `options` per option of
`notes.search.options`: its playouts started, those with a result, and its mean, worst world and score
(null without a result); `left` the options left (the last round's); the playouts started and how they
ended (`ended` the game finished, `turn_cap_hits` cut at `previewturns`, `cut` by the limit, `failed` no
result), `replace_fixed` (0.7, CG 0.9.0.dev11) the replace requests where the engine's first replacement stood in
for ours (step 2); `positions` and `calls` of the playouts (section 2.2's are in `scorer`); `ours_missing` our
decisions the built-in fallback chose; `obs_ms` building (steps, choices, arrays) and `scorer_ms` in the
scorer; `budget_stopped`; `stop` why the rounds ended: "final_round", "budget" (a round stopped or not
started), "no_result", "one_option", "no_world", "scorer_error"; `turn_one_chosen` section 2.2's choice,
`chosen` the answer, `chosen_by` "playouts" or "turn_one" with `reason` ("tie", "no result", or the
failure); `trace` the first playout of round 1 decision by decision (the call and position index of each,
the turn, our action and their choice as actions of our observation, −1 where that side had no choice, with
their choices' actions), and how it ended. Its `answered_by` is "scorer", or "fallback" after a failed
playout call (section 2.3 step 9).

**The odds each world gave to the action the opponent then took** are logged, not used, and need no state
in the player: the next reply's Battle shows what they did in that turn (the training labels' rule, section
5, applied to the events of the turn); its action in `opp_actions` of the earlier reply's world with the same
id gives the index into that world's `odds`. A world whose id changed in between (a redraw) is matched on its
stable part `c<three>-d<draw>` when the change came from the reveal of that very turn.

## 10. Cost (measured 4 Dec 2026, one thread)

`bench/src/scorer_cost.rs`, 500 games of `lookahead` against tower (seed 1, rig pool), 4,062 searched
decisions of ours, one thread. Two runs of it: in the morning (0.1, before history and play-on) and in the
afternoon on a busier machine (the plain engine step took 9.5 µs there against 5.0 µs in the morning, so
the afternoon's times are about 1.9 times slower; compare times within one run).

Counts per decision (they do not depend on the machine):

| Per decision | mean | median | p90 | p99 | max |
|---|---|---|---|---|---|
| our actions A | 5.2 | 5 | 9 | 10 | 10 |
| their choices B per world (`unseen=0`) | 3.9 | 4 | 8 | 8 | 9 |
| their choices B per world (`unseen=1`) | 4.9 | 5 | 8 | 10 | 10 |
| worlds W | 6.5 | 5 | 10 | 10 | 10 |
| positions, one step per pair (0.1) | 157.5 | 105 | 370 | 770 | 810 |
| positions, replacements played on, history 0 | 181.8 | 105 | 424 | 948 | 1361 |
| of them through replacements | 69.4 | 27 | 206 | 498 | 1040 |
| positions, replacements played on, history 15 | 205.9 | 142 | 434 | 948 | 1361 |
| of them history | 24.1 | 20 | 50 | 75 | 150 |

No line reached the cap of 4 replacement steps.

Time per position (morning): 11.4 µs for a step with its events and the next request (the plain engine step
5.0 µs), 6.7 µs for the arrays (1.8 µs without the damage estimates), 4.4 µs for a root's view.

Time per decision building the positions, ms (the lines' steps, their events and the arrays):

| | mean | median | p90 | p99 | max |
|---|---|---|---|---|---|
| morning, one step per pair (0.1) | 2.77 | 1.72 | 6.51 | 15.27 | 25.91 |
| afternoon, played on, history 0 | 8.05 | 4.63 | 19.51 | 46.93 | 71.84 |
| afternoon, played on, history 15 | 8.52 | 5.32 | 20.09 | 43.11 | 70.48 |

History 15 adds 24.1 positions and 0.47 ms per decision on the mean (0.69 ms on the median) in the
afternoon's run, about 0.25 ms at the morning's speed (0.1 estimated 1.7 ms for 10 worlds x 15 entries: most
decisions have fewer worlds or fewer earlier requests). Playing the replacements on is the larger cost.
The scorer's own time comes on top; through Python see `bench/results/2026-12-04-lookahead-scorer.md`.

**Deeper (0.4)**, `bench/src/scorer_depth.rs` with the material scorer (a toy: cost, not strength), the
shipped pool, default options, `budget_ms=0`, one thread (`bench/results/2026-12-04-scorer-depth.md`):

| Per decision, mean (median) | depth 1 | depth 2 | depth 3 | depth 4 |
|---|---|---|---|---|
| positions, call 1 / 2 / 3 / 4 | 200 (145) | 200 / 6,315 (3,312) | 200 / 453 / 3,148 (1,796) | 206 / 453 / 3,198 / 21,709 (11,616) |
| calls | 1 | 2 | 3 | 4 |
| engine steps | 213 | 7,171 | 17,157 | 128,092 |
| ms building positions | 5.4 (3.5) | 302 (129) | 253 (138) | 1,822 (849) |
| p90 / max ms total | 13 / 40 | 797 / 4,449 | 719 / 1,341 | 5,876 / 13,049 |

Depth 2 is unpruned and so dearer than depth 3; from depth 3 each level costs about 7 to 8 times the one
before. With `budget_ms=200` the slowest of 1,200 decisions took 228 ms.

**Team preview (0.5)**, `bench/src/preview_cost.rs` with the material scorer on 300 previews of the shipped
pool, one thread (`bench/results/2026-12-04-preview.md`): 60 options × 60 worlds = 3,600 positions, 65.8 ms
building them (median 65.8, max 77; about 18 µs a position: the turn-1 Battle and the arrays), 1.4 ms in the
Rust material scorer; `onemega=1` 1,933 positions and 34 ms on the mean. The matchup preview takes 0.02 ms.

The budget kept (0.5.1, `bench/results/2026-12-04-budget.md`): with a scorer as slow as a CPU network
(5 ms per call, 0.5 ms per position) and pcsa's options, the slowest decision at depth 2, 3 and 4 took
5,602, 6,088 and 6,171 ms with `budget_ms=7000`, and 1,488, 1,763 and 1,785 ms with 2000; depth 2 pruned
its level 2 in 19 of 60 and 72 of 100 decisions instead of overrunning.

**Team preview by playouts (0.6)**, `bench/src/preview_playouts.rs` with the material scorer plus 0.1 ms per
position spent in the scorer (pcsa's network on the CPU), `previewdraws=3`, 3 previews each, one thread
(`bench/results/2026-12-05-preview-playouts.md`; a cost check: Material's odds are flat and it gives no
`ours`, so its playouts are near-random and short, about 11 positions each). The slowest preview took 4,505
ms with `previewms=5000` and 22,547 ms with 25000. With Material's uniform odds of our actions added (closer to
a network's building, about 30 to 45 µs a position), on the mean: 36 options, 5000: 2,515 playouts in six
rounds (one preview's: 36x4 18x21 9x49 5x99 3x184 2x347), 617 each for the last two; 25000: 13,308 playouts, round 1 25 worlds per option, the
last two about 3,260 each; 60 options, 25000: 13,760 playouts. Without our odds the built-in fallback's steps
cost about 170 to 220 µs a position and halve the playouts.

**0.7 (5 Dec 2026, `bench/results/2026-12-05-search-speed.md`, pcsa's options with 24 worlds, Material made
0.1 ms per position slower, configurations interleaved decision by decision).** Building on 4 threads takes
a quarter to a third of one thread's time (depth 3: 2,095 to 566 ms a decision). The transposition cache
(opt-in) finds 7 to 11% of the positions again (depth 2 7.3%, depth 3 7.3%, depth 4 11.2%), 8 to 19% fewer
positions asked, its own cost about even with the building it saves. `keepswitches=1` asks about 2.8 times
the positions at depth 3 (19,707 to 55,552) and 3.3 times at depth 4; with a 9000 ms budget depth 3 then
reaches 2.5 turns on average (level 3 dropped in 5 of 10 decisions), against 3 with `keepswitches=0`.

## 11. Versions, confirmations, open questions

| Item | Value |
|---|---|
| Contract | 0.8, 7 Dec 2026, draft (CG 0.9.0.dev15): `rewardmix` and `rewardscale` (the built-in reward of a line mixed into its leaf's value, section 2.1 step 6; default 0.1), `score_scorer`/`score_reward`, `scores_scorer`/`scores_reward`, `rewardmix`/`rewardscale` in `notes.search` (section 9). 0.7.2, 6 Dec 2026 (CG 0.9.0.dev13): `innerblend` (the blend below the root, section 2.1 step 6), `rootmargin` and `rootmax` (near ties at the root searched deeper, step 5), `innerblend` and `root_margin_added` in `notes.search.scorer`. 0.7.1, 5 Dec 2026 (CG 0.9.0.dev12): the memory bound (`memory_mb`, `CG_LOOKAHEAD_MEMORY_MB`, section 2.1 step 10; `cut_reason`, `memory_mb`, `memory_estimated_mb`, `worlds_left_out`, `memory_over` in `notes.search.budget`, the count `scorer_memory`, the scorer's `memory_per_position`), `keepswitches` default 0 again. 0.7 (same day): the worlds' positions built in parallel (`threads`), the transposition cache (`cache`), every opposing switch kept at a pruned position (`keepswitches`, default 1) and `keepourswitches` (section 2.1 steps 5, 8, 9); with CG 0.9.0.dev11 also Item Clause without exception and the evidence facts `sitrus_berry` and `focus_sash` in the worlds (section 7), and a refused replacement in a playout played by the engine's first (section 2.3 step 2, `replace_fixed`, `scorer_playout_replace_fixed`). 0.6 (same day): team preview by playouts (section 2.3), `previewplayouts` and `previewturns`. 0.5.3 (same day): worlds follow the table's counts, `table` and `item_shares` in the notes, `recent` and `since`. 0.5.2 (4 Dec): `previewdraws` at team preview. 0.5.1 (same day): the budget predicts the scorer's time, depth 2 prunes before it drops, `notes.search.budget`. 0.5 (same day): team preview with the scorer (section 2.2), the batch field `preview`. 0.4 (same day): depth 2 to 4, one call per level, pruning, our odds, the time budget. 0.3 (same day): between positions, `answered_by`, the player's status. 0.2 (same day): history sent by CG, replacements played on. 0.1 (same day): history kept by the scorer, leaves at replace requests |
| Observation | `contracts/MODEL.md` 0.7 |
| Live replies | `contracts/LIVE.md` 0.10 (`notes.search`) |

What a scorer may rely on: the roots' `opp_prior` is MODEL.md section 6 with the world's sets (returning the
network's opponent probabilities at roots, exactly 0 where the prior is 0, and zeros elsewhere is fine); a
scale of (−1, 1) with values clamped into it; the batch's fields by attribute or key as above; `score` from
one thread at a time; `info` checked as a policy's; `kind` 3 leaves where we have no choice.

Known gaps and open questions:

1. **Replace roots in the live order.** At a replace request asked before the rows of its turn, the root (and
   later its history entry) is the Battle without those rows, as the environment gave it. The search's State
   is built from that Battle too, and the leaves played on from it never receive the unread rows: they hold
   the replacement's and the next turn's rows only. Turn roots are exact in both orders (test (b)).
2. **`screen_messages`.** In a live Session the Player's Battle at a replacement can be the provisional copy
   with the screen messages applied. The root's arrays are built from the Battle the player is given (the
   provisional copy then); building them from the Battle without the messages while stepping from the
   provisional one needs both Battles in the player and is not built.
3. `rowsfirst` must match the environment for the between positions to be exact (the player cannot tell
   the order from a turn request's Battle). A live Session and `players_run` use the live order (the
   default); a Python `BatchEnv` defaults to `replace_before_rows=False`, which needs `rowsfirst=1`, and
   `play_games` plays on such a `BatchEnv` (rows first), so it needs `rowsfirst=1` too.
4. Between positions add about a fifth to the positions (40 per decision on 319 decisions of the history
   test, against 244 leaves); not timed separately.
5. `unseen`: its default stays 0 with a scorer (the opponent switches in the search only to members that
   have entered unless nothing else is left); `unseen=1` is honoured (sections 2 and 5).
6. Deeper levels keep the root's set of opposing members that have entered (`unseen=0`): a member that
   enters inside a line is not yet a switch target there, as in the built-in search.
7. The pruning's guard and fallback ranking use the built-in position, not the scorer: cheap and independent
   of the network, but blind to what the built-in reward misses.
8. Cost grows about 7 to 8 times per level from depth 3 (section 10): with a real network depth 4 is for
   budgets of seconds; the budget predicts each call from the scorer's earlier ones and is checked between
   positions and calls, not inside the scorer's call.
   Depth 5 (about 8 times depth 4 again, some 250,000 positions in its last call with the default worlds)
   is refused.
9. The transposition cache (0.7, opt-in) is per world and per call: a position is never shared across worlds
   (other builds), across levels (a later turn is another position), or across parents and `between`
   chains (a scorer's window would differ), and a position searched further is shared
   only with the same draw seed, so the same State reached by two of their choices is asked once at the last
   level but, at a level searched further, asked and searched once per seed. Its batch fields are the first line's (section 2.1 step 9).
