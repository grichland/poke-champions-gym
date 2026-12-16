# Changelog

What changed in each version of champions-gym, newest first. `champions_gym.__version__` tells builds apart.

## Unreleased

- **Doubles observations, values changed**: a foe's priority move aimed at the partner of a Pokemon with Armor
  Tail, Queenly Majesty or Dazzling now counts as no damage, as the engine plays it (before: only one aimed at
  the holder did). Open and closed observation, both seats: `damage` and `damage_max` of the actions, the
  switch columns' damage, and `best_hit` of the positions. A Mold Breaker's move still counts. Columns, shapes
  and spec hashes are unchanged; networks trained on 0.9.0.dev21 or earlier (`league-d96-00650` among them)
  saw the old values. Reported by pcda from a live battle.

## 0.9.0.dev21

- **Pool: 1,885 teams** (pcsa's builds sweep of 11-14 Dec, pcsa 0388857, 368 battles): 990 `pcsa-ladder` teams
  (335 new), 869 plain, 26 `opgg`. Defaults and weights unchanged (live 5, op.gg 3, plain 1).
  - The `pcsa-ladder` teams are pcsa's O-format export of 14 Dec. Of the 655 shipped before, 12 have updated
    builds, a later `date` and more battles; each keeps its `added`. The 335 new ones have `added` 2026-12-14.
  - Battle ids are neutral tags (new ones b0684 to b1051); outcome, our team and rating are null. Per-battle
    records: `data/pool-sources/pcsa-ladder-2026-12-11.md` (now the whole day), `-12.md`, `-13.md`, `-14.md`.
  - `check_export.py`: 451 teams of 11-14 Dec, all accepted. The pool: 1,885 accepted; three new teams with a
    coherence warning, all the same Scolipede build (Adamant, 32 Attack, no physical move).

## 0.9.0.dev20

- **Pool: 1,550 teams** (pcsa's builds sweep of 9-11 Dec, pcsa 5ccd7b2): 655 `pcsa-ladder` teams (165 new),
  869 plain, 26 `opgg`. Defaults and weights unchanged (live 5, op.gg 3, plain 1).
  - The `pcsa-ladder` teams are pcsa's O-format export of 11 Dec, its records reviewed by deduction (each
    brought Pokemon's last searched decision replayed through `lookahead@depth=1,worlds=64`, builds kept by
    world weight). Of the 490 shipped before, 484 keep the same members' builds; 6 have updated builds and 5
    a later `date`; each keeps its `added`. The 165 new ones have `added` 2026-12-11.
  - Battle ids, outcomes, our team and ratings are neutral tags or null, as in 0.9.0.dev19: battles b0505 to
    b0683 are new. Per-battle records: `data/pool-sources/pcsa-ladder-2026-12-09.md` (now the whole day),
    `-10.md`, `-11.md`.
  - `check_export.py`: 216 teams of 9-11 Dec, all accepted. The pool: 1,550 accepted; one new team with a
    coherence warning (a Scolipede build with Swords Dance and Baton Pass, Adamant with 32 Attack points).

## 0.9.0.dev19

- **Doubles**: a doubles simulator with per-seat and per-position observations, a shipped pool of 2,500 open
  team sheets (`data/teams_doubles.json`), a reader that turns Showdown doubles logs into simulator games and
  row files, guessed versions of the opposing team, a table player and a live session
  (`contracts/LIVE-DOUBLES.md`, `docs/doubles-interface.md`).
- **Singles**: 0.9.0.dev18 and its fixes; pool, options and contract versions unchanged.
- **Build**: `tools/build/env.sh` has no machine default any more: set `LLVM_MINGW`, or write it into the
  ignored file `tools/build/local.env`. The laptop scripts read `LAPTOP_ROOT` and `LAPTOP_UI_USER`; the bench
  scripts that load a pcsa model read `PCSA_ROOT`.
- **Records**: local paths, battle and run names in recorded results and data files are neutral tags.

## 0.9.0.dev18

- **Belief fixes**: Liquid Voice verdicts, item facts never dropped, generated spreads for bulky fills,
  speed ties, form fallback.
  - `checks`: when no build passes every fact, the fewest facts that leave one are dropped. The item-effect
    facts (`leftovers`, `life_orb`, `rocky_helmet`, `sitrus_berry`, `focus_sash`) are never dropped: the
    item is replaced instead. Before, facts were dropped in bit order until a build passed, item-effect ones
    too.
  - `speed`: a build that explains a fact only by a speed tie has its share of the draws halved per such fact.
    When every build has three or more ties all won (or all lost), the ties count as a contradiction.
  - `damage`: an attacker's ability that acts on some hits only now gives no verdict only where it acts
    (Liquid Voice on a sound move not already Water, Steely Spirit, Fire Mane, Electromorphosis, Wind Power,
    Piercing Drill, Merciless). Sniper, Battery, Power Spot, Plus and Minus never block a verdict.
  - `worlds`: a form the table has no builds of (such as Vivillon-Pokeball) takes its base species' builds when
    its stats, types and abilities are the same.
- **Pivot observation fixes**: the decision block at pivot replacements (a reflected Parting Shot, a
  confusion self-hit).
- Singles only; no doubles in this build.

## 0.9.0.dev17

- **Pool: 1,385 teams** (pcsa's builds sweep of 7-9 Dec; README "Dated teams"): 490 `pcsa-ladder` teams (138
  new, 4 updated), 869 plain (five teams with incoherent sets dropped), 26 `opgg`. Defaults and weights as in
  0.9.0.dev15 (live 5, op.gg 3, plain 1).
  - The `pcsa-ladder` teams are pcsa's O-format export of 9 Dec. Of the 352 shipped before, 348 are unchanged
    and 4 have updated builds; each keeps its `added`. The 138 new ones have `added` 2026-12-09. Per-battle
    records: `data/pool-sources/pcsa-ladder-2026-12-07.md` (replacing the one that stopped early), `-08.md`,
    `-09.md`.
  - The five plain teams dropped: two with a Chesnaught running Belly Drum and Focus Punch with no Attack
    points, one with a Hardy Sharpedo with 11 points in every stat, two with a Calm Archaludon with three
    special attacks and no Special Attack points.
- **Fairy Aura in the damage estimate**: the estimate behind the worlds, the observation's damage features and
  the built-in players now applies Fairy Aura (and Dark Aura) on either active Pokemon, x5448/4096 on a Fairy
  (Dark) move, x3072/4096 with Aura Break, as the engine does. Before, Mega Floette's Moonblast was estimated
  without it.
- No change to options or contract versions.

## 0.9.0.dev16

No change to defaults, options, the pool or contract versions; the Battle view only (fix of 7 Dec 2026).

- **Emergency Exit / Wimp Out take the holder out.** An `emergencyexit` or `wimpout` Ability row for an active
  Pokémon now does what Eject Button's Used row does: the holder is out (`b.active(side)` is None), the departure
  is a forced exit, counted once. Against a pivot move (U-turn, Volt Switch, Flip Turn, Parting Shot...) both
  sides switch, as in Showdown's Champions rules and CG's engine, so at our pivot replace `opp_yet_to_act`
  (G10-2.1) is 0 when their Golisopod's action was cancelled (it was 1), and the mirror case is ForcedExit with
  0. A holder that faints after its row (Destiny Bond, recoil) counts as fainted, not departed.
- **Facts across a forced exit and a pivot:** when one side's forced exit (Emergency Exit, Wimp Out, Eject
  Button) and the other side's pivot both switch in one turn, the two switch-ins are one batch, as in the engine,
  so an unshown Intimidate or Frisk is ruled out against the replacement again (lost before, never wrong).
- Wording: contracts/LIVE.md rule 16, contracts/MODEL.md G10-2.1 (no version change).
- Search digests move only with `rowsfirst=1` (live play sends the replace request before the turn's rows).

## 0.9.0.dev15

`lookahead@rewardmix` (pcsa's request Q, contracts/SCORER.md 0.8 section 2.1 step 6), default 0.1 (the owner, 7 Dec 2026: 10% of the score): with a
scorer, each line end's value v becomes **(1 − W) × v + W × f(R)** once the scorer has answered, R the built-in
reward of the line from the decision's root as the search without a scorer sums it (each turn's change of
`position`, `counted` with `discount`, replacements played on inside a turn part of it, less the leaf's
`one_hit` with `onehit`; `share` as given; at a replace root the replacement and the next turn both count as the
first turn) and **f(R) = mid + half × tanh(R / `rewardscale`)** on the scorer's scale (`rewardscale` default 11,
one full Pokémon: on pcsa's −1..1 a 50% hit on a full Pokémon gives −0.24, a knockout from full −0.76, two
knockouts −0.96, pcsa's replay range −10..+1.4 maps to −0.72..+0.13). Bounded, so no line that goes on falls
below a lost game or above a won one. The mix is made once at each line end; everything above it is unchanged
code on the mixed values: `blend`, `innerblend`, the worst term, the best of our actions, the backup, the
depth-1 scores that rank `rootkeep`/`rootmargin` (so from depth 3 other root actions can be searched) and the
worlds' mean. A position searched further takes its children's backed-up mix (whose rewards hold the whole
line), not its own. Finished games keep their end values; no engine step, position or memory is added and the
guard and the fallback ranking are unchanged; a world's `value` stays the scorer's. **`rewardmix=0` is
0.9.0.dev14 bit for bit** (every pinned digest of 0.9.0.dev14 passes with it). W = 1 is the built-in reward alone on
the scorer's tree (its odds, blends, play-on through faints, `samples` 1), not the search without a scorer, and
the reward alone is known to err (pcsa's Emboar case, Recover as played). On pcsa's Emboar case (depth 4,
Garchomp −1.76 against Shadow Ball −7.63, f −0.16 against −0.60) the reward decides from W of about 0.05 to
0.09; the Recover case needs W of 0.56 or more to flip. Suggested to replay: **W 0.1 to 0.3**, e.g.
`lookahead@...,rewardmix=0.2`.

With W above 0 the notes carry both parts (contracts/LIVE.md section 3): each action `score_scorer` and
`score_reward` (its `score` = (1 − W) × the first + W × the second, both on the scorer's scale: the same
choices applied to the scorer's values alone and to f(R) alone; compare each part's gap between two actions to
see which decided), each world `scores_scorer` and `scores_reward`, and `notes.search.scorer` `rewardmix` and
`rewardscale`; with W = 0 none of these keys. Cautions: R leans negative (losses in full, discounted gains, a
one hit at every line end), so a line that ends earlier can look better than a deeper sibling; with one draw
(`samples` 1) R is noisy and the worst term can catch an unlucky draw (`samples` 2 or more, or `blend` near
0.8); `one_hit` is pessimistic and ignores the foe's pending Mega (`onehit=0`, `discount=1` are knobs); `score`
is no longer a win estimate. Cost: per leaf one `position` and one `one_hit` (about 1 to 3 µs). Tests:
`env/tests/scorer_rewardmix.rs` and `rewardmix_equals_a_brute_force_recursion` in `env/tests/scorer_depth.rs`.

The shipped pool (7 Dec 2026), 1,252 teams: 874 plain, 352 `pcsa-ladder` (4-7 Dec), 26 `opgg` (2-7 Dec).

- **`pcsa-ladder` teams in O format.** They are now pcsa's O-format export (`seen_teams_o.json` at pcsa
  429b61b): 352 teams from all 360 battles of 4-7 Dec (the 153 shipped before and 207 newer; the same six met
  again is one team), each member's build alternatives with shares and `confirmed` parts, and each battle's
  `brings` (351 teams; one battle ended before any member past preview was seen). `check_export.py`: all
  accepted, one coherence warning. Reviewers also read the on-screen messages of final and skipped turns.
- **`added`.** Every dated team carries `added`, the day it joined CG's pool: for a ladder team the earliest of
  its battles' (2026-12-05 or -06 for the 153 shipped before, from git history; 2026-12-07 for the rest).
- **Live sightings first** (live 5, op.gg 3, the plain pool 1): `seenweight`'s default is 5 (was 1), so in
  lookahead's table each brought member's builds count 5 times their shares per battle on top of the team's
  own count. A team's `weight` is now its own count in the table too (a weight-3 team's sets count 3 times;
  weight 0: its sightings only). pcsa drops `builds=` with this version, so this table is live play's.
- **26 `opgg` teams**, `added` 2026-12-07, `"weight": 3`: every op.gg "replica team"
  (https://op.gg/pokemon-champions/replica-teams, singles) posted from 2 Dec (Reg M-D) to 7 Dec 2026 with
  complete sets (5 posted with sets missing moves or stat points were left out). `date` is the day posted,
  `id` `opgg-` and op.gg's team code. A Mega form posted as such is its base species holding its stone with the
  ability the pool gives that species most often (op.gg writes the Mega's); op.gg's `scolipedite` and
  `staraptorite` are Scolipite and Staraptite; gender M where the species may be either (op.gg has none).
  Scraper and converter: `data/pool-sources/opgg-2026-12-07.md`.

## 0.9.0.dev14

`lookahead@theirmega` (pcsa's request P), on by default at 0.3: the opponent's worlds, at team preview with a
scorer and in the turn search, whose three does not hold exactly one Mega Stone holder (a member that Mega
Evolved, or whose item shown, else whose drawn build, is a Mega Stone of its species, as `onemega` tests ours)
weigh 0.3 times as much, the worlds' weights renormalised to their sum; `theirmega=1` is 0.9.0.dev13's worlds bit
for bit (at team preview with `previewmega=0,theirlead=none` too, since 7 Dec 2026), `theirmega=0` leaves those
worlds out. A weight, not a mask: of pcsa's 121 Reg M-D battles with all
three of theirs seen, their three held one holder in 80%, none in 15%, two in 5%. 0.3 was fitted on those battles
(7 Dec 2026; best log-likelihood of the real three at 0.45, flat from 0.30 to 0.65, 0.26 with the holders known;
the option's row below). The notes' worlds gain `holders` and `theirmega`, the rule counts `theirmega`
(contracts/LIVE.md). What changes with the default is the weight of some worlds, so the scorer tests' digests are
re-pinned; with `theirmega=1` each gives 0.9.0.dev13's value (with `previewmega=0,theirlead=none` too where it
covers a team preview, since 7 Dec 2026). `worlds=1` is unchanged.

Two team preview rules from the owner (7 Dec 2026), for their side at team preview with a scorer only (once
the battle starts their lead is seen, so the turn search is unchanged). `lookahead@theirlead` ("if we see
Grimmsnarl or Ninetales we assume that they lead"): by default `grimmsnarl+ninetales+ninetalesalola`; when one
of those is among their six, their worlds keep only the (world, lead) entries it leads (with several, any of
them). Then `lookahead@previewmega` ("only consider opponent teams at team preview that have at least one
Mega"), on by default: the entries whose three holds no Mega Stone holder (counted as `theirmega` counts
them) are left out; threes with two holders stay, `theirmega` weighting them down. Either rule changes nothing
where it would leave no world, or only worlds of weight 0; the weights kept are not renormalised (the weighted mean divides by their sum)
and the worst term sees only the worlds kept. The preview notes gain `theirlead` and `previewmega` (what each
removed, null when nothing), the rule counts `theirlead` and `previewmega`. `theirlead=none,previewmega=0` is
the preview as before bit for bit (the playouts' preview digest of before comes back with them).

## 0.9.0.dev13

Weighted teams, build alternatives and brings (pcsa's request O), `lookahead@seenweight`, two options of the
deeper search with a scorer (`innerblend`, `rootmargin`/`rootmax`: off by default, SCORER.md 0.7.2), evidence
the live worlds lacked (one-sided turn order, a Choice Scarf fallback with the freed points, damage facts: on by
default), and the shipped pool updated to pcsa's latest exports with 42 broken sets repaired:

- **Weighted teams, build alternatives and brings** (pcsa's request O, as agreed 5 Dec, with the owner's
  correction that lookahead's table counts the live sightings): a team object may carry a draw `weight` (>= 0,
  default 1), members with build alternatives `{"species", "builds": [{...set..., "share"}], "confirmed"}` and
  the battles it was seen in, `brings` (format and rules: "Weighted teams, build alternatives and brings" in README.md).
  Every reader that draws teams (`BatchEnv`, `DoublesEnv`, `play_games`, `neural.evaluate`) draws by the file's
  weights after `recent`/`since` (an explicit `team_weights` replaces them; weight 0 is kept, never drawn; a zero
  total is refused) and draws one build per member per game jointly, over the combinations with six distinct
  items, weighted by the product of the shares, from the episode seed (the same for any thread count).
  `team_builds()` (int8 [games, 2, 6], -1 a plain set), `team_ids_str()` and `ended_teams()` report what was
  drawn; `play_games`' `GameRecord`s and `neural.evaluate(record=True)`'s `teams` (and its log lines) carry the
  same. A new picker, `picker="observed"` (or `"observed:NAME"` with a built-in player as the fallback), brings a
  team as the real player did (a battle's null lead asks the fallback). A built-in preview picker now reads the
  pool with its dates (as built-in players reading the pool already did), so a `lookahead@recent=`/`since=`
  picker on a dated pool builds the table those options keep, where before it ignored the dates.
  `check_teams(details=True)`, `team_problems`, `tools/data/check_team.py` and `tools/pools/check_export.py`
  check every alternative (legality, completeness, coherence warnings), its species, the `confirmed` parts
  against every build (an error) and Item Clause over the combinations. A file without the new fields reads,
  draws and plays exactly as before: on the same file the golden digests of `test_teams_builtin.py` and the
  scorer digests are unchanged by it, and equal weights or one build per member draw the same stream as plain
  teams (`env/tests/request_o.rs`). Tested on pcsa's export of 5 Dec (151 ladder teams, 150 with brings:
  `env/tests/data/seen_teams_o.json`).
- **`lookahead@seenweight=W`** (default 5 since 0.9.0.dev15, 1 before): the table drawn from the pool in use (or the shipped pool) counts
  each `pcsa-ladder` team once as before and, per battle in its `brings`, W times each brought member's build
  shares on top; notes `table` gains `seenweight` and `seen` (LIVE.md 0.10, section 3). With `builds=` the file
  is the table and `seenweight` is ignored (null in the notes). The shipped pool's ladder teams carry no
  `brings` yet (pcsa 61dc7f7's exports are not in O's format), so `seenweight` changes nothing there until
  pcsa's O-format teams join it.
- Two options of the deeper search with a scorer, both off by default (the search of 0.9.0.dev12 bit for bit:
  every pinned digest holds; SCORER.md 0.7.2):
  - **`innerblend`** (default `blend`): the blend of the values backed up below the root. With `blend=0.5` the
    worst-case term is applied again at every turn searched, so at depth 3 a rare reply two turns ahead pulls a
    line down twice: in pcsa's run 20261205-174747, battle 3, turn 4 (Skarmory at +2 Def), switching to Golisopod
    scored 0.342 against Gholdengo's 0.314 although the network preferred Gholdengo at depths 1 and 2 and the mean
    favoured it at depth 3. The root keeps `blend` (its replies, its own replacements, the one-turn scores that
    rank `rootkeep`); `innerblend` takes the positions of ours from the second turn on and the opponent's
    replacements in their lines. It asks no other position: no cost. Replayed with pcsa's network
    (`budget_ms=0`, the live options of the time), bug 3 reproduces the live scores exactly at the default and
    picks Gholdengo with `blend=0.5,innerblend=0.8` (0.450 against 0.421) or `innerblend=1` (0.525 against 0.471),
    with the builds as played and with pcsa's current ones; `blend=0.8` throughout, pcsa's config now, also picks
    it (0.501 against 0.447). Which pcsa should play is its A/B (`bench/results/2026-12-06-innerblend-rootmargin.md`).
  - **`rootmargin`** and **`rootmax`** (default 0 and 6): from depth 3 the root is pruned to the best `rootkeep`
    actions by their one-turn scores, which sit well below the deeper scores and rank them noisily (pcsa's
    findings: a near tie at the cut is settled by one turn). With `rootmargin` above 0 every root action within
    it of the best one-turn score is searched deeper too, up to `rootmax` in all; `notes.search.scorer` counts
    them (`root_margin_added`). The choice was already made among the actions searched to the depth reached
    only (an action not kept shows its one-turn score in `notes.search` for information, `kept` false); that
    rule stands and is now stated in SCORER.md and the options table. Measured with Material (87 decisions,
    depth 3): the pruned root (`rootkeep=3`) chooses otherwise than a search of every root action in 14; `rootmargin=0.05`
    recovers 3 of them for 12% more positions, 0.1 recovers 8 for 36%, 0.2 recovers 12 for 64% (every root
    action: 89%). On pcsa's flagged positions no choice changes at 0.05 or 0.1 when depth 3 is reached, and at the
    emboar decision the extra positions pushed level 3 past the memory bound of the replay. So the default
    stays 0 until an A/B under the live budget says otherwise; `rootmax` 6 caps the cost at about twice
    `rootkeep=3`'s.
- **Evidence the live worlds lacked** (the investigation of 5 Dec into bad live choices, wrong-worlds cases 1, 3 and
  4: `cg-parked/2026-12-05-live-bugs-2-3/SYNTHESIS-dev11.md` R5/F5). Three checks join the others, each with its
  option inside `checks`, all on by default (options table below):
  - **One-sided turn order** (`speed_one`, `battle/src/speed.rs`). A turn gave no speed fact unless both sides
    moved, so "KO'd before acting" recorded nothing. Now: their first action was a plain move and ours, whose
    recorded choice was a plain move of the same priority, was stopped before acting (it fainted in their
    move's rows, or flinched, was fully paralysed, asleep, frozen or infatuated after their move row): they were
    faster. Same silences as the two-sided facts (Trick Room, Quick Claw or Quick Draw rows, Encore, priority
    differences or shown off the table, Prankster and the other order abilities, Illusion possible, an unclean
    log), and none when a row of ours corrected our recorded choice that turn (rule 31). "We KO'd them first"
    stays silent. Kept apart from the two-sided facts (two per Pokemon), so with the option off the facts are
    those of before.
  - **Scarf fallback and freed points** (`scarf`, `speedhp`, `env/src/speedfix.rs`). When no nature and points
    fit the speed facts, a drawn build whose item was not shown, with four damaging moves, of a species the
    table shows with a Choice item, and with no Choice Scarf known on another of theirs, holds a Choice Scarf
    (repaired again by nature and points if still needed; notes `repaired.item_before`/`item`) before the facts
    are dropped. Points a repair frees go to HP, then Def, then SpD.
  - **Damage facts** (`damage`, `damage_hard`; `battle/src/facts_damage.rs`, `env/src/damage.rs`). Per damaging
    hit between the actives (the first hit of a multi-hit move; HP as the game shows it: ours exact, theirs in
    percent, one point either way) the context is kept (forms, types, stat stages, abilities and items shown,
    status, HP, screens including Aurora Veil, weather, terrain, Gravity, Wonder and Magic Room, critical hit,
    a KO or endured hit as a lower bound), the newest four per Pokemon. Each candidate build (as the speed
    repair leaves it) is run through CG's damage estimate over the whole roll range; per hit it cannot explain
    its count in the draws is multiplied by 0.05 (`damage::SOFT`; its own factor, so a reveal elsewhere moves no
    other build); `damage_hard=1` excludes it instead while another build explains every hit. Gates (no
    verdict): a critical hit, moves with power rules the estimate does not follow, abilities and items it does
    not follow (Parental Bond, Liquid Voice, Disguise, the Ruin abilities, Protosynthesis, Electromorphosis,
    Champions' Aura Guard and Fire Mane, Eviolite, ...), Mold Breaker (the target's ability left out), a target
    that used Glaive Rush, roosted that turn, is charging Dig/Dive/Fly or Minimized, types set by a row (the
    Battle keeps a Soak through a Mega Evolution that the game undoes: a Battle bug left for its owner),
    a pinch ability near its threshold, Knock Off into an item that does not act, an HP row a cause row gives
    to another source, an immune result; nothing is recorded while an Illusion is possible. Notes: member
    `damage` (`facts`, `down`, `fails`), `dropped` names `damage` when no build explains every hit, `reasons`
    gains `damage` (counted only with `damage_hard`); rule counts `damage` and `speed_item`.

  Real cases (`env/tests/evidence_dev13.rs`, replayed from pcsa run 20261205-170015 over the live table's rows,
  pcsa bebd4a0): case 1 (battle b0152) their Dragapult's Dragon Darts KO'd our Choice Scarf Garchomp
  (231) before it acted: a one-sided fact at 231; no Dragapult of that table reaches it, so every world's
  Dragapult now holds a Choice Scarf (the speed facts were dropped before: Choice Band and Focus Sash ones),
  Adamant above 80% of the weight (the first dart's 104); with pcsa's next table (0dfcc8e) the Scarf builds are
  drawn as they are. Case 3 (b0147): our Thunderbolt took Primarina from 100% to 63%; at the turn-2
  decision Assault Vest Modest holds 83% of its worlds' weight (25% before; 100% with `damage_hard=1`), more after
  the second Thunderbolt. Case 4 (b0148): Gyarados's Earthquake took 83 from our Froslass; Adamant
  holds 100% of its weight (54% before); Lucario-Mega-Z's speed repair now spends every point (HP first).

  Gate (`bench/src/evidence_gate.rs`, true builds known in simulation; now with `speed_one` and `damage`:
  `deleted` = true build failing a damage fact, `hard_deleted` = one `damage_hard=1` would exclude): over 14,400 games of six pairings (tower against max damage and against random, random against
  random, max damage against random and tower against max damage on the rare pool `bench/data/gate_rare.json`,
  lookahead against tower; 2 threads, seeds 21 to 26; `bench/results/2026-12-06-ev-gate-final2.jsonl`) no true
  build failed a damage fact (0 down-weighted, 0 that `damage_hard=1` would exclude) and no one-sided speed fact
  excluded one. Damage facts recorded 166,121 (about 11 a game), 824,789 checks against the true build with a
  verdict and 126,724 without (13%); per member-decision holding damage facts they down-weight 6% (rare pool) to
  17% of the candidates that pass the reveals. One-sided speed facts 19,660 (two-sided: about three times as many),
  excluding 1% to 11% of the open candidates. The gates were found by this gate: Mold Breaker, Glaive Rush, Roost,
  Dig, a Soak kept through a Mega Evolution, Electromorphosis's Charge, Aura Guard, Fire Mane, Mega Sol, Knock
  Off under Klutz or Magic Room, Facade while asleep (the estimate doubles it; the engine does not), Leech Seed's
  HP row after an immune move; earlier runs before those (about 30,000 more games) are in
  `bench/results/2026-12-05-ev-gate.jsonl`.

  **Review of 6 Dec** (an adversarial evidence gate over pools built to reach rare mechanics, about 113,000
  games, found true builds hit). Fixed in a second commit: a silent Natural Cure (no ability shown) may end a
  status while the Pokemon is out, and the Battle kept it (`MonState::status_maybe_cured`; no speed fact,
  one- or two-sided, and no damage fact while it holds: a cured Altaria counted as paralysed, a cured Starmie
  as burned); the Scarf fallback gave a Choice Scarf to a Pokemon seen using two moves in one stay (now refused
  on a recorded Choice-lock fact, and the build with the Scarf must pass every fact in use); CG's damage
  estimate (`players/src/estimate.rs`, shared by every player) made a Ground move super effective on a Flying
  Iron Ball holder (the engine: neutral against the whole Pokemon) and halved a hit for a resist Berry under
  the attacker's Unnerve or As One (the Berry is not eaten); the Minimize gate read a volatile nothing records
  (now: raised evasion against a move that doubles on Minimize); a Mega Evolution that turn from Stall or another
  order ability (ours, or theirs when shown) silences the turn's speed fact; a one-sided fact needs every move
  of ours to have at least their move's priority (see `speed_one`); our Mega form's stats when our nature and
  points were not read give no damage verdict; an immune result ends the Life Orb and Rocky Helmet watch (a
  Leech Seed HP row after it read as the hit, a true Life Orb build excluded). After them the adversarial gate
  (`bench/results/2026-12-06-ev-gate-adv.jsonl`, the reviewer's pools `adv1` to `adv7` and
  `gate_rare.json`, 98,000 games, 2 threads) and the shipped and rare pools again
  (`2026-12-06-ev-gate-final3.jsonl`, 14,400 games) show 0 true builds excluded or down-weighted by every
  kind: `speed`, `speed_one`, `damage` (soft and hard), the item facts and the rest. With the new options off the
  pinned digests are unchanged; the win rates against tower are the same games' (64.9%/64.9%, 63.1%/63.5%;
  `bench/results/2026-12-06-ev-winrate2.jsonl`).

  Reference values: every pinned digest comes back with `speed_one=0,scarf=0,speedhp=0,damage=0`
  (`env/tests/scorer_budget.rs` `DEV13_OFF`, `scorer_depth.rs`, `scorer_playouts.rs` with the notes' new key left
  out); the defaults' values are pinned beside them (`*_13`). The Battle grows from about 3.4 KB to 5.3 KB (damage facts 1.6 KB, one-sided speed facts 0.26 KB). `lookahead` against tower (`players_run`, 1000 games each, 2 threads, `bench/results/2026-12-06-ev-winrate.jsonl`):
  seed 4411 64.9% with the new checks and 64.9% with them off, seed 4412 63.1% and 63.5% (64.0% and 64.2% over
  2000 games, margin about 1.1 points: no detectable change; in simulation the table holds every true build);
  no build incomplete; the `damage` rule fired 949 and 921 times in about 8,600 decisions, `speed_item` never
  (the pool's tables hold the fast builds). Time per decision on one thread (`lookahead_speed`, 150 games, best
  of 3, the machine shared with live play): 13.6 ms against 14.0 ms with the options off.
- **The shipped pool** (`TEAMS`, 1027 teams): its dated ladder teams are pcsa's latest reviewed exports and 42
  broken sets of its 874 undated teams are repaired. pcsa commit 61dc7f7's `exports/cg-pool/2026-12-04.json`
  (52 teams, as at bebd4a0) and `2026-12-05.json` (101: bebd4a0's 92 unchanged, then 9 battles of the evening of
  5 Dec), checked by `tools/pools/check_export.py` against the 874 teams (153 accepted, none rejected, no
  warning, no duplicate), replace bebd4a0's 144 as dated objects in file order; their provenance is
  `data/pool-sources/pcsa-ladder-2026-12-04.md` and `-05.md` (61dc7f7's). The repairs change natures and stat
  points only, each set to the pool's most common warning-free build of its species with the same moves (or the
  smallest change where there is none): the placeholder spread Naive 2/32/0/0/0/32 on 34 Foul Play and status
  sets (Umbreon, Sableye, Grimmsnarl, Toxapex, Hippowdon, Skarmory, ...), 5 Modest Bellibolts with no Sp. Atk
  points, 2 Brave Musharnas with only special attacks (now Quiet), a Bold Scolipede whose one attack is Rock
  Slide (now Impish); every team stays legal (`bench/results/2026-12-06-pool-repairs.md`). The coherence audit
  (`bench/results/2026-12-06-pool-coherence.md`) keeps 71 warnings, each left on purpose: 70 Choice items with a
  status move (Choice Scarf Garchomp with Stealth Rock and the like) and a Final Gambit Staraptor; teams warned
  with `ruleset="regmd-singles"`: 95 (132 before). What changes is what the pool feeds: games drawn from it,
  `lookahead`'s shipped build table and the usage table, so `test_teams_builtin.py`'s digests, the scorer tests'
  digests and the pool counts are re-pinned; with 0.9.0.dev12's `teams.json` this code gives every former value
  (`bench/results/2026-12-06-pool-dec5.md`).

`lookahead` against tower (`players_run`, 1000 games, 2 threads, seeds 4411 / 4412): 62.7% / 65.2% on 0.9.0.dev12's
pool, 66.1% / 65.7% with the ladder update alone, 66.2% / 65.8% with the repairs too
(`bench/results/2026-12-06-pool-dec5.md`). This build (every part above) on the shipped pool, the same way: 66.6% /
66.2% as named (the new evidence on), 66.2% / 65.8% with `speed_one=0,scarf=0,speedhp=0,damage=0` (the pool
update's own rates) (`bench/results/2026-12-06-m13-win.jsonl`). The evidence gate on this build
(`evidence_gate`, shipped pool, tower against max damage 1,600 games and lookahead against tower 400, 2 threads;
`bench/results/2026-12-06-m13-ev-gate.jsonl`): no true build excluded or down-weighted by any kind.

## 0.9.0.dev12

Three fixes for live play with a scorer (`bench/results/2026-12-05-dev12.md`):

- **The crash (exit 139) and a memory bound.** pcsa's replays (depth 4, 24 worlds, `keepswitches=1`, no budget)
  and one process running several lookahead players in a row died with a segmentation fault. The cause is
  memory: a decision's search had no bound, and with pcsa's network a position costs up to about 150 KB while
  it is asked (8 KB of arrays, their copy into Python, and the network's own: measured up to 137 KB), so `keepours=11` at depth 3
  took the process to 6.7 GB and depth 4 to over 20 GB. When the machine (or a job's limit) could not commit
  more, torch's allocator handed out memory it could not back and torch wrote to it: an access violation,
  which Git Bash reports as exit 139 (reproduced under a 3 GB commit limit, the faulting frame in torch's
  `index_select`; with a 4.5 GB limit torch raised `not enough memory` instead). New option **`memory_mb`**
  (default 4096 MiB, or `CG_LOOKAHEAD_MEMORY_MB`; 0 = no limit): before each call of a decision's turn search CG
  estimates its peak (the arrays twice, the leaves kept for a deeper search at 24 KiB each, the scorer's share
  per position: a scorer's `memory_per_position`, else 160 KiB for a Python scorer) and checks it while a level
  is built; a level that would not fit is pruned at depth 2 or dropped as the time budget does (decided by the
  level's size: the same cut on any number of threads), a first call that would not fit leaves out its
  lowest-weight worlds; `notes.search.budget` gains `cut_reason` ("time" or "memory"), `memory_mb`,
  `memory_estimated_mb`, `worlds_left_out` and `memory_over`, and the count `scorer_memory` (SCORER.md
  0.7.1 section 2.1 step 10). Team preview with the scorer and its playouts are not covered by the bound. A
  wrong `CG_LOOKAHEAD_MEMORY_MB` is ignored with a warning. The worlds' parts are cut to size before they are joined (twice the arrays at most,
  not three times) and the leaves not searched further are freed as each level starts. Without a cut the
  search is the same bit for bit. Measured with pcsa's network: the worst cases (depth 4, 24 worlds,
  `keepswitches=1`, `unseen=1`, no budget; `keepours=11`; `keeptheirs=14`; 48 worlds), seven players in a row
  in one process, peak under 3 GB for the whole process; a live-like Session soak (36 battles in one process with pcsa's
  network): no growth (median commit per pass 1,383, 1,405, 1,383, 1,351 MB; peak 2,081 MB from the 6th battle
  on), no crash. `env/tests/memory.rs` counts every allocation: a decision's peak is at most 0.94 of the estimate, the
  bound holds, a player serving many games does not grow. `bench/python/soak_scorer.py` is the soak.
- **`keepswitches` defaults to 0 again** (until tuning shows it helps); `keepswitches=1` is 0.9.0.dev11's
  search. The digests pinned for `keepswitches=0` are now those of the options as named; the `keepswitches=1`
  ones stay pinned with the option given.
- **`noboostko` and Sucker Punch.** `rules=1` closed Nasty Plot because the opponent's Sucker Punch would knock us
  out, but Sucker Punch fails against a status move (pcsa's run 20261205-170015, battle 6, turn 10). A setup
  move is a status move: a KO line by a move that fails against one no longer closes it. Which moves those are
  is the engine's (`movefx::fails_into_status`: Sucker Punch, Upper Hand, Counter, Mirror Coat, Metal Burst,
  Comeuppance), checked against every damaging move of the dex by playing it into Swords Dance and into two
  attacks (`engine/tests/sim_stage3.rs`). A plain priority move (Aqua Jet, Bullet Punch) or any other attack that
  knocks us out still closes it; the live turn is a test (`env/tests/masks.rs`, from its messages).

`lookahead` against tower (`players_run`, 1000 games, shipped teams, 2 threads: live play was on the machine;
`bench/results/2026-12-05-dev12-win.jsonl`): 62.7% at seed 4411 and 65.2% at 4412, `lookahead@rules=1` 62.6% and
65.6%, the same wins, decisions and turns as 0.9.0.dev11 on 2 threads (the games depend on `--threads`: dev11's
64.3% and 66.5% above were on 4). Without a scorer nothing else changed; `noboostko` closed setup in 269 and 213
decisions (dev11: 271 and 219), with no game changed.

## 0.9.0.dev11

Set coherence warnings (pcsa's report of incoherent sets in the shipped pool, 5 Dec): the team check
(`team_problems`, `check_teams`, environments with a ruleset, `tools/data/check_team.py`) warns of a set whose
nature, stat points or item contradict its moves: a nature raising an attacking stat no move uses, or one with 0
points beside an invested attacking stat or a bulky spread; a nature lowering the only attacking stat of a real
attack; 16+ points in an attacking stat no move uses; attacks with no investment and no defensive one; a Choice
item or Assault Vest with status moves. Body Press counts as Defence, Foul Play and fixed damage as no stat of the
set. They are warnings (kinds starting with "warning"): no team is rejected, so every pool reads as before, but
`team_problems` lists more and `team_warnings` grows (the shipped pool with `ruleset="regmd-singles"`: 132 teams,
was 25; `DOUBLES_TEAMS`: 33, was none). The rules and what is deliberately not flagged: `env/src/coherence.rs`; the shipped pool's audit:
`bench/results/2026-12-05-pool-coherence.md` (113 sets in 108 teams, nothing repaired). New tools:
`tools/pools/check_export.py` checks pcsa's dated pool files before they join the pool ("Dated teams and
builds"), `tools/pools/pool_coherence.py` audits a pool. On pcsa's first 4 and 5 December files it reported 131
teams, 37 rejected, all for the Item Clause, none a duplicate (`bench/results/2026-12-05-pool-coherence.md`).

The shipped pool gains 144 reviewed ladder teams (the owner's decision of 5 Dec): pcsa's
`exports/cg-pool/2026-12-04.json` (52 teams) and `2026-12-05.json` (92) at pcsa commit bebd4a0 (the corrected export:
pcsa's Mega rule, several Mega Stones in a team and one Mega Evolution per battle, its fixed evidence cards and
a consistency pass over its builds store; it replaces the 1bfb9a1 export first ingested), Reg M-D ladder teams
pcsa met, each member the reviewed build of pcsa's builds table, appended unchanged and in file order
after the 874 teams as dated objects (`source` `pcsa-ladder`, `id` the battle's; `check_export.py`: all
accepted, no warning, none a duplicate of a shipped team). `TEAMS` holds 1018 teams; the audit's warnings are
the 874 teams' (113 sets, none in the ladder teams). Per member provenance, as pcsa wrote it:
`data/pool-sources/pcsa-ladder-2026-12-04.md` and `-05.md` (outside the package). **`teams.json` now mixes plain
lists (the 874, undated) and dated objects**: a tool reading it itself takes a team's sets as
`t["team"] if isinstance(t, dict) else t` ("Dated teams and builds"). CG's readers all take both;
`tools/data/check_team.py`'s `Ruleset.check_team`, `tools/pools/repair_spreads.py`, `showdown_sheets.py
--append-to`, `tools/pools/style_pools.py`, `tools/rig/driver.py --teams`, `tools/rig/doubles_record.py
--teams`, `tools/rig/oracle_same.py`, `tools/prob/sd_games.js` (which dropped a dated team, so its games and
`prob_check --games`' drew from different lists) and the `sim_play` and `prob_check` benches took only lists
and now take both. What changes: games drawn from the shipped pool (a draw
over 1018 teams: `python/tests/test_teams_builtin.py`'s digests and the scorer tests' digests are re-pinned; the
874 teams alone still give the former values, below "Reference values"); the shipped build table, which `lookahead` draws its worlds from
when it is given no pool (a live Session; `players_run --teams`, `BatchEnv` and `play_games` use the pool in
use), and the shipped usage table (`sets::default_usage`: the style pilots' and `<name>@sets=pool`'s unknowns
when they are given no pool) gain the ladder teams' builds (1297 builds of 196 species before, 1512 of 209
now; for example Heatran 6 to 15, Latios 4 to 9, Primarina 40 to 55, Rhyperior none to 1), and `lookahead@recent=144` (or `since=2026-12-04`) builds
its table from the 144 ladder teams alone (`notes.search.table`: 144 teams, 144 dated, 2026-12-04 to
2026-12-05). The live cases of 4 Dec that the fill answered (Rhyperior with no build; Torkoal with Scorching
Sands; Mega Charizard Y with Air Slash, Ancient Power and Heat Wave) now find a table build. `lookahead`
against tower (`players_run`, 1000 games, seed 4411): on the shipped teams 66.4% before (874 teams), 66.6% with
the 1bfb9a1 ladder teams and 64.3% with the bebd4a0 ones (seed 4412: 65.3% and 66.4%: the games drawn differ,
the play does not); on the 874 teams alone and on the rig's teams this build plays the same games bit for bit
as 9e7cd8d (66.4%, 64.0%); `lookahead@recent=144` on the shipped teams 63.1%
(`bench/results/2026-12-05-ingest-pcsa-ladder.md`).

Team preview by playouts: a playout no longer fails when our Battle, at a replace request before the turn's rows
(the live order), offers a Pokémon the engine refuses (one that came in during the turn, by a drag or an eject,
and fainted): the first choice the engine allows stands in, as the game would refuse and ask again. 3 of 1040
playouts of one test preview failed so with the ladder teams; only a replacement is put in so (any other
refused choice still fails the playout), and each is counted: `replace_fixed` in `notes.search.playouts`,
`scorer_playout_replace_fixed` in the counts (`contracts/SCORER.md` section 2.3).

World quality (pcsa's reviewers' audit of live `lookahead` notes, 5 Dec; `env/tests/world_quality.rs` replays
the reported battles from pcsa's logs, `env/tests/data/live_*.jsonl`):
- **Item Clause without exception** (option `clause`, default 1, not touched by `checks`). Live, Scolipede
  held a Focus Sash in every world after Grafaiai's Sash was spent: a spent item did count, but Item Clause
  was dropped whenever every build that passed the other tests held the item, and every Scolipede build with
  the Protect and Iron Defense it showed holds a Sash. Now, in every world, no two members hold the same
  item: not an item another of theirs holds or had (shown, used up, knocked off, its Mega Stone) while
  items cannot have changed hands (its holder's build holds it in every world, an Illusion possible or
  not; with no Illusion possible such builds are also passed over before the draw), and not one a teammate
  drew in that world (always: the draws are the team as brought). Once items may have changed hands, an
  item shown is held against teammates only as before (dropped when it leaves nothing). When nothing else is
  left the drawn build keeps its moves, ability, nature and points
  and its item is replaced by the fill's next choice that agrees with the evidence and speed facts
  (`complete::rehome`; notes `replaced`; a speed repair is made again for the new item, and when none fits
  the speed facts are dropped). `clause=0` gives the old rule.
- **Mega Stones.** A team may carry any number of stones and the worlds keep them all; the engine lets one
  Mega Evolve per side, and a State built from a Battle in which theirs has Mega Evolved has the side's Mega
  spent, so no other member evolves in the search: a teammate keeps its stone (still under Item Clause) in its
  base form. The notes give `can_mega` for a member holding its own stone. Nothing was wrong in the engine
  (the reviewers' Greninjite beside a Mega Meganium was a stone that could not be used, as in the game).
- **Turn order.** The reported Regidrago that moved after our Swampert while worlds kept a Choice Scarf
  Regidrago (217 Speed) was no contradiction: our Swampert Mega Evolved that turn and Mega Swampert has Swift
  Swim in the rain Pelipper had set (122 x 2 = 244); the speed fact was recorded at 244 and no Regidrago
  reaches it. Over pcsa's 145 live battles (1,288 turn decisions, 24 worlds each), no world contradicts a
  turn order seen (the four kept per Pokemon or older ones), and of 486 turns where both sides used a move of
  the same priority 454 gave a fact and 32 were silent for an Illusion possible, an anomaly, an unread row or
  Encore. The notes are unchanged; the test pins the case and its counterfactual without the rain (Regidrago
  bounded at 122: the builds drawn are repaired).
- **Items that would have shown** (options `berry` and `sash`, default 1, inside `checks`; facts
  `sitrus_berry` and `focus_sash`, exclusion kinds of the same names in the notes' `reasons`): a Pokemon on the
  field from one action row to the next at 48% HP or less with no Sitrus Berry row holds none (nothing more is
  read in a stay where it was that low while the berry could not be eaten); one our move's
  first hit took from surely full HP to 0 with no Focus Sash row held none (silences in the options table).
  The evidence gate (`bench/src/evidence_gate.rs`) found no true build excluded by either. Live, a Primarina
  that ate nothing at 29% kept a Sitrus Berry in 96% of its worlds.
- Rule counts `excl_sitrus_berry`, `excl_focus_sash`, `excl_item_clause` (per searched decision, opposing
  Pokemon whose candidates the check excluded or replaced) and `items_replaced`. Against tower (1000 games,
  seed 4411): shipped teams 66.5% (66.4% before), rig teams with `builds=` the shipped pool 64.5% (64.5%);
  per searched decision 0.049 and 0.049 Pokemon with a Sitrus Berry build excluded, 0.068 and 0.074 a Focus
  Sash build, 0.45 and 0.49 Item Clause against a known item, 0.018 and 0.014 an item replaced; no build
  incomplete; no detectable change in win rate (within about 1.5 points). Time per decision within the noise of the machine (single thread, best of 5: 23.8 ms against 21.4
  ms with the new options off, runs varying by about 20%). With `berry=0,sash=0,clause=0` the games and the
  scorer digests are those without the world quality bit for bit ("Reference values" below). Results:
  `bench/results/2026-12-05-world-quality.md`.
- **`maxsame` counts the same move against the same target only** (pcsa's live loss, run 20261205-170015
  battle 6: three Shadow Balls into Gyarados, the third a knock-out; Golisopod came in and `maxsame=3` closed
  Shadow Ball against the new target). `battle::track` records the opposing active at each move row of ours: a
  run continues only for the same move of the same Pokémon against the same opposing active, and the mask
  closes the move only while their active is still the run's target; a knock-out, a switch or a drag on their
  side starts a new run (`env/tests/masks.rs`).

Scorer search speed (`contracts/SCORER.md` 0.7): `lookahead` with a scorer builds the worlds' positions on several threads (`threads`, default the machine's
threads less one, at most 8): each world's positions of a level (its history, root and lines in the first
call; the positions searched further, with the guard's steps, in the later ones) are built by one thread and
put together in world order, so every batch, score and note is the one a single thread gives, bit for bit
(`threads=1` builds on the calling thread). The scorer is still called once per level on the calling thread
(a Python scorer keeps the GIL). The builders and a network's own CPU threads (pcsa's scorer uses 6) share the
machine: they take turns within a decision (a level is built, then asked), and `budget_ms`'s prediction
measures the build as it really ran (its wall time per position), so the budget holds either way; players
run side by side in simulation or a tuning sweep should pass `threads=1` (or set `CG_LOOKAHEAD_THREADS=1`
in their process, which sets the default). A transposition cache (`cache=1`, opt-in, default 0)
asks a position reached again in a world within one call, on the same line of `between` positions and from
the same parent, once, and searches its subtree once: the same scores bit for bit, fewer positions
(`notes.search.cache`, the count `scorer_cache_hits`); it is for scorers that read only the arrays and the
windows (`prev`, `parent`, the history), not a position's own per-line fields. **A change of the
search, by the owner's wish:** `keepswitches` (default 1 in this build; 0 again from 0.9.0.dev12) keeps every switch of the opponent at every pruned
position (depth 3 and up, and depth 2's pruned fallback under the budget), their moves pruned as before by
`keeptheirs`, `mass` and the guard: we are more likely to be wrong about a switch than about a move when the
build is right; a kept switch takes its own odds in the blend. `keepswitches=0` is the search before, bit for
bit ("Reference values" below). Its cost with pcsa's options: about 2.8 times the positions at depth 3 (the ratio of the sums; 1.8 to 5
times per decision) and 3.3 times at depth 4 (3 to 10 times per decision), so under a 9000 ms budget at
0.1 ms per position depth 3 reaches 2.5 turns on average (half of the heavy decisions
search two turns). If that is too slow: `keeptheirs=2` (fewer of their moves kept, to pay for the switches)
or `keepswitches=0`. `keepourswitches` (default 0) keeps our switches below the root besides our `keepours` best, for
tuning. Cost and gains: `bench/results/2026-12-05-search-speed.md`.

Tuning (`bench/python/tune_lookahead.py`, "Tuning lookahead with a scorer" in README.md): a harness that plays
`lookahead` option strings against each other in simulation with pcsa's network as both sides' scorer, every
team pair twice with seats and teams swapped, resumable, with a summary of A's score and its interval, the
decision times, the depth reached and the budget's cuts; every scorer player it builds has `threads=1`. Its
measured cost and the tuning plan (to be run on this build: the screening includes `keepswitches=0` and
`keeptheirs=2`, which decide `keepswitches`): `bench/results/2026-12-05-tuning.md`. No tuning games have been
played yet.

Reference values: the scorer tests' digests (`env/tests/scorer_depth.rs`, `scorer_budget.rs`,
`scorer_playouts.rs`) move with the ladder teams, the world quality and `keepswitches`, and each comes back
from its parts (`bench/results/2026-12-05-mg-proof-shipped.log`, `-874.log`, every case under every
combination). With `berry=0,sash=0,clause=0,keepswitches=0` (and `cache=0`, the default) the shipped pool gives
the values before the world quality and contract 0.7 (those of commit f1c2fa1, the ladder teams alone), and
the 874 teams alone 0.9.0.dev10's. On the 874 teams `keepswitches=0` alone gives the world quality's own values
and `berry=0,sash=0,clause=0` alone contract 0.7's (`cache=1` too): there each case moves with one of them. On
the shipped pool they meet: `scorer_budget.rs`'s depth-3 case as named (`keepswitches=1` keeps switches there),
its `unseen=1` case and the `cache=1` digests take both; the tests pin the options-off values beside the new
ones. `test_teams_builtin.py`'s digests, the preview digests without a scorer and the playout counts are
unchanged by the world quality and contract 0.7 (the `unseen=1` case with every new option off is f1c2fa1's
own digest: `bench/results/2026-12-05-mg-proof-f1c2fa1.log`).

`lookahead` against tower with everything merged (`players_run`, 1000 games, shipped teams, 4 threads;
`bench/results/2026-12-05-mg-win.jsonl`): 64.3% at seed 4411 and 66.5% at 4412, `lookahead@rules=1` 64.0% and
67.7%: the worlds-quality build's games bit for bit (contract 0.7 changes nothing without a scorer); before the
world quality and the `maxsame` fix (f1c2fa1's games, which the search-speed build plays too) 64.3% and 66.4%,
`rules=1` 63.7% and 67.3%. With `berry=0,sash=0,clause=0` the merged build plays f1c2fa1's games bit for bit
(64.3%); on the 874 teams 66.5% (the worlds-quality build's), 66.4% with the options off (0.9.0.dev10's).

## 0.9.0.dev10

The rule mask `maxswitches` (pcsa's request, 5 Dec) counts every way our active leaves the field by our own
choice or effect, not only a plain switch: a move that switched the user out (in Reg M-D U-turn, Volt Switch,
Flip Turn, Parting Shot, Chilly Reception, Shed Tail, Baton Pass), Emergency Exit and Wimp Out, and Eject Button
and Eject Pack (our own item takes us out and we choose the replacement, so they count as the same kind). A drag
(Roar, Whirlwind, Dragon Tail, Circle Throw, Red Card) or a faint's replacement is not counted; a turn our active
stays in ends the run, as before. The count is `battle::track::SideTrack::leave_run`; `switch_run` (switches by
choice alone, read by the built-in players) is unchanged, so no built-in player changes.

## 0.9.0.dev9

`lookahead`'s worlds follow the build table's counts (pcsa's request M): with a few worlds the former draw
(an exponential race, one build per world, each on its own) could leave a build's share across the worlds far
from its count share; live, a Glimmora whose table held Focus Sash in 55% of its builds got it in 28% of the
16 worlds' weight, and held a Sash. Now each Pokémon's builds are drawn stratified over the worlds holding it
(its worlds laid on [0, 1) by weight, its builds by count grouped by item, each world the build under its
point; an excluded build hands its point on inside its own interval), so a build's share of the worlds'
weight is its count share among the builds that pass the reveals and checks, within about one world's weight,
for every place worlds are drawn (turns, team preview, `builds=`, `brings=`, matched and generated builds).
Over 400 games' decisions (`bench/results/2026-12-05-world-shares.md`) the mean error of a member's item
shares at 16 worlds falls from 0.130 to 0.079 and the 90th percentile from 0.32 to 0.19. A world still keeps
its builds until one on its draw's way is excluded; when an opposing Pokémon enters, the draws are made again
over the worlds left (ids keep their form). The search notes gain `item_shares` (per opposing Pokémon, its
item shares across the worlds next to the table's) and `table` (what the table was made from).
`contracts/SCORER.md` 0.5.3; digests of the searches with worlds change (`env/tests/scorer_depth.rs`,
`env/tests/scorer_budget.rs`). A `builds=` file's counts are followed as written, large ones included: a
separate weight for live builds is not needed.

Dated teams and a filter to the most recent (pcsa's request N): a team in a teams file may be an object
`{"date": "2026-12-05", "source": "pcsa-ladder", "id": "...", "team": [six sets]}` and a set in a builds file
may carry `dates` (one per sighting) or `first`/`last` with `count` (section "Dated teams and builds").
`recent=N` and `since=YYYY-MM-DD` keep the N most recent teams or sightings, or those on or after a day:
lookahead options (its build table: `builds=`, the pool in use or the shipped pool), `BatchEnv`, `DoublesEnv`,
`play_games` and `neural.evaluate` arguments, and `check_teams` (which reports the dates it read with
`dates=True`). Without a filter every pool and file reads as before. The shipped pool stays undated.

Team preview by playouts (pcsa's request L): `lookahead` with a scorer gains `previewplayouts=1` (default 0: the preview of 0.9.0.dev8, bit for bit; pcsa's
request L; `contracts/SCORER.md` 0.6, section 2.3). After the one-call preview (section 2.2), our options (every
three `onemega` and `lead=` allow, each with each lead) are **played out** against their worlds (their threes
and leads weighted by `brings`, `previewdraws` build draws) from our first turn request to the end of the game,
by the scorer's odds on both sides without search: our action the best of its `ours` odds (without them the
built-in one-turn worst case of `keepours`), theirs the best of its `odds`; one batched call per playout turn
for every playout in flight. A win is the top of the scale, a loss the bottom, a tie the middle; a playout
reaching `previewturns` turns (default 40) takes the scorer's value there. Successive halving: every option
against K world draws by weight, the better half kept after each round with more draws per option in the next,
until the last two options have played or the time is up. `previewms` then bounds the whole preview, the
scorer's time included, predicted from its earlier calls as `budget_ms` is at turns: the default stays 5000;
**pcsa should pass `previewms=25000`** with it (the game gives about 90 s at team preview). The choice is the
turns' blend over the playouts' results; a tie or no result keeps the one-call pick, which also answers when a
playout call fails (counted `preview_fallback`). `notes.search.playouts` gives the rounds, playouts per option,
results, times and the reason of the choice. Cost with the material scorer and 0.1 ms per position in
`bench/results/2026-12-05-preview-playouts.md` (`bench/src/preview_playouts.rs`).

## 0.9.0.dev8

Team preview with a scorer gains `previewdraws=N` (1..8, default 1, today's preview): their worlds' builds
are drawn N times independently, each draw at 1/N of its weight, so one unlucky draw of a three's builds weighs
less (pcsa's request K). It applies to the preview only; the turn search's `worlds` are unchanged. Positions grow
N-fold (3,600 per draw by default). `contracts/SCORER.md` 0.5.2.

## 0.9.0.dev7

`lookahead` with a caller's scorer chooses the team preview with the scorer too (`contracts/SCORER.md` 0.5,
section 2.2). Our options are every three `onemega` allows, each with each of its members as lead (60; 30
with `onemega=1` and one Mega Stone holder; `lead=` keeps only its species' lead in a three that holds it);
their worlds are their 20 possible threes, weighted by the bring rates (`brings`) and given builds as the turn
search draws them (every member complete), each with each of its members as lead at a third of its weight (60).
Each pairing is our Battle at our first turn request, built from our preview Battle as the environment would
send it, and all of them (3,600 by default) go to the scorer in one call, marked `preview` in the batch; one
value per pairing, no turn searched. An option scores `blend` x its values weighted by the worlds' weights +
the rest x its worst value, as at turns; an exact tie goes to the matchup preview's pick. `previewms`
(default 5000, 0 none) stops adding worlds, heaviest first, once building has taken that long; a failed call
falls back to the matchup preview (counted `preview_fallback`, cause in `ScorerPlayer.errors` prefixed
"preview: "). The picks reply carries `notes.search` (`"preview": true`: options and scores, worlds with
weights and builds, the choice, positions and times; contracts/LIVE.md section 3) in a live Session too.
`previewscorer=0` keeps the matchup preview. Without a scorer nothing changes: the matchup preview gives the
same picks as 0.9.0.dev6 on 800 previews. Cost with the toy material scorer on one thread: 66 ms building the
3,600 positions and 1.4 ms in the scorer, against 0.02 ms for the matchup preview; against tower (1000 games,
depth 1) material plays exactly the games of the matchup preview, since its values cannot tell openings
apart and ties go to the matchup pick (`bench/results/2026-12-04-preview.md`). Python: the scorer's batch
gains `preview`; the counts gain `scorer_previews`, `scorer_preview_positions`, `scorer_preview_obs_us`,
`scorer_preview_us`, `scorer_preview_errors`, `scorer_preview_budget` and `preview_fallback` (the turn counts
stay the turns' alone); `ScorerPlayer.status()` gains `previews`, `preview_errors` and `preview_fallback`.

## 0.9.0.dev6

`lookahead` gives every opposing Pokémon a complete build in every world it searches, at every point of the
game (`env/src/complete.rs`): four moves (fewer only when its species has fewer legal moves: Ditto), an item, an
ability, a nature and stat points within the ruleset (at most 32 per stat, 66 in all), and nothing against what
the battle revealed. Before, one move outside the table threw every build away: a Mega Charizard Y that showed
Heat Wave (no build of the shipped pool has it) played with its three shown moves and no item, a Torkoal with
Scorching Sands with two, and a species the table lacks (Rhyperior) had only placeholders, no item, Serious and
no points. Now, when no build agrees with the revealed moves, the builds that agree by function are drawn
(`movefix`, default 1): a damaging move stands for any damaging move of its type (Heat Wave for Flamethrower),
a non-damaging move for any non-damaging one (Encore for Roost); each revealed move takes its own move of that
function, the rest of the build stays (Solar Beam with Heat Wave in Flamethrower's place), the revealed item,
ability and Mega still agree, and the evidence, speed and Item Clause steps run as for any build. When none
agrees even so, or the species has no build, the fill makes one: the revealed moves, then the species' moves in
the table by count, its placeholders, every species' moves in the table, every legal move (first a damaging
move of a new type and of its attacking category); the Mega Stone or the item shown, else the species' items in
the table, else Life Orb, Focus Sash, Sitrus Berry, Leftovers (support: Leftovers, Sitrus Berry, Rocky Helmet,
Focus Sash), never a Mega Stone, Item Clause kept; the ability shown, else the species' most common; the
species' most common nature and points among spreads of the same category (from 9 Dec 2026 a spread's category is by its Attack and Special Attack points, and a build's moves count fixed-damage and counter moves, Body Press and Foul Play for no category, so such a set is support), else Adamant or Modest with 32 in the
attack and in Speed (HP when its base Speed is below 70), support Impish, Bold, Careful or Calm with 32 HP and
32 in its better defence; speed facts repaired as `speedfix` does. A builds file's set short of something
(three moves, no item) is topped up the same way. Every world is checked (`complete::problems`): a debug build
asserts, and the count `builds_incomplete` stays zero. `notes.search` gives each member `build` (`given`,
`exact`, `matched`, `generated`), `movefix` (the moves swapped) and `topped`; a world with a matched build
has an id ending in `-m` and four hex digits. Rule counts `builds_given`, `builds_exact`, `builds_matched` and
`builds_generated` (per searched decision, each opposing Pokémon in its worlds once) and `builds_topped`.
What changes: one world (`worlds=1`, `sets=`, `oracle=1` without `worlds`) now plays the fill's complete builds
(from the pool's table) instead of placeholders with no item, so its play changes (an opposing Ditto that had not
used Transform no longer leaves it without a State); with worlds, a world whose builds were already complete
is unchanged bit for bit. Against tower over 1000 games the default's win rates are those of 0.9.0.dev5 within
one point, the repairs firing at 0.03 (matched) and 0.26 (generated) Pokémon per decision when the table is not
the opponents' pool, its time unchanged; one world wins 3.6 to 3.8 points more (`lookahead@depth=1,worlds=1`
56.0 to 59.6%) and takes about a third more time (four opposing moves to search where placeholders gave two or
three) (`bench/results/2026-12-04-complete-builds.md`).

## 0.9.0.dev5

`lookahead` with a caller's scorer searches deeper than one turn (`contracts/SCORER.md` 0.4): `depth` 1 to 4
(5 and above are refused; depth 1, the default with a scorer, is unchanged bit for bit). Depth d asks the scorer at most
d times per decision, once per searched turn, each call holding every position of that level of every world;
every position searched further uses its own odds of the opponent's actions. Depth 2 searches every action
against every reply at both turns; from depth 3 the search is pruned: the best `rootkeep` (3) root actions
by their one-turn score are searched deeper and only they can be chosen; at every position searched further
the opponent's likeliest choices are kept until their odds reach `mass` (0.9), at most `keeptheirs` (3),
plus, per action kept, its worst reply by the built-in reward one step ahead (a guard: low odds do not make
a punishing reply harmless); below the root our best `keepours` (2) actions are kept by our own odds, which
a scorer may now return (`ours`, optional: a Python scorer returns a dict with `"ours"`; one that does not
keeps working and the built-in one-turn worst case ranks our actions). `budget_ms` (default 7000, for live
play on the phone; 0 no limit) stops searching deeper when the next turn is predicted not to fit (the
scorer's time per position and per call measured on its earlier calls; at depth 2 the second turn is first
pruned as at depth 3 before it is dropped; `notes.search.budget` says what was cut): pass a much smaller one in training and
simulation (50 to 200), and note that with a budget the search depends on the machine's speed; `budget_ms=0`
keeps it deterministic for a seed. The batch gains `call` and `offset`, the positions `level` and `parent`,
and `notes.search.scorer` the depth reached, the calls, the positions per level and the pruning counts. Cost
and plumbing with the toy material scorer: `bench/results/2026-12-04-scorer-depth.md` (about 7 to 8 times
the positions per extra level from depth 3).

## 0.9.0.dev4

`lookahead` checks its guessed builds against what the battle showed without a reveal ("evidence checks",
with worlds 2 or more, the default included). The builder records small facts in the Battle as events arrive
(`battle/src/facts.rs`, `facts_items.rs`, `speed.rs`), for training and live play alike, and a build that
contradicts one is excluded like one that lacks a revealed move: `choice_lock` (two different moves chosen in
one stay), `entry` (no announcement on entry where its ability or item would write one), `leftovers`,
`life_orb`, `rocky_helmet` (no row where the item would write one), from 0.9.0.dev11 `berry` and `sash` (no
Sitrus Berry eaten at 48% HP or less, no Focus Sash row on a one-hit KO from full HP; see 0.9.0.dev11) and
`speed` (the turn's order against our known speed), and from 0.9.0.dev13 one-sided turn orders (`speed_one`), the
speed repair's Scarf fallback and freed points (`scarf`, `speedhp`) and damage facts (`damage`, which
down-weights a build rather than excluding it; see 0.9.0.dev13). Nothing is recorded after the battle's first gap, unread row or anomaly (an unread row may hide a
Magic Room or Gravity that later turns would be read under; facts recorded before stay), a fact that would
leave a Pokémon no build is dropped and named in `notes.search` (`dropped`), and `speedfix` repairs the drawn
build's nature and Speed points when no known build fits the speed facts (`repaired` in the notes). All are on
by default and each has its option (table below); `checks=0` turns every one off and played exactly as
0.9.0.dev3 until the item rule `clause` (0.9.0.dev11, not touched by `checks`). Each kind is on only because it excluded the opponent's true build zero times in simulation
(`bench/src/evidence_gate.rs`; `bench/results/2026-12-04-lookahead-checks.md`, `-items.md`, `-speed.md`),
also on a pool built to reach rare mechanics (`bench/data/gate_rare.json`). Against tower the default plays
65.3% over seeds 4411 to 4413 and `checks=0` 64.9% (3000 games each, margin 0.9): in simulation the pool
holds every true build, so the checks have little to remove; about 14 ms per decision on one thread, as
before. The Battle grows by about 0.7 KB.

A caller's scorer can replace `lookahead`'s reward (`contracts/SCORER.md` 0.5): a value per position and the
odds of the opponent's actions, asked once per decision for every world at depth 1, once per searched turn
deeper (0.9.0.dev5: depth 1 to 4), and once per team preview (0.9.0.dev7). See "Trees and lookahead" in README.md and
`champions_gym.scorer`. Replies answered while a scorer is set say who answered (`notes.search.answered_by`),
and the Session's status carries the scorer's `player_status`.

The Battle on rare mechanics: no Choice lock from a move used while the item does nothing (Magic Room,
Klutz); the release of a charge move that Copycat or a similar move called is not counted among the user's
own moves (it used to exclude the true build of an opposing Pokémon); Pressure PP charged against a
disguised Illusion user is given back when the disguise ends (`bench/results/2026-12-04-rare-pool.md`).

## 0.9.0.dev3

`lookahead` (worlds 2 or more, the default included) searches in at least one world per possible three of
the opponent (those entered plus a choice of unseen preview members), `worlds` now a total of at least that
many (limit 64), shared by the threes' weights from an optional bring rates file (`brings=FILE`); each
world's builds are drawn from the battle's key (`Battle.key`, from the `battle_start` tag) so they stay put
through a battle until a reveal excludes one; action scores are the worlds' weighted mean; the opponent in
the search switches only to members that have entered (`unseen=0`, the default; `unseen=1`: to any of its
world's three). In a live Session its replies carry `notes.search` (LIVE 0.10). The default plays 65.6%
against tower over seeds 4411 to 4415 (0.9.0.dev2: 64.4%, margin 0.7 each; `unseen=1` 61.3%) at about 15 ms per
decision on one thread (0.9.0.dev2: 14 ms; `unseen=1`: 23 ms; `bench/results/2026-12-03-lookahead-worlds.md`).
`worlds=1`, `sets=`, `oracle=1` and the style pilots are unchanged. Training battle tags are
`g<game>-e<episode>-s<seed>`. Team preview options, both off by default: `onemega=1` brings exactly one Mega
Stone holder, `lead=a+b` puts the first listed species among the three in the lead (with a scorer both
apply to the scorer's preview options too, 0.9.0.dev7).

`lookahead` takes optional rule masks (`env/src/masks.rs`; all off by default, so every existing name plays
as before): `rules=1` turns on every rule (`maxsame`, `maxswitches`, `maxboosts`, `maxheals` at 3; `nonull`,
`noboostko`, `nofailstatus`, `noredundant`, `nodoubleprotect`, `nowasted`; `mirrors=primarina`), and each rule
has its own option that overrides it (option table below). At a turn request the actions a rule closes are not
searched and cannot be chosen; inside the search nothing is masked. The runs they read are new counters in the
Battle's `track` (`run_mon`, `run_move`, `same_run`, `setup_run`, `heal_run`), kept by the builder, so a Battle
rebuilt from its messages has them; nothing the observation reads changed. Rule counts `mask_*` in `fired`,
`closed` in `notes.search`, and `cg.rule_mask(battle, kind=None, options="rules=1")`. `lookahead@rules=1`
plays as plain `lookahead` within one margin (vs tower 64.7% / 64.9%, vs disciplined 66.0% / 66.0%, 3000 games
each, margin 0.9, with the default `unseen=0`; `bench/results/2026-12-03-lookahead-masks.md` holds the same
comparison with `unseen=1`).

numpy is an optional extra (`champions_gym[numpy]`). With numpy every array the package returns is a
numpy array; without it the same data comes back as typed `memoryview`s of the same shape (indexable as
`m[g, a]`, convertible with `.tolist()`), and nothing else is lost.

LIVE 0.10 (`contracts/LIVE.md`). Critical hits: the `crit` event, the nameless row "A critical hit!" the log
writes since game version 1.3.0; the Battle marks the move it follows in that side's turn record and changes
nothing else (no estimate uses it yet); CG's engine writes the row where the phone does, after the hit's HP
and effectiveness rows, so training records now hold it too. A stage set to its maximum: `boost` may carry
`to` (a stage) in place of `by`, as the log writes Belly Drum ("cut its own HP and maximized its Attack!")
and Anger Point; the engine writes both this way. A `screen_offer` move barred by Disable, Encore, Taunt,
Torment, Imprison or a Choice lock (the game's move list shows it like any other) is no longer an anomaly: the
reply lists it in `notes.screen_offer_barred`; any other disagreement is reported as before. The
`screen_messages` message: the battle messages the controller read on screen before a replacement are
applied to a provisional copy of the Battle, which answers the replace request (`Session.battle`, the legal
set, the Player's Battle; `notes.screen_messages` in the reply) and is dropped when the turn's log rows come;
the Battle built from the rows is the one built without the message, and a message the copy cannot take is
reported as an anomaly. Observations and built-in players are unchanged.

## 0.9.0.dev2

- When Mega Evolution is offered, `lookahead` searches each move both plain and with Mega Evolution (an exact
  tie goes to the Mega one), so it can keep its Mega for later.
- `lookahead@megaonly=1` restores the former rule, the Mega variants only.

## 0.9.0.dev1

- The package ships one singles pool and one doubles pool.
- `TEAMS` grows to 874 teams: Reg M-C ladder teams with natures and stat points that contradicted their moves
  repaired by `tools/pools/repair_spreads.py`, teams for M-D's new Pokémon adapted from published doubles team
  sheets, a published rental team and ladder opponent teams.
- `DOUBLES_TEAMS` is 452 open team sheets.
- API change: `TEAMS_REGMD` and `DOUBLES_TEAMS_REGMD` are removed. Their generated coverage teams moved to the
  rig (`tools/rig/data/coverage_teams.json`, `tools/rig/data/doubles/coverage_teams.json`).
- API change: the built-in name `lookahead2` is removed. A two-turn `lookahead` is `lookahead@depth=2` (the same
  player; `lookahead2` now fails as any unknown name).
- `lookahead` is rebuilt for M-D. A simple reward replaces its 17-weight score: Pokémon standing and their HP,
  +-100 for the game, gains discounted per turn, the opposing active's strongest next hit taken at each line's
  end.
- New `lookahead` options: `depth` (1..6), `width`, `share`, `discount`, `onehit`, `worlds` (opposing builds
  drawn from a static table of the pool in use) and `builds` (a builds file, for live play).
- The default is depth 2 with five builds, about 14 ms per decision on one thread.
  `lookahead@depth=1,worlds=1` is the former one-turn search with the new score.

## 0.9.0.dev0

- Regulation M-D: new species, items, Megas, Commander in doubles.
- Observation 0.7 with rows of 312; doubles observation 0.3.

## 0.8.0.dev0

- Observation 0.7 of `contracts/MODEL.md`.
- Team preview answered by `picker=`.
- 14 actions for both players.

## 0.7.1

- Built-in players for chosen games: `builtin_actions(games=)` and `builtin_actions_multi`.

## 0.7.0

- Style pilots.
- `sets=` and `oracle=` options for built-in players.

## 0.6.0

- The oracle observation.

## 0.5.0

- A Game's views.
- Games from a live Battle.
- Sampled outcomes.

## 0.4.0

- LIVE 0.9.
- The model player hooks.

## 0.3.0

- LIVE 0.8.

## 0.2.0

- LIVE 0.7.
