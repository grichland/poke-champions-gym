# champions-gym (CG)

CG is a simulator of Pokémon Champions Ranked Singles (Showdown format `[Gen 9 Champions] BSS Reg M-D`:
bring 3 of 6, level 50, Mega Evolution, Item Clause) written in Rust, with a batched Python environment
for reinforcement learning. Every random event goes through one outcome source, so games are reproducible
from a seed, can be forked, and can list every outcome of a step with its probability.

Licence: MIT (`LICENSE`). Third-party notices: `THIRD_PARTY_NOTICES.md`.

## What is in the box

- **Engine** (`engine/`): the full rules of the format for every legal Pokémon, move, item and ability
  (392 species, 515 moves, 166 items, 318 abilities, 82 Megas). The battle state is one plain value of
  about 2.6 KB that can be copied to fork a game.
- **Battle** (`battle/`): what one player knows, built only from battle-log events
  (`contracts/LIVE.md`): its own team in full, of the opponent only what has been shown. Players and the
  observation read a Battle, never the engine's state.
- **Built-in players** (`players/`): `random`, `max_damage` and `tower`, and ports of the older Python
  players: `best_matchup_max_damage`, `disciplined`, `endgame`, `pilot_encore`, `pilot_weather`,
  `pilot_hazard`, `pilot_priority`, `lookahead` (`env/src/lookahead.rs`), which searches turns ahead on
  the engine (two by default, in at least five guesses of the opponent's three and builds), and seven style pilots (`env/src/style/`): `pilot_stall`, `pilot_pivot`,
  `pilot_sweeper`, `pilot_substitute`, `pilot_status`, `pilot_screens`, `pilot_trickroom` (see "Built-in
  players" below). All eighteen (`cg.BUILTIN_PLAYERS`) are
  usable as opponents by name.
- **Batched environment** (`env/`, `bindings/`, `python/champions_gym`): N games stepped together with
  strict turn-taking (each call asks one seat of each game for one decision), legal-action masks, results,
  snapshot and fork, outcome enumeration, optional worker threads (the same games for any thread count).
- **Observation and labels** (`obs/`, `contracts/MODEL.md`, contract 0.7): per decision, Pokémon rows
  `[6, 312]` (our three, their three), ids `[6, 8]`, a field vector `[86]`, the last turn `[45]`, the mask over the 14
  shared actions, the opponent's action prior and preview; and training labels (the opponent's action,
  the true hidden sets) that are never inputs. Unknown values are -1; the oracle (or the caller's
  `opp_sets`) fills them.

The game data is generated from Pokémon Showdown's `champions` mod at commit `c0845f33d`
(`data/SOURCE.json`). Showdown is used only as a test reference by the development tools under `tools/`;
nothing in the engine or the package needs it.

## Requirements

- Windows x64 (the only platform built and tested so far).
- Rust stable for `x86_64-pc-windows-gnu`, installed with rustup (`~/.cargo`, `~/.rustup`).
- [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) (ucrt, x86_64) as the C toolchain and linker.
  `tools/build/env.sh` finds it from `LLVM_MINGW`, else from `tools/build/local.env` (untracked; a line
  `LLVM_MINGW=/c/path/to/llvm-mingw`), else from `x86_64-w64-mingw32-clang` on `PATH`.
- Python 3.12 (x64). numpy is optional (see below).
- Git Bash for the build scripts.
- The crates in `Cargo.lock` (pyo3 and its dependencies) in the cargo cache. The commands below use
  `--offline`; on a machine whose cache is empty, run `cargo fetch` once with network access.

## Build

From the repository root, in Git Bash:

```
source tools/build/env.sh
cargo build --offline --release --workspace
bash tools/build/python-ext.sh
"/c/Program Files/Python312/python.exe" tools/build/wheel.py
```

`python-ext.sh` builds the extension for `C:\Program Files\Python312\python.exe` (or the Python given as
its argument) and copies it into `python/champions_gym/`. `wheel.py` writes
`dist/champions_gym-0.9.0.dev19-cp312-cp312-win_amd64.whl`. Install it into a virtual environment:

```
"/c/Program Files/Python312/python.exe" -m venv cg-venv
cg-venv/Scripts/python.exe -m pip install --no-index --no-deps dist/champions_gym-0.9.0.dev19-cp312-cp312-win_amd64.whl
```

Without installing, `PYTHONPATH=python` also works from the repository root. `champions_gym.__version__`
tells builds apart (0.9.0.dev19: see "0.9.0.dev19" below; 0.9.0.dev18: see "0.9.0.dev18" below; 0.9.0.dev17: see "0.9.0.dev17" below; 0.9.0.dev16: see "0.9.0.dev16" below; 0.9.0.dev15: see "0.9.0.dev15" below; 0.9.0.dev14: see "0.9.0.dev14" below; 0.9.0.dev13: see "0.9.0.dev13" below; 0.9.0.dev12: see "0.9.0.dev12" below; 0.9.0.dev11: see "0.9.0.dev11" below; 0.9.0.dev10: see "0.9.0.dev10" below; 0.9.0.dev9: see "0.9.0.dev9" below; 0.9.0.dev8: see "0.9.0.dev8" below; 0.9.0.dev7: see "0.9.0.dev7" below; 0.9.0.dev6: see "0.9.0.dev6" below; 0.9.0.dev5: see "0.9.0.dev5" below; 0.9.0.dev4: see "0.9.0.dev4" below; 0.9.0.dev3: see "0.9.0.dev3" below; 0.9.0.dev2: when Mega Evolution is offered, `lookahead` searches each move both plain and
with Mega Evolution (an exact tie goes to the Mega one), so it can keep its Mega for later; `lookahead@megaonly=1`
restores the former rule, the Mega variants only; 0.9.0.dev1: the package ships one singles pool and one doubles pool; `TEAMS` grows to 874
teams (Reg M-C ladder teams with natures and stat points that contradicted their moves repaired by
`tools/pools/repair_spreads.py`, teams for M-D's new Pokémon adapted from published doubles team sheets, a published
rental team and ladder opponent teams) and `DOUBLES_TEAMS` is 452 open team sheets; API change: `TEAMS_REGMD` and
`DOUBLES_TEAMS_REGMD` are removed, their generated coverage teams moved to the rig (`tools/rig/data/coverage_teams.json`,
`tools/rig/data/doubles/coverage_teams.json`); API change: the built-in name `lookahead2` is removed, a two-turn
`lookahead` is `lookahead@depth=2` (the same player; `lookahead2` now fails as any unknown name); `lookahead` is
rebuilt for M-D: a simple reward (Pokémon standing and their HP, +-100 for the game, gains discounted per turn, the
opposing active's strongest next hit taken at each line's end) replaces its 17-weight score; options `depth` (1..6),
`width`, `share`, `discount`, `onehit`, `worlds` (opposing builds drawn from a static table of the pool in use) and
`builds` (a builds file, for live play); the default is depth 2 with five builds, about 14 ms per decision on one
thread (`lookahead@depth=1,worlds=1` is the former one-turn search with the new score); 0.9.0.dev0: Regulation M-D (new species, items, Megas, Commander in doubles; observation 0.7
with rows of 312, doubles observation 0.3); 0.8.0.dev0: observation 0.7 of `contracts/MODEL.md`, team preview answered by
`picker=`, 14 actions for both players; 0.7.1: built-in players for chosen games, `builtin_actions(games=)` and
`builtin_actions_multi`; 0.7.0: style pilots, `sets=` and `oracle=` options for built-in players; 0.6.0: the oracle observation; 0.5.0: a Game's views, Games from a live Battle, sampled outcomes; 0.4.0: LIVE 0.9,
the model player hooks; 0.3.0: LIVE 0.8; 0.2.0: LIVE 0.7).

### 0.9.0.dev19

- **Doubles**: a doubles simulator with per-seat and per-position observations, a shipped pool of 2,500 open
  team sheets (`data/teams_doubles.json`), a reader that turns Showdown doubles logs into simulator games and
  row files, guessed versions of the opposing team, a table player and a live session
  (`contracts/LIVE-DOUBLES.md`, `docs/doubles-interface.md`).
- **Singles**: 0.9.0.dev18 and its fixes; pool, options and contract versions unchanged.
- **Build**: `tools/build/env.sh` has no machine default any more: set `LLVM_MINGW`, or write it into the
  ignored file `tools/build/local.env`. The laptop scripts read `LAPTOP_ROOT` and `LAPTOP_UI_USER`; the bench
  scripts that load a pcsa model read `PCSA_ROOT`.
- **Records**: local paths, battle and run names in recorded results and data files are neutral tags.

### 0.9.0.dev18

- **Belief fixes**: Liquid Voice verdicts, item facts never dropped, generated spreads for bulky fills,
  speed ties, form fallback.
- **Pivot observation fixes**: the decision block at pivot replacements (a reflected Parting Shot, a
  confusion self-hit).
- Singles only; no doubles in this build.

### 0.9.0.dev17

- **Pool: 1,385 teams** (pcsa's builds sweep of 7-9 Dec; README "Dated teams"): 490 `pcsa-ladder` teams (138
  new, 4 updated), 869 plain (five teams with incoherent sets dropped), 26 `opgg`. Defaults and weights as in
  0.9.0.dev15 (live 5, op.gg 3, plain 1).
- **Fairy Aura in the damage estimate**: the estimate behind the worlds, the observation's damage features and
  the built-in players now applies Fairy Aura (and Dark Aura) on either active Pokemon, x5448/4096 on a Fairy
  (Dark) move, x3072/4096 with Aura Break, as the engine does. Before, Mega Floette's Moonblast was estimated
  without it.
- No change to options or contract versions.

### 0.9.0.dev16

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

### 0.9.0.dev15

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

### 0.9.0.dev14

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

### 0.9.0.dev13

Weighted teams, build alternatives and brings (pcsa's request O), `lookahead@seenweight`, two options of the
deeper search with a scorer (`innerblend`, `rootmargin`/`rootmax`: off by default, SCORER.md 0.7.2), evidence
the live worlds lacked (one-sided turn order, a Choice Scarf fallback with the freed points, damage facts: on by
default), and the shipped pool updated to pcsa's latest exports with 42 broken sets repaired:

- **Weighted teams, build alternatives and brings** (pcsa's request O, as agreed 5 Dec, with the owner's
  correction that lookahead's table counts the live sightings): a team object may carry a draw `weight` (>= 0,
  default 1), members with build alternatives `{"species", "builds": [{...set..., "share"}], "confirmed"}` and
  the battles it was seen in, `brings` (format and rules: "Weighted teams, build alternatives and brings" below).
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

### 0.9.0.dev12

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

### 0.9.0.dev11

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
builds"), `tools/pools/pool_coherence.py` audits a pool.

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

Tuning (`bench/python/tune_lookahead.py`, "Tuning lookahead with a scorer" below): a harness that plays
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

### 0.9.0.dev10

The rule mask `maxswitches` (pcsa's request, 5 Dec) counts every way our active leaves the field by our own
choice or effect, not only a plain switch: a move that switched the user out (in Reg M-D U-turn, Volt Switch,
Flip Turn, Parting Shot, Chilly Reception, Shed Tail, Baton Pass), Emergency Exit and Wimp Out, and Eject Button
and Eject Pack (our own item takes us out and we choose the replacement, so they count as the same kind). A drag
(Roar, Whirlwind, Dragon Tail, Circle Throw, Red Card) or a faint's replacement is not counted; a turn our active
stays in ends the run, as before. The count is `battle::track::SideTrack::leave_run`; `switch_run` (switches by
choice alone, read by the built-in players) is unchanged, so no built-in player changes.

### 0.9.0.dev9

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

### 0.9.0.dev8

Team preview with a scorer gains `previewdraws=N` (1..8, default 1, today's preview): their worlds' builds
are drawn N times independently, each draw at 1/N of its weight, so one unlucky draw of a three's builds weighs
less (pcsa's request K). It applies to the preview only; the turn search's `worlds` are unchanged. Positions grow
N-fold (3,600 per draw by default). `contracts/SCORER.md` 0.5.2.

### 0.9.0.dev7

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

### 0.9.0.dev6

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

### 0.9.0.dev5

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

### 0.9.0.dev4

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
deeper (0.9.0.dev5: depth 1 to 4), and once per team preview (0.9.0.dev7). See "Trees and lookahead" below and
`champions_gym.scorer`. Replies answered while a scorer is set say who answered (`notes.search.answered_by`),
and the Session's status carries the scorer's `player_status`.

The Battle on rare mechanics: no Choice lock from a move used while the item does nothing (Magic Room,
Klutz); the release of a charge move that Copycat or a similar move called is not counted among the user's
own moves (it used to exclude the true build of an opposing Pokémon); Pressure PP charged against a
disguised Illusion user is given back when the disguise ends (`bench/results/2026-12-04-rare-pool.md`).

### 0.9.0.dev3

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

## Examples

Random legal actions in 64 games at once:

```python
import random
import champions_gym as cg

env = cg.BatchEnv(cg.TEAMS, 64, seed=1)  # 64 games, teams drawn from the shipped pool
rng = random.Random(1)
wins = [0, 0]
while env.games_done < 500:
    masks = env.masks()  # [64, 14]: legal actions of each game's pending decision
    env.act([rng.choice([a for a in range(cg.N_ACTIONS) if masks[g, a]]) for g in range(env.games)])
    r = env.results()  # games that ended during this act; they restart with new teams
    for g in range(env.games):
        if r.done[g] and r.winner[g] >= 0:
            wins[r.winner[g]] += 1
print(env.games_done, "games,", env.decisions, "decisions, wins by seat", wins)
```

The built-in players against each other:

```python
import champions_gym as cg

r = cg.play_games("tower", "max_damage", 2000, seed=7)
print("tower", r.wins[0], "max_damage", r.wins[1], "ties", r.ties, "truncated", r.truncated)
```

A learner against a built-in player, with one team drawn 60% of the time for the learner's seat:

```python
import champions_gym as cg

n, errors = cg.check_teams(cg.TEAMS)  # (1385, []): teams accepted, (file index, reason) for each other
w = [1.0] * n
w[0] = 1.5 * (n - 1)  # team 0 carries 60% of the weight
env = cg.BatchEnv(cg.TEAMS, 256, seed=1, team_weights=(w, [1.0] * n), agent_seat=[g % 2 for g in range(256)])
while env.games_done < 200:
    learner = env.builtin_actions("max_damage")  # stands in for the learner's actions
    env.act(learner, opponent="tower")  # games waiting on the other seat take tower's action
print(env.games_done, "games")
```

Team preview is not a decision of the model: each seat's picker answers it inside the constructor and
every `act`, so `observe_tensors`, `masks` and `act` only see turn (kind 1) and replace (kind 2)
decisions. `BatchEnv(..., picker=None)` (the default) picks three at random, seeded from the env seed, the
game and the episode (the same for any `threads`); `picker="tower"` (any built-in name, or a
`BuiltinPlayer`) uses that player's `teampreview` in Rust; a callable `picker(battle) -> [lead, b, c]`
(roster indices, the `Player.teampreview` signature, so a Player or its bound method works) is called from
Python with the seat's Battle at preview; a pair `(seat 0's, seat 1's)` mixes them. A callable that raises
(or gives picks that are not three different indices 0..5) inside `act` lets the error propagate once the
act's steps are done; the picks it made before are kept and the games still at preview are asked again at
the start of the next `act`, `observe`, `observe_tensors`, `masks`, `pending`, `legal_actions` or
`builtin_actions*`, so after catching the error the environment goes on as before. In the constructor
the error propagates and no environment is made:

```python
import champions_gym as cg

def last_three(battle):  # the seat's Battle at preview -> three roster indices, lead first
    assert battle.kind == cg.KIND_PREVIEW and len(battle.opponent_preview) == 6
    return [5, 4, 3]

env = cg.BatchEnv(cg.TEAMS, 8, seed=1, picker=(last_three, "tower"))
print(env.picker[1], set(env.pending()[1].tolist()))  # tower {1}: every game waits at a turn
```

By default (`replace_before_rows=False`) each step's rows reach the seats' Battles at once, so a replace
decision sees the turn that led to it. `BatchEnv(..., replace_before_rows=True)` is the live order: at a
replace request the seat's Battle does not yet hold the rows of that turn, as on the phone (the log is read
on turn screens only), and its rows are applied before its next turn request (`contracts/MODEL.md`
section 1). `players_run` plays in the live order unless given `--replace-after-rows`.

Teams that cannot be read are dropped with one warning and listed in `env.team_errors`
(`strict_teams=True` raises instead). `BatchEnv(..., recent=500)` keeps only the 500 most recent teams by
date and `since="2026-12-01"` those dated on or after that day ("Dated teams and builds" below). `team_weights` has one weight per team in the file, for both seats,
or two sequences: the learner's seat (`agent_seat`, per game) and the other. Each `act` still asks one seat
per game: with `opponent`, the games waiting on the learner's seat take its action and the others the
built-in player's, so the learner only needs the rows where `seat == agent_seat`.
`env.builtin_actions(name)` gives a built-in player's action for every game's pending decision (computed
in Rust on the worker threads), the same as `cg.BuiltinPlayer` asked game by game.
`env.builtin_actions(name, games=rows)` computes only the listed games (about `len(rows)/N` of the cost,
balanced by game over the workers) with the same answers as the full call, writing only those entries of
`out` (-1 at the others without `out`); `env.builtin_actions_multi(names, player)` gives game g the action
of `names[player[g]]` (-1 skips it) in one pass, as one `games=` call per name would. Built-in players keep
nothing between decisions, so a game left out of a call is as if that call had not happened; `act(...,
opponent=)` computes only the games waiting on the opponent seat. Timings:
`bench/results/2026-11-22-builtin-subset.txt`.

### Dated teams and builds

A teams file (teams.json) is a list of teams. A team is a list of six sets, or an object holding them under
`team` with where it came from:

```json
[
 [{"species": "Garchomp", ...}, ... six sets],
 {"date": "2026-12-05", "source": "pcsa-ladder", "id": "team-slug", "team": [... six sets]}
]
```

`date` is an ISO date (`2026-12-05`) or date-time (`2026-12-05T01:34:08`, a space for the `T`, seconds,
fractions and a zone allowed; compared as written, the day first); `source` and `id` are free text; `added`
(0.9.0.dev15, optional, an ISO date) is the day the team joined CG's pool, which `date` (when it was played or
posted) is not; readers ignore it. A team
written as a plain list is undated and counts as the oldest. Every reader of a pool takes both (`BatchEnv`,
`DoublesEnv`, `check_teams`, `team_problems`, the rulesets, `players_run --teams`, a `builds=` file that is a
list of teams); a bad date makes that team not accepted, with the reason. The shipped pool mixes both
(0.9.0.dev11; 0.9.0.dev13's counts): its first 874 teams are plain lists, undated (they entered CG in two commits, 2026-11-18 and
2026-12-02, dates of entry that are not when the teams were played; the 343 ladder teams among them are from
Reg M-C games of 8 Nov to 1 Dec 2026, undated one by one), then 153 dated objects, `source` `pcsa-ladder`:
Reg M-D ladder teams pcsa met on 4 and 5 Dec 2026, `id` the battle's, each member the reviewed build pcsa's
builds table gives it (per member provenance, what the battle confirmed and where the rest came from:
`data/pool-sources/pcsa-ladder-2026-12-04.md` and `-05.md`, kept out of the wheel). A tool reading the file
itself takes a team's sets as `t["team"] if isinstance(t, dict) else t`. `recent=153` (or `since="2026-12-04"`)
keeps exactly the ladder teams: `lookahead@recent=153` builds its table from them alone.

0.9.0.dev15 (7 Dec 2026, the owner): the `pcsa-ladder` teams are now pcsa's O-format export
(`network/trainer/data/seen_teams_o.json` at pcsa 429b61b): 352 teams from all 360 battles of 4-7 Dec (the 153
shipped before and 207 newer; the same six met again is one team), each member's build alternatives with
shares and `confirmed` parts, and each battle's `brings` (351 teams; one battle ended before any member past
preview was seen); `check_export.py`: all accepted, one coherence warning. Reviewers also read the on-screen
messages of final and skipped turns. Every dated team carries `added`, the day it joined CG's pool: a ladder
team the earliest of its battles' (2026-12-05 or -06 for the 153 shipped before, from git history; 2026-12-07
for the rest). Live sightings first, the owner's order (live 5, op.gg 3, the plain pool 1): `seenweight`'s
default is 5, so in lookahead's table each brought member's builds count 5 times their shares per battle on
top of the team's own count. pcsa drops `builds=` with this version, so this table is live play's. Then 26 dated objects, `source` `opgg`, `added` 2026-12-07, `"weight": 3`:
every op.gg "replica team" (https://op.gg/pokemon-champions/replica-teams, singles) posted from 2 Dec (Reg M-D)
to 7 Dec 2026 with complete sets (5 posted with sets missing moves or stat points left out), `date` the day
posted, `id` `opgg-` and op.gg's team code; a Mega form posted as such is its base species holding its stone
with the ability the pool gives that species most often (op.gg writes the Mega's), op.gg's `scolipedite` and
`staraptorite` are Scolipite and Staraptite, gender M where the species may be either (op.gg has none). The
weight 3 puts them above a plain pool team and below pcsa's live sightings (the owner's order). Scraper and
converter: `data/pool-sources/opgg-2026-12-07.md`. The pool was then 1,252 teams: 874 plain, 352 `pcsa-ladder`
(4-7 Dec), 26 `opgg` (2-7 Dec).

0.9.0.dev17 (9 Dec 2026): the `pcsa-ladder` teams are pcsa's O-format export again (`seen_teams_o.json` of
9 Dec, pcsa commit 527fd42, the builds sweep of 7-9 Dec): 490 teams, the 352 shipped before (348 unchanged, 4
with updated builds, each keeping its `added`) and 138 new (`added` 2026-12-09); per-battle records
`data/pool-sources/pcsa-ladder-2026-12-07.md` (replacing the one that stopped at 12:52 pm), `-08.md`, `-09.md`.
Five plain teams whose sets did not hold together are dropped (pcsa's sweep, 9 Dec): two with a Chesnaught
running Belly Drum and Focus Punch with no Attack points, one with a Hardy Sharpedo with 11 points in every stat,
two with a Calm Archaludon with three special attacks and no Special Attack points. The pool is 1,385 teams:
869 plain, 490 `pcsa-ladder` (4-9 Dec), 26 `opgg` (2-7 Dec).

A builds file (`lookahead@builds=FILE`) of species may date each set's sightings:

```json
{"Glimmora": [
  {"item": "Focus Sash", ..., "dates": ["2026-12-03", "2026-12-04T20:11:05"]},
  {"item": "Glimmoranite", ..., "count": 10, "dates": ["2026-12-05"]},
  {"item": "Air Balloon", ..., "count": 6, "first": "2026-11-01", "last": "2026-11-30"},
  {"item": "Focus Sash", ..., "count": 47}
]}
```

`dates` has one date per sighting; `count` then defaults to their number, and a `count` given is spread over
them (above, one sighting worth 10). `first` and `last` with `count`: that many sightings spread evenly over
the days from first to last. A set with neither has `count` undated sightings (default 1), as before.

`recent=N` keeps the N most recent teams (by date, the latest first; ties in file order; undated last) or,
in a builds file of species, the N most recent sightings over the whole file, a set's count in proportion to
its sightings kept (at least 1 when one is). `since="YYYY-MM-DD"` keeps the teams or sightings dated on or
after that day (undated ones are left out); both: `since`, then the N most recent of those. They are
arguments of `BatchEnv`, `DoublesEnv`, `play_games`, `neural.evaluate` and `check_teams`, and lookahead options
(`lookahead@recent=500`, with `builds=` too):

```python
import champions_gym as cg

n, errors, dates = cg.check_teams("my_teams.json", dates=True)
# dates: {"dated": 812, "undated": 874, "first": "2026-12-02", "last": "2026-12-05T01:34:08", "filtered": 0}
env = cg.BatchEnv("my_teams.json", 256, seed=1, recent=500)  # the 500 most recent teams
print(env.team_count, env.team_filtered, env.team_dates[:3])
```

Pool indices number the teams kept (`team_file_index` gives each one's index in the file) and
`team_weights` stay one per team in the file. A filter that leaves fewer than two teams is refused. Without
`recent` and `since` every pool and file is read as before.

Checking a dated file before it joins the pool (pcsa's `exports/cg-pool/YYYY-MM-DD.json`):
`PYTHONPATH=python python tools/pools/check_export.py FILE... [--json summary.json]` reads each file (plain
or dated teams), changes nothing, and reports the teams accepted and rejected with their reasons
(`check_teams(ruleset="regmd-singles", dates=True)` and the errors of `team_problems`), the warnings by kind
with team and set (the set coherence warnings of `env/src/coherence.rs` among them), the duplicates of the
shipped pool (a team with the same six sets in any order; the sets already in it, compared by species, item,
ability, nature, stat points and moves in any order) and teams repeated across the files, and the date range
and sources. Exit status 1 when a team is rejected. The 4 and 5 December files: 131 teams, 37 rejected, all
for the Item Clause, none a duplicate (`bench/results/2026-12-05-pool-coherence.md`).

### Weighted teams, build alternatives and brings

pcsa's request O (5 Dec 2026). A team object may carry three more fields; a file without them reads, draws
and plays exactly as before.

```json
{"date": "2026-12-04", "source": "pcsa-ladder", "id": "bellibolt-gyarados-...", "weight": 3,
 "brings": [{"battle": "b0001", "brought": [0, 5, 3], "lead": 0}],
 "team": [
  {"species": "Ninetales-Alola",
   "builds": [{"species": "Ninetales-Alola", "item": "Light Clay", ..., "share": 0.6},
              {"species": "Ninetales-Alola", "item": "Light Clay", ..., "share": 0.4}],
   "confirmed": {"moves": ["Aurora Veil", "Ice Beam"], "item": null, "ability": "Snow Warning"}},
  {"species": "Rhyperior", "item": "Assault Vest", ...},
  ... six members
 ]}
```

- `weight`: a number >= 0 (default 1). Without `team_weights` every reader that draws teams (`BatchEnv`,
  `DoublesEnv`, `play_games`, `neural.evaluate`) draws in proportion to it over the teams `recent`/`since`
  keep (filters first). `team_weights` replaces the file's weights (no product). Weight 0: kept in the pool,
  never drawn. When the weights kept are all equal the draw is uniform, the same stream as a file without them.
  Weights kept that sum to 0, or leave one team only, are refused with a message. `team_file_weights` gives
  them; CG decides them (pcsa's exports carry none).
- A member is a plain set or `{"species", "builds": [...], "confirmed": {...}}`. Each build is a full set with
  a `share` (>= 0; default 1; normalised per member; 0 kept, never drawn); a build without `species` takes the
  member's, one of another species is an error. `confirmed` (`moves`, `item`, `ability`; null or absent parts
  ignored) must be held by every build: otherwise the team is not accepted. Each game draws one build per
  member jointly: every combination whose held items are distinct (no item never clashes) is weighted by the
  product of its shares; up to 16384 such combinations are listed when the team is read and a game takes one
  by a single uniform, past that the six are redrawn by share until the items are distinct (the same
  distribution). A team with no such combination is not accepted. The draws come from the game's episode seed
  after the two teams (a team of one combination draws nothing): the same for any thread count. The pool's
  team (`TeamPool.teams`, what a built-in player's pool table reads) holds the most probable combination.
- `brings`: the battles the team was seen in: `battle` (an id), `brought` (slots 0..5 in member order, at most
  three; fewer when not all were seen) and `lead` (a slot among them, or null).

Reporting: `env.team_builds()` (int8 [games, 2, 6]: per seat the index into each member's `builds` drawn, -1 a
plain set), `env.team_ids_str()` (per game the two teams' `id`, None without one), `env.team_id_list` (per pool
index) and `env.ended_teams()` (the teams of the games that ended in the last `act`, as played: a game restarts
with new teams at once). `play_games`' `GameRecord` has `team_ids`, `team_names`, `team_builds`;
`neural.evaluate(record=True)` returns `teams` (one entry per counted game) and its `log_dir` lines carry
`team_names` and `team_builds`. `labels()` does not carry them (its layout, contracts/MODEL.md, is unchanged): a
decision's teams are those of `team_ids()`/`team_builds()` when it was asked, or of `ended_teams()` for the
decisions of a game that ended in that `act`.

`picker="observed"`: the seat brings its team as the real player did: one recorded battle drawn uniformly (a
three and its lead come as often as they were seen); that battle's three, when seen short, is completed from
the fallback's picks in their order, and when that battle's lead is null (not known) the lead is the
fallback's first pick among the three (never another battle's lead). A team without `brings` takes the
fallback's picks exactly. The fallback is seeded random picks, or a built-in player's with `"observed:NAME"`
(`picker=("observed:tower", "random")`). `play_games(..., picker=...)` takes it too.

A built-in player used as a preview picker (`picker="NAME"`, or the fallback of `"observed:NAME"`) now reads
the environment's pool with its dates and alternatives (as a built-in player reading the pool always did), not
the bare sets: so a `lookahead@recent=N` or `@since=` picker on a dated pool builds its table from the teams
those keep, where before 0.9.0.dev13 it ignored the dates (a different, now correct, table). On an undated
pool, or without `recent`/`since`, the table is as before.

A member lists at most 127 builds (its drawn index is an int8); more is an error.

`check_teams(path, details=True)` adds `{"weighted", "alternatives", "brings"}`; `team_problems` and
`tools/data/check_team.py` check each build as a set ("SPECIES build K: ..."), its species (`build species`),
the `confirmed` parts (`confirmed`, an error) and Item Clause over the combinations; `tools/pools/check_export.py`
reports them with the counts.

lookahead's table and `seenweight`: drawn from the pool in use (or the shipped pool), a team counts once: a
plain member as before, a member with builds each build at its share. A team whose `source` is `pcsa-ladder`
adds, per battle in its `brings`, `seenweight` (default 5 since 0.9.0.dev15, 1 before) times each brought
member's build shares (a plain set: W x 1); members never brought add nothing, and a ladder team without
`brings` counts once. When a weight is not whole the counts are the weights x 1000. With `builds=` the file
is the table, as before (a builds file that is a list of O-format teams counts each once, builds at their
shares, its brings ignored) and `seenweight` is ignored. Since 0.9.0.dev15 a team's `weight` is its own
count in the table too (a weight-3 team's sets count 3 times; its sightings, if any, on top; weight 0: its
sightings only). Notes
`table` gain `seenweight` (null with `builds=`) and `seen` (brought members counted).

### Oracle observation and `opp_sets`

The observation has two fills of one layout (`contracts/MODEL.md` sections 2 and 10). The player's view
knows only what was shown: every float that is unknown, or worked out from something unknown, is -1 (the
opponent's stats, so every damage value, KO flag, incoming hit, speed relation and turn-order flag; their
moves' real type and priority until their ability is shown; chance to hit and effectiveness until the
abilities and items they read are shown; their grounded flag until their item and ability are; in the
field, the opposing trap, their Mega left and the turns left of weather, terrain and screens while the
item or ability they read is not shown), unknown ids are 0, and a brought opponent not yet seen is an
empty row (all 0). `cg.FEATURES[id].missing` says which features can be -1.

For training (a critic, a teacher, stage 2 of a two-stage model): `env.observe_tensors(oracle=mask)` (`mask`
True, bool[N] for each game's pending seat, or bool[N, 2] by seat), `Game.tensors(seat, oracle=True)` and
`cg.game_tensors(games, seats, oracle=True or bool[N])` observe the chosen seats with the opponent's three
brought sets as the truth: their rows 3..5 (their active, then the seen ones, then the unseen ones, each in
preview order) hold the set's moves (revealed ones in their slots, the rest in the empty slots, as
`opp_true_moves`), item, ability and stats from the nature and stat points; every -1 is filled; damage,
speed and turn order use the true stats; `opp_prior` is exact. What the Battle has shown always wins (a
used-up or knocked-off item, Trace, a Mega form's ability). HP (a whole percent), status, boosts,
volatiles, the field (but for its -1 columns), the last turn and `mask` stay the Battle's. Nothing is kept: later observations, built-in
players, Game views and restore are untouched. A Game from `game_from_battle` does not know the opposing
team and raises CGError.

`opp_sets=` gives the same fill from the caller's sets instead of the game's truth (stage 1's prediction,
or a heuristic's guess: stage 2 takes a build from any source, contracts/MODEL.md section 10, and scores
with two heads of 14, ours and the opponent's predicted action):
`cg.OppSets(slot, moves, item, ability, nature, points)` arrays indexed by their token row (index 0 = row 3),
with a leading N in a batch (`cg.new_opp_sets(N)` makes empty ones, slot -1 = the player's view;
`cg.NATURES` gives the nature order). Revealed facts always win; an illegal value, or one that contradicts
what was shown, falls back (revealed moves only, the item shown or none, the ability shown or the
species' first, neutral nature, no points) and is counted in `env.last_opp_sets_fallbacks` (int32[N]);
the exact rules, with the Illusion, calling-move and moved-item exceptions, are in `contracts/MODEL.md`
section 10. The labels' `opp_true_*` have the same form, and fed back they give exactly the oracle arrays,
except `opp_prior` (with `oracle=True` it is the engine's options; with `opp_sets` it is worked out from the
Battle and the sets, and never rules out a choice the game allows):

```python
import champions_gym as cg

ahead, env = (cg.BatchEnv(cg.TEAMS, 16, seed=3) for _ in range(2))  # twins: same seed, same actions
fed = same = fallbacks = 0
for _ in range(50):
    seats = env.pending()[0].tolist()
    oracle = env.observe_tensors(oracle=True).rows.copy()
    acts = ahead.builtin_actions("tower")
    ahead.act(acts)  # one step ahead: its labels are the truth of env's pending decisions
    lab = ahead.labels()
    t = env.observe_tensors(opp_sets=lab.opp_sets(seats))  # games without a label get the player's view
    for g in range(16):
        if lab.valid[g, seats[g]] and not lab.refused[g, seats[g]]:
            fed += 1
            same += bool((t.rows[g] == oracle[g]).all())
    fallbacks += int(env.last_opp_sets_fallbacks.sum())
    env.act(acts)
print(fed, "decisions fed their true sets,", same, "equal to the oracle,", fallbacks, "fallbacks")
```

Cost of the oracle (0.7 layout, one thread, `obs_speed`): about 2.8 µs per Battle for the player's fill and
9.2 µs with the truth (`bench/results/2026-12-01-w3-obs-speed.jsonl`).

### Trees and lookahead

`env.snapshot(g)` and `env.fork(g, seed)` copy one game into a `cg.Game`: both seats choose together
(`Game.step(a0, a1)`, None for a seat with no decision, `Game.masks()` the State's legal actions),
`Game.outcomes(a0, a1)` enumerates every outcome of a step with its probability and forced path
(`Game.step_forced`), and `Game.sample(a0, a1, n, seed)` draws `n` outcomes with the engine's
probabilities when enumeration is too large (weight 1/n per draw, equal States merged). `Game.readout()`
gives the State's HP fractions, faints, statuses and active slots of both sides.

With `views=True` the Game also carries each seat's Battle: `Game.battle(seat)` and `Game.tensors(seat)`
are what `BatchEnv` would show that seat had it played the same actions with the same random outcomes
(the env's `replace_before_rows` order included; on a fresh fork exactly `observe_tensors` for the
pending seat). A seat with no open request (not deciding, locked, already answered, the game over) shows
its Battle as it last saw it with `kind == cg.KIND_NONE`, decision -1 and an empty mask. Forks, steps and
outcome children keep the views at no cost; the rows are emitted the first time a view is read.
`cg.game_tensors(games, seats, out=None, threads=1)` writes many Games' observations into one [N, ...]
batch. Views cost a copy of both Battles (a few microseconds) at `env.fork`, so they are asked for.

`env.restore(slot, game, seed)` puts a copy of `env.snapshot(g, views=True)` (not stepped since; it can be
restored again, into any number of slots) back into the batch as an ordinary game, waiting on its pending
turn or replace decision, its luck from then on drawn from `seed` alone (as `game.fork(seed)`), so the same
snapshot and seed give the same game in any slot for any `threads`. Both Battles, decision ids, the label
records, `team_ids` and `agent_seat` come with it; no preview is asked and no start reported; its turn
count and step cap count from the original game's first turn, and `results()` reports it once, under the
slot's episode number, before the slot restarts as usual. It goes only into a slot whose game has not
started (just ended, as `results()` shows, or a new environment), from an environment with the same rule,
team mode, `replace_before_rows` and teams; anything else raises CGError. About 2 microseconds (10 from
another environment, whose teams are compared); the snapshot with views costs about 1.5 more for it.

```python
import champions_gym as cg

env = cg.BatchEnv(cg.TEAMS, 64, seed=1)
saved = []
while env.games_done < 200:
    env.act(env.builtin_actions("tower"))
    kind = env.pending()[1].tolist()
    if kind[0] == cg.KIND_TURN and len(saved) < 8:
        saved.append(env.snapshot(0, views=True))
    for g, done in enumerate(env.results().done.tolist()):
        if done and saved:
            env.restore(g, saved[g % len(saved)], seed=g)  # another continuation of a saved position
```

A Game can also start from a live battle: `Session.game(opponent)` (or `cg.game_from_battle(battle,
opponent)`) builds the engine State from the Session's Battle at its open request plus the caller's
guesses for the opponent's three brought (unseen moves, item, ability, nature, stat points). CG only
checks the guesses (learnset, ability, Mega Stone, stat point limits, nothing the Battle revealed is
contradicted) and returns the ones it could not use with the reason; `cg.env.UNKNOWN` lists what the
Battle cannot tell and the rule used. Our seat's views are the live Battle, continued with the rows of
each step; the opponent's Battle is not known.

```python
import champions_gym as cg

def lookahead(session, opponent, a1_choices, n=50):
    """Mean HP fraction we keep after one turn, per our action, against a guessed opponent action set."""
    game, rejected = session.game(opponent)        # opponent: [{"slot": 2, "moves": [...], ...}, ...]
    mine = [a for a in range(cg.N_TURN_ACTIONS) if game.battle(0).mask[a]]
    value = {}
    for a0 in mine:
        total = 0.0
        for a1 in a1_choices:
            for o in game.sample(a0, a1, n, seed=1).outcomes:
                total += o.p * sum(o.game.readout().hp[0]) / 3
        value[a0] = total / len(a1_choices)
    return value
```

## Built-in players

`cg.BUILTIN_PLAYERS` lists them; each name works in `cg.builtin_player(name)`, `cg.play_games(name, ...)`,
`env.builtin_actions(name)`, `env.act(..., opponent=name)` and `players_run --a/--b name`. Each sees only its
own Battle; unknown opposing stats, items, abilities and moves follow one fixed rule (neutral nature, no stat
points, no item, revealed moves and abilities only), with no build catalogs except a static table counted
from a team pool where an option asks for one (`sets=pool`, `lookahead@worlds=N`).

| Name | What it does |
|---|---|
| `random` | uniform over the legal actions |
| `max_damage` | the move with the highest damage estimate; switches only when forced |
| `tower` | the Battle Tower trainer AI: KOs (priority first), then a random pick among sensible moves |
| `best_matchup_max_damage` | max damage, plus a voluntary switch out of a really bad type and speed matchup |
| `disciplined` | max damage plus switching, anti-setup, recovery and "ahead: attack only" rules |
| `endgame` | disciplined until both sides have two or fewer left, then a 1v1 duel chain picks stay, switch or send |
| `pilot_encore`, `pilot_weather`, `pilot_hazard`, `pilot_priority` | tower plus one signature rule taken 85% of the time when it applies; bring their gimmick members first |
| `pilot_stall`, `pilot_pivot`, `pilot_sweeper`, `pilot_substitute`, `pilot_status`, `pilot_screens`, `pilot_trickroom` | a common core (free KOs, no Pokémon thrown away, no move that does nothing, Protect only with a reason, an endgame search) then a style playbook taken with probability `p_style`, then tower; team preview by style role |
| `lookahead` | a search of `depth` turns (default 2, in at least 5 worlds: guesses of the opponent's three and their builds, one per possible three at least) on an engine State built from its Battle: every legal action (a move both plain and with Mega Evolution when both are legal) against every opposing action, outcomes sampled, each line scored by its rewards (Pokémon standing and their HP, the game's result); keeps the action whose worst replies are best, as the worlds' weighted mean (`worlds`, `brings`). Preview: the three with the best worst-case matchup |

`lookahead` builds the State from complete opposing builds (0.9.0.dev6): in every world each opposing Pokémon
has four moves (fewer only when its species has fewer legal moves), an item, an ability, a nature and stat
points, none against what it revealed: a build of the table, one matched by function (`movefix`), or one the
fill makes from the table's usage of the species and public species data (its placeholders: a STAB move per
type and one coverage move); see 0.9.0.dev6 above. A position is worth,
per side, for each Pokémon not fainted, its HP fraction plus a standing value 10 x (share + (1 - share) x
sqrt(HP fraction)), ours less theirs, and +100 or -100 once the game is won or lost; unshown opposing
Pokémon stand at full HP. A turn's reward is the change of that value over the turn; a line scores the sum
of its rewards, a gain at turn t multiplied by discount^(t-1), a loss in full, and then, unless the game is
over, less what our active would lose to the opposing active's strongest attack next turn (the shared damage
estimate on the line's last State, times its accuracy). Options follow the name after `@`, separated by
commas (`lookahead@depth=3,width=3,discount=0.8,worlds=3`):

| Option | Range (default) | What it does |
|---|---|---|
| `depth` | 1..6 (2) | turns searched; deeper, the best `width` actions of the one-turn search, each against its `width` worst replies, are searched again one turn shorter from each drawn position (one draw per pair), recursively. With a scorer: 1..4 (1), see `rootkeep` to `budget_ms` and SCORER.md section 2.1 |
| `width` | 1..11 (3) | actions, and replies of each, searched deeper |
| `samples` | 1..16 (4) | outcome draws per pair of actions at the first turn |
| `replies` | 1..11 (2) | worst opposing replies averaged (1: maximin) |
| `share` | 0..1 (0.25) | part of the standing value lost only at the faint (1: 10 per Pokémon standing, whatever its HP); with a scorer used only by the pruning's guard and fallback ranking (depth 3 and up) |
| `discount` | above 0 to 1 (0.9) | factor per turn on gains; 1 scores the last position less the first |
| `onehit` | 0, 1 (1) | the strongest next hit taken at the end of each line |
| `worlds` | 1..64 (5) | 1: one world, every build the caller does not give made by the fill above, the unseen brought Pokémon the lowest unseen preview indices and no opposing switch to one it has not shown; N: the search runs in max(N, possible threes) worlds, at least one per possible three (those entered plus a choice of unseen preview members: 10 once only the lead is out, 4 after a second, 1 after the third), the rest shared by the threes' weights (`brings`); in each world a build for each opposing Pokémon whose build is unknown, from the builds that agree with what it revealed (moves, item, ability, Mega; a form the table has no builds of, such as Vivillon-Pokeball, takes its base species' builds when its stats, types and abilities are the same, from 9 Dec 2026), in proportion to count and stratified over the worlds (a build's share of the worlds' weight is its count share within about one world's weight), no item another of theirs holds, had or was drawn (`clause`); any number of Mega Stone holders, of which the engine lets one Mega Evolve per side (after their first, the others keep their stones in their base forms; `theirmega` weights the worlds by their holders); when none agrees with the revealed moves, those that agree by function (`movefix`); a species with none gets the fill's complete build. The opponent switches only to those that have entered (`unseen`). Action scores are the worlds' weighted mean. A world keeps its builds through a battle (drawn from the battle's key, see below) until a reveal or check excludes one, or an opposing Pokémon enters (the draws are made again over the worlds left). The search notes give each opposing Pokémon's item shares across the worlds next to the table's (`item_shares`) |
| `brings` | a file path without commas (none) | bring rates weighting the possible threes: a JSON object of species id to a rate 0..1 (`{"garchomp": 0.8, "rotomwash": 0.35}`); a three weighs the product of rate for its unseen members and 1 - rate for the unseen ones left out, normalised; a species missing from the file has 0.5. Without it all threes weigh the same. Needs `worlds` 2 or more |
| `builds` | a file path without commas (none) | the table `worlds` draws from: a JSON object of species names, each a list of sets in teams.json's format with an optional `count` (`{"Garchomp": [{"count": 12, "item": "Choice Scarf", "ability": "Rough Skin", "moves": [...], "nature": "Jolly", "evs": {...}}]}`) and dates (`dates`, or `first` and `last`: "Dated teams and builds" below), or a plain teams.json (each distinct set counted by how often it appears). Counts are followed as written, large ones included. Without it: the pool in use (`players_run --teams`, `BatchEnv`, `play_games(teams=)`), else the shipped pool (a live Session). Needs `worlds` 2 or more |
| `recent` | 1..100000000 (none) | the table keeps only the N most recent teams (the pool in use, the shipped pool, a builds file that is a list of teams) or sightings (a builds file of species, over the whole file), by date, the latest first, ties in file order, undated last; a set's count in proportion to its sightings kept |
| `seenweight` | 0..1000 (5) | the live sightings in the table of the pool in use or the shipped pool: each `pcsa-ladder` team adds, per battle in its `brings`, this many times each brought member's build shares on top of its own count (README "Weighted teams, build alternatives and brings"); 0: none. Ignored with `builds` |
| `since` | `YYYY-MM-DD` (none) | the table keeps only the teams or sightings dated on or after that day (undated ones are left out); with `recent`, the N most recent of those. A builds file left with no build is refused; the notes' `table` says what was kept |
| `unseen` | 0, 1 (0) | with `worlds` 2 or more: 0, the opponent in the search switches only to those that have entered (its forced replacement still offers the unseen ones when nothing else is left, as with one world); 1, to any member of its world. Why 0: with the built-in reward replies are judged by the worst ones, and an unseen full-HP switch-in in every world made the player 3 to 4 points weaker against three built-in opponents; `unseen=1` remains for callers whose scoring weighs replies by likelihood |
| `onemega` | 0, 1 (0) | team preview: only threes with exactly one Mega Stone holder (our set's item is a Mega Stone of its species) are compared, when our team has one and such a three exists; with no opposing preview shown, max damage's picks are adjusted the same way |
| `theirmega` | 0..1 (0.3) | with `worlds` 2 or more, in the turn search and at team preview with a scorer: a world whose three does not hold exactly one Mega Stone holder (a member that Mega Evolved, or whose item shown, else whose drawn build, is a Mega Stone of its species, as `onemega` tests ours) weighs W times as much, the worlds' weights renormalised to their sum; 0 leaves those worlds out unless none would be left; nothing changes when no world, or every world, holds exactly one. A weight, not a mask: of pcsa's 121 Reg M-D battles with all three of theirs seen, their three held one holder in 80%, none in 15%, two in 5% (pcsa request P). The default 0.3 was fitted on those battles (7 Dec 2026): best log-likelihood of the real three at W = 0.45 (95% interval 0.24 to 0.79), flat within 1 nat from 0.30 to 0.65, 0.26 with the holders known; W = 0 would have ruled out 11 of the 121 real threes. At team preview W acts on the weighted mean only: the worst term counts every world kept in full, whatever its weight (so 0, which leaves them out, is a different rule from a small W), and with `previewms` the lightest worlds are the first not built. The builds are drawn first, so below 1 the worlds' item shares (`item_shares`) no longer follow the table's counts for a species seen with and without its stone, and the effective bring rates no longer follow `brings`; the weight acts on the builds drawn, so when a stone build is rare the few worlds that drew it take the weight; a world weighted down costs the search as much as another. Below 1 each world of `notes.search` (turns and team preview) gains `holders` and `theirmega` (true: weighted; false: only renormalised; null: the rule did not act on its worlds), and the rule count `theirmega` counts the decisions searched in worlds and the team previews with a scorer where it acted. 1 is off (`worlds::THEIRMEGA_DEFAULT` holds the default); not with `worlds` 1, whose single world and per-three fill are unchanged (0.9.0.dev14) |
| `lead` | species ids joined by `+` (none) | team preview: the first listed species (as brought, so a Mega by its base species) that is among the three chosen leads; the three are unchanged. An unknown id is refused |
| `theirlead` | species ids joined by `+`, or `none` (`grimmsnarl+ninetales+ninetalesalola`) | team preview with a scorer, their side (the owner's rule of 7 Dec 2026): when one of their six (as shown at preview) is listed, their worlds keep only the (world, lead) entries led by a listed species present (any of them when several are), the rest left out; nothing changes when none is listed among their six, or when it would leave nothing. Applied before `previewmega`; the turn search is not changed. Notes `theirlead` (`{"leads", "removed"}`, null when it removed nothing), rule count `theirlead`. `none`: off. An unknown id is refused (0.9.0.dev14) |
| `previewmega` | 0, 1 (1) | team preview with a scorer, their side (the owner's rule of 7 Dec 2026): their (world, lead) entries whose three holds no Mega Stone holder (as `theirmega` counts them) are left out, unless that would leave nothing; threes with two or more stay. With `previewdraws` every draw, with `worlds` 1 the fill's threes too. The weights kept are not renormalised (the weighted mean divides by their sum); the worst term sees only the entries kept. Notes `previewmega` (entries removed, null when none), rule count `previewmega` (0.9.0.dev14) |
| `seed` | any (0) | mixed into the draws |
| `fill` | 1, 2 (2) | the placeholders the fill tries after the species' moves in the table: 2 a STAB move per type and a coverage move, 1 without the coverage move; either way the fill completes four moves |
| `megaonly` | 0, 1 (0) | 0: with Mega Evolution offered, each move is searched both plain and with Mega Evolution (an exact tie goes to the Mega one); 1: at the first turn the Mega variants only (the rule before 0.9.0.dev2) |
| `checks` | 0, 1 (1) | with worlds: builds are also excluded by what the battle showed without a reveal (`battle/src/facts.rs`), recorded only while the battle has had no gap, unread row or anomaly (from the first one on, nothing for the rest of the battle); 0 turns every evidence check off; when no build passes every fact, the fewest facts that leave one are dropped and named in `notes.search` (`dropped`), except the item-effect facts (`leftovers`, `life_orb`, `rocky_helmet`, `sitrus_berry`, `focus_sash`), which are never dropped: the build is drawn as usual and its item replaced by one that agrees with every fact, as Item Clause does (`replaced`, its `why` the fact) (9 Dec 2026; before, facts were dropped in bit order until a build passed, item-effect ones too) |
| `choice_lock` | 0, 1 (1) | it chose two different moves in one stay: no Choice item (a Klutz build passes); overrides `checks` in any order |
| `entry` | 0, 1 (1) | it came in without the announcement its ability or item would make then (Intimidate, Pressure, Mold Breaker, Slow Start, Supreme Overlord, Frisk, the weather and Grassy or Psychic terrain setters, Air Balloon, Grassy or Psychic Seed), where the engine writes it and the phone's log carries it; overrides `checks` |
| `leftovers` | 0, 1 (1) | it ended a turn on the field below full HP with no Leftovers row: no Leftovers (a Klutz build passes; silent under Magic Room, Heal Block, an ability change, when it fainted or entered late); overrides `checks` |
| `life_orb` | 0, 1 (1) | its damaging move hit ours with no Life Orb row after it: no Life Orb (Magic Guard and Klutz builds pass, Sheer Force on a move with a secondary effect; silent for status moves, Struggle, a called move whose row names its caller, a hit into our Substitute, a user that fainted, a Red Card row, Magic Room); overrides `checks` |
| `rocky_helmet` | 0, 1 (1) | our contact move hit it with no Rocky Helmet row: no Rocky Helmet (a Klutz build passes; silent when either fainted, with Long Reach or Magic Guard on ours, a hit into a Substitute); overrides `checks` |
| `berry` | 0, 1 (1) | it was on the field from one action row (or the turn's start) to the next action row or the turn's end and ended it at 48% HP or less (above 0, its HP known) with no Sitrus Berry row: no Sitrus Berry (a Klutz build passes; silent when it left, fainted or entered in that span, with our Unnerve or As One on the field, Heal Block, Embargo or Magic Room, an ability change or Transform, its item shown or gone); overrides `checks` (0.9.0.dev11) |
| `sash` | 0, 1 (1) | our damaging move's first HP row took it from surely full HP (no HP lost row of it in the battle) to 0 and it fainted with no Focus Sash row: no Focus Sash (a Klutz build passes; only a critical hit, effectiveness, hit count or our own ability and type rows may come before that row, so a multi-hit move's first hit must be the KO; silent for called moves, Struggle, future moves, under Magic Room or Embargo, a hit into a Substitute); overrides `checks` (0.9.0.dev11) |
| `speed` | 0, 1 (1) | turn order against speed: it moved first while every speed the build can have there is below ours, or second while every one is above (`battle/src/speed.rs`); a tie never excludes alone: a build that explains a fact only by a speed tie has its share of the draws halved per such fact, and when every build has three or more ties all won (or all lost), the ties count as a contradiction (`speedfix` repairs the Speed) (9 Dec 2026); recorded only when both sides' first action is a plain move of the same priority, and never under Trick Room, Encore that turn, a Quick Claw or Quick Draw row, Transform, a possible Illusion, after Speed Swap, with an order-changing ability or item on our side, a Mega Evolution that turn from an order-changing ability (Stall, Prankster, ...: the order was fixed before it), a status a silent Natural Cure may have ended (0.9.0.dev13), or after any gap, unread row or anomaly in the battle; overrides `checks` |
| `speedfix` | 0, 1 (1) | with `speed`: when every build that passes the other tests fails the speed facts, the build drawn gets the nearest nature and Speed points that fit them (item, ability and moves kept; points taken from stats its moves do not use), marked `repaired` in `notes.search`; when nothing fits, the speed facts are dropped and named in `dropped`; overrides `checks` |
| `speed_one` | 0, 1 (1) | with `speed`: one-sided turn-order facts too: their first action was a plain move and ours, whose recorded choice was a plain move of the same priority, was stopped before acting (it fainted in their move's rows, or flinched, was fully paralysed, asleep, frozen or infatuated after their move row): they were faster. The same silences as `speed`; none when a row of ours corrected our recorded choice that turn (rule 31), and none unless every move of ours has at least their move's priority (a stopped turn shows no move of ours, so a mis-recorded choice cannot be put right: whatever we chose then either moved first, which its row would show, or tied); "we KO'd them first" gives nothing. Kept apart from the two-sided facts (two per Pokemon). Overrides `checks` (0.9.0.dev13) |
| `scarf` | 0, 1 (1) | with `speedfix`: when no nature and points fit the speed facts, a build drawn whose item was not shown, with four damaging moves, of a species the table shows with a Choice item, and with no Choice Scarf known on another of theirs (Item Clause), is given a Choice Scarf (then repaired by nature and points if still needed) before the speed facts are dropped; `notes.search` member `repaired` gains `item_before` and `item`. Overrides `checks` (0.9.0.dev13) |
| `speedhp` | 0, 1 (1) | with `speedfix`: the points a repair frees (fewer Speed points than before) go to HP, then Def, then SpD (32 at most each), so the build keeps its total. Overrides `checks` (0.9.0.dev13) |
| `damage` | 0, 1 (1) | damage facts (`battle/src/facts_damage.rs`, `env/src/damage.rs`): each damaging hit between the actives (its first HP row; ours exact, theirs in percent within one point) with its context (forms, types, stages, abilities and items shown, status, HP, screens including Aurora Veil, weather, terrain, Gravity, Wonder and Magic Room), the newest four per Pokemon; a candidate build that cannot deal or take it by CG's damage estimate over the whole roll range has its count in the draws multiplied by 0.05 per hit it fails (a KO or an endured hit is a lower bound). No verdict for a critical hit, moves with power rules the estimate does not follow, abilities and items it does not follow (Parental Bond, Disguise, the Ruin abilities, Protosynthesis, Champions' Aura Guard, Eviolite, ...; from 9 Dec 2026 an attacker's ability that acts on some hits only where it acts: Liquid Voice on a sound move not already Water, Steely Spirit on a Steel move, Fire Mane on a Fire move, Electromorphosis and Wind Power on an Electric one, Piercing Drill on a contact move, Merciless into a poisoned target; Sniper, Battery, Power Spot, Plus and Minus nowhere, as they change no singles hit without a crit), Mold Breaker (the target's ability left out), a target whose last move was Glaive Rush, that roosted that turn, is charging a two-turn move or Minimized, types set by a row, a pinch ability near its threshold, Knock Off into an item that does not act, raised evasion against a move that doubles on Minimize, our Pokemon in a Mega form whose nature and points were not read, a status a silent Natural Cure may have ended; nothing recorded while an Illusion is possible. When no candidate that passes the other checks explains every hit, `dropped` names `damage` (the factor still counts the hits each fails). Overrides `checks` (0.9.0.dev13) |
| `damage_hard` | 0, 1 (0) | with `damage`: a build that fails a damage fact is excluded (`reasons.damage`) instead of down-weighted, while another passes them all. Not touched by `checks` (0.9.0.dev13) |
| `movefix` | 0, 1 (1) | when no build of the table agrees with the revealed moves: 1, the builds that agree by function (a damaging move for a damaging move of its type, a non-damaging move for a non-damaging one; each revealed move in its own slot of that function, the rest kept; item, ability and Mega must agree), marked `build: "matched"` with the swaps in `movefix` in `notes.search`; 0, the fill's complete build instead (never an incomplete one). Not touched by `checks` |
| `clause` | 0, 1 (1) | Item Clause without exception, in every world: no member holds an item another of theirs holds or had (shown, used up, knocked off, its Mega Stone) while items cannot have changed hands (its holder holds it in every world; once items may have moved, that part is dropped when it leaves nothing, as before), nor one a teammate drew in that world (always: the draws are the team as brought); when every build that passes the checks breaks it, the build drawn keeps its moves, ability (unless only its Mega form has it), nature and points and its item is replaced by the fill's next choice that agrees with the evidence and speed facts (a speed repair is made again for the new item; when none fits, the speed facts are dropped) (`notes.search` member `replaced`); 0, the rule of 0.9.0.dev9 to dev10 (dropped when it leaves nothing). Not touched by `checks` (0.9.0.dev11) |
| `blend` | 0..1 (0.8) | with a scorer: the share of an action's score taken from its values weighted by the opponent's odds; the rest is its worst value |
| `innerblend` | 0..1 (`blend`) | with a scorer at depth 2 and up: the blend of the values backed up below the root (the second turn on: each position of ours searched further, and the opponent's replacements in its lines); the root keeps `blend`. Above `blend` it keeps the root's caution without applying the worst-case term again at every turn; it changes no position asked, so it costs nothing (SCORER.md 0.7.2 section 2.1 step 6; 0.9.0.dev13) |
| `rewardmix` | 0..1 (0.1) | with a scorer: the share W of the built-in reward in each line end's value, (1 − W) × the scorer's value + W × f(R), R the line's built-in reward from the root (`share`, `discount`, `onehit`), f(R) = mid + half × tanh(R / `rewardscale`) on the scorer's scale; 0: the scorer's value alone (as before bit for bit), 1: the reward alone on the scorer's tree; the notes then carry `score_scorer` and `score_reward` (contracts/SCORER.md section 2.1 step 6) |
| `rewardscale` | above 0 to 1000 (11) | with `rewardmix` above 0: the reward that maps to tanh(1) of the scorer's half range (11: one full Pokémon) |
| `rootkeep` | 1..11 (3) | with a scorer at depth 3 and up: the root actions searched deeper, the best by their one-turn score; only they can be chosen (the others keep their one-turn score in `notes.search`, for information: it is not compared with the deeper scores) |
| `rootmargin` | 0..1000 (0) | with a scorer where the root is pruned: besides the best `rootkeep`, every root action whose one-turn score is within this of the best one-turn score (on the scorer's scale) is searched deeper too and can be chosen, the best first, up to `rootmax` in all; `notes.search` counts them (`root_margin_added`); 0: the best `rootkeep` alone (SCORER.md 0.7.2 section 2.1 step 5; 0.9.0.dev13) |
| `rootmax` | 1..11 (6) | with `rootmargin`: at most this many root actions searched deeper in all (never fewer than `rootkeep`) |
| `keeptheirs` | 1..14 (3) | with a scorer at depth 3 and up: at most this many opposing choices kept at each position searched further, likeliest first by that position's odds ... |
| `mass` | above 0 to 1 (0.9) | ... until their odds reach this share; plus, per action of ours kept, its worst reply by the built-in reward one step ahead (the guard, which uses `share`) |
| `keepours` | 1..11 (2) | with a scorer at depth 3 and up: our actions kept at each position below the root, the best by the scorer's odds of our actions (`ours`); without them, by the built-in one-turn worst case |
| `keepswitches` | 0, 1 (0) | with a scorer, at every pruned position (depth 3 and up, depth 2's level 2 when the budget prunes it; the root included): every switch of the opponent is kept besides the replies `keeptheirs`, `mass` and the guard keep, each with its own odds in the blend; 0: switches pruned as moves (the search before SCORER.md 0.7); costs about 2.8 times the positions at depth 3 with pcsa's options (3.3 at depth 4); the default 1 of 0.9.0.dev11 is 0 again from 0.9.0.dev12, until tuning shows it helps |
| `keepourswitches` | 0, 1 (0) | with a scorer, at pruned positions below the root: our switches are kept besides our `keepours` best actions |
| `memory_mb` | 0..1048576 (`CG_LOOKAHEAD_MEMORY_MB` when set, else 4096) | with a scorer: the memory a decision's turn search may take, in MiB, its scorer's calls included (the scorer's `memory_per_position`, else 160 KiB a position for a Python scorer): estimated before each call and checked while a level is built, a level that would not fit is pruned (depth 2) or dropped as the time budget does, a first call that would not fit leaves out its lowest-weight worlds; `notes.search.budget` says so (`cut_reason` "memory"), `scorer_memory` counts it; team preview and its playouts are not covered (SCORER.md 0.7.1 section 2.1 step 10); 0 no limit (0.9.0.dev12) |
| `threads` | 1..64 (`CG_LOOKAHEAD_THREADS` when set, else the machine's threads less one, at most 8) | with a scorer: threads building the turn search's positions, the worlds side by side (the same search on any number); 1 builds on the calling thread; pass 1 (or set `CG_LOOKAHEAD_THREADS=1`) when many players run side by side, as in a tuning sweep |
| `cache` | 0, 1 (0) | with a scorer: 1, a position reached again in a world within one call of a decision, on the same line of `between` positions (`prev`) and from the same parent, is asked once and searched once (the same scores; fewer positions, `notes.search.cache`); for scorers that read only the arrays and the windows (history, `prev`, `parent`), not a position's per-line fields (`ours`, `our_action`, ...) |
| `budget_ms` | 0..3600000 (7000) | with a scorer: a decision's time limit, kept by predicting the scorer's time from its earlier calls (per position and per call) with a margin (a tenth, at least 100 ms, at most half): a turn predicted not to fit is not searched (depth 2 first prunes its second turn as depth 3 does), the first call is always made, and `notes.search.budget` says what was cut (SCORER.md 0.5.1 section 2.1 step 7); 7000 is for live play: pass 50 to 200 in training and simulation; 0 no limit, the only setting that makes a deeper search repeatable for a seed (with a budget the depth reached depends on the machine) |
| `previewscorer` | 0, 1 (1) | with a scorer: 1, team preview by the scorer (every three and lead of ours against every three and lead of theirs at our first turn request, one call, the `blend` rule; SCORER.md section 2.2); 0, the matchup preview, as without a scorer |
| `previewms` | 0..3600000 (5000) | with a scorer at team preview: past this many ms building the positions, no further world is added (the heaviest are built first) and the scorer is asked about those built; 0 no limit (the only setting that makes the preview repeatable whatever the machine's speed). Live, keep it below the controller's preview deadline less the scorer's time on 3,600 positions. With `previewplayouts=1` it bounds the whole preview, the scorer's time included (SCORER.md section 2.3 step 6; pcsa: 25000) |
| `previewdraws` | 1..8 (1) | with a scorer and `worlds` 2 or more, at team preview: independent build draws of their worlds, each at 1/N of its weight (positions grow N-fold; turns are not affected; SCORER.md section 2.2 step 6a) |
| `previewplayouts` | 0, 1 (0) | with a scorer at team preview: 1, after the one-call preview our options are played out against their worlds by the scorer's odds on both sides (no search; one call per playout turn for every playout in flight), with successive halving of our options within `previewms`, and chosen by the `blend` rule over the results (SCORER.md section 2.3); 0, the one-call preview alone |
| `previewturns` | 1..200 (40) | with `previewplayouts=1`: a playout is cut after this many turns and takes the scorer's value of its position |
| `rowsfirst` | 0, 1 (0) | with a scorer: the order in which the environment shows a replace request, for the replace requests inside a searched line: 0 before its turn's rows (the live order, `BatchEnv(replace_before_rows=True)`, `players_run`), 1 after them (`BatchEnv`'s default `replace_before_rows=False`, so also `play_games`) |
| `rules` | 0, 1 (0) | 1: every rule mask below, the limits at 3 and `mirrors=primarina`; a single rule's option overrides it, in any order (`lookahead@rules=1,maxsame=4`) |
| `maxsame` | 0..255 (0) | the same move of the same Pokémon used this many turns in a row against the same opposing Pokémon is closed while another move is open and that Pokémon is still in (0: no limit) |
| `maxswitches` | 0..255 (0) | after our active has left the field by our own choice or effect this many turns in a row, switching is closed while a move is open: a switch by choice, a move that switched the user out (in Reg M-D U-turn, Volt Switch, Flip Turn, Parting Shot, Chilly Reception, Shed Tail, Baton Pass), Emergency Exit or Wimp Out, Eject Button or Eject Pack; a drag or a faint's replacement is not counted (`track.leave_run`) |
| `maxboosts` | 0..255 (0) | after this many setup moves by the same Pokémon in a row, its setup moves are closed |
| `maxheals` | 0..255 (0) | after this many recovery moves (a status move that heals or drains) by the same Pokémon in a row, they are closed |
| `nonull` | 0, 1 (0) | closes damaging moves that do nothing to their active: no damage by the estimate (type chart, shown ability, known item), a Ground move into a Levitate that is shown or the form's only ability, an Air Balloon or Magnet Rise, a priority move into Psychic Terrain on a grounded foe |
| `noboostko` | 0, 1 (0) | closes setup, other than moves raising only Defense, Sp. Def or evasion, while their active's best shown move (fixed roll x accuracy x hits) takes our current HP |
| `nofailstatus` | 0, 1 (0) | closes status moves that cannot land: type and ability immunities (shown or the form's only ability), a Pokémon already statused, Safeguard, Misty or Electric Terrain, a Substitute, Leech Seed or Yawn already on it, Good as Gold, Prankster into Dark |
| `noredundant` | 0, 1 (0) | closes hazards at their maximum on their side, a weather move whose weather (or a strong weather) is up, a terrain move whose terrain is up |
| `nodoubleprotect` | 0, 1 (0) | closes Protect, Detect, King's Shield, Spiky Shield and Baneful Bunker when the same Pokémon used one last turn |
| `nowasted` | 0, 1 (0) | closes recovery at full HP, setup whose every raised stat is at +6, Belly Drum at half HP or less, Substitute behind a Substitute or at a quarter HP or less |
| `mirrors` | species joined by `+` (none) | when our active and theirs show the same listed form, our status moves are closed; an unknown species is refused |

The table is static (no belief updated from play). The draws are stable instead of remembered: they are a
function of the battle's key (`Battle.key`, from the `battle` tag of `battle_start`, so a live battle
restarted from its messages keeps it; in training the tag carries the game's seed), the `seed` option, the
worlds (their threes and draw numbers) and the table. Per opposing Pokémon its worlds are laid on [0, 1) by
weight (in an order of their own) and its builds by count, grouped by item; a world takes the build under the
middle of its length, and when that build fails a check, the place inside that build's interval is read on
[0, 1) again, until one passes. So a build's share of the worlds' weight is its count share among the builds
that pass, within about one world's weight (0.9.0.dev8 and before ran an exponential race per world, whose
shares could stray far with a few worlds). A world's id is `c<three preview indices>-d<draw>-r<builds passed over>` (then `-s` and four hex digits after a
speed repair, `-m` and four after a function match): it changes exactly when a reveal
replaces one of its builds. In a live Session each reply `lookahead` answers carries its search in
`notes.search` (worlds with their builds and weights, the opponent's choices, the one-turn matrix, the scores;
contracts/LIVE.md section 3). How the default resolves: plain `lookahead` is
`depth=2,worlds=5`; `sets=pool` or `sets=fixed` (below) given, or `oracle=1`, selects one world unless `worlds` is
also given (`lookahead@sets=pool` is depth 2 with the single most common build; `worlds` 2 or more given with
`sets=pool` is refused); `oracle=1` uses the true builds, one world, where the caller has them. The former
one-turn search is `lookahead@depth=1,worlds=1`. A bad option is refused with the option and what it takes. It is deterministic for a seed. In a
live Session: `Session(player="lookahead@builds=C:/data/builds.json")` or
`Session(player="lookahead", player_args={"builds": "C:/data/builds.json"})` (`brings` the same way); without a file, plain `lookahead` draws
from the shipped pool's builds. Time per decision on
one thread, on the shipped pool (`bench/results/2026-12-02-lookahead-speed.txt`): 0.37 ms at depth 1, 1.9 ms at
depth 2, 10 ms at depth 3, 0.3 s at depth 5 (one world). With worlds, at least one per possible three (10
while only their lead is out): the default takes about 23 ms, `worlds=10` 31 ms and `worlds=20` 61 ms at
depth 2 (`bench/results/2026-12-03-lookahead-worlds.md`). Results against tower and max damage:
`bench/results/2026-12-02-lookahead-tables.txt` (before worlds per three) and `2026-12-03-lookahead-worlds.md`.

A caller's scorer can replace the built-in reward (`contracts/SCORER.md`; `champions_gym.scorer.ScorerPlayer`
in Python, `Session(player="lookahead", player_args={"scorer": "module:attr", "scorer_args": {...}})` live,
`LookaheadPlayer::with_scorer` in Rust): one turn deep by default, every pending replacement played on to our
next turn request; per world the history the scorer asks for, the root and every leaf go to the scorer in one
batch as MODEL.md arrays with the world's builds as the opponent's sets; it returns a value per position and the
odds of the opponent's 14 actions; an action's score in a world is `blend` (default 0.8) x its values weighted
by the root's odds + the rest x its worst value (`bench/results/2026-12-04-lookahead-scorer.md`). With
`depth` 2 to 4 the leaves that are positions of ours are searched further the same way, one call per level,
each with its own odds; depth 2 unpruned, from depth 3 pruned by `rootkeep`, `keeptheirs`, `mass`, a
worst-reply guard, `keepswitches` (every opposing switch kept, off by default since 0.9.0.dev12) and `keepours` (with the
scorer's optional odds of our own actions), built on `threads` threads with an optional transposition cache (`cache`;
SCORER.md 0.7), and `budget_ms`
(default 7000 for live play: pass 50 to 200 in simulation, 0 for a repeatable search) bounds the time
(SCORER.md section 2.1; cost in `bench/results/2026-12-04-scorer-depth.md`). With a scorer the team preview
is the scorer's too (0.9.0.dev7, SCORER.md section 2.2): every three and lead of ours against every three and
lead of theirs (weighted by `brings`, builds as the search draws them), each pairing our first turn request,
one call, the same `blend`; `previewms` bounds its building, `previewscorer=0` keeps the matchup preview, and
its reply carries `notes.search` with `"preview": true`. `previewplayouts=1` then plays the options out to the
end of the game with the scorer as both sides' policy and keeps the better half round by round within
`previewms` (SCORER.md section 2.3).

Rule masks (`rules=1` and the single rules above, `env/src/masks.rs`; all off by default): at a turn request
the actions they close are not searched and cannot be chosen; when the search fails and the fallback (max
damage) answers with a closed action, max damage's best open action is played. Only the root is masked: our
later turns and the opponent's choices inside the search are not. Only turn requests are masked; a rule closes
its actions only while another action stays open (`maxsame`: another move); a move and its Mega copy close
together. The rules read the player's own Battle and keep nothing: the runs (`maxsame`, `maxboosts`,
`maxheals`) are counters in the Battle's `track`, kept by the builder from the turns' records (a move by a
Pokémon counts, a switch by choice ends them, a turn our side did not act in and a replacement after a faint
leave them), and `maxswitches` reads `track.leave_run`, so they are the same in training, live and after a
restart. Each rule counts the decisions it closed something at in the player's rule counts (`mask_same_move`,
`mask_null_move`, ...), and `notes.search` lists the closed actions (`closed`: `{action, rule}`).
`cg.rule_mask(battle, kind=None, options="rules=1")` gives the open actions and the closed ones for any
Battle. Where these rules differ from the same rules read from observation features: the runs count what
the game shows a Pokémon did, not the choices made (a turn it could not act in, by paralysis, flinch or sleep,
leaves a run; the later turns of a locked or charging move count), and a Pokémon is its team index, so Mega
Evolution does not start a new run; Protect twice reads the last turn's record, so a Protect chosen but not
used does not count; their best hit and the damage of our moves are `players::estimate` on the Battle's view
of the two actives (their shown moves only), and the mirror rule compares the forms the Battle shows.

The style pilots (`env/src/style/`: the core in `mod.rs`, the shared reads in `look.rs`, one playbook per
file) take options after `@`: `pilot_stall@p_style=1.0,endgame=0,samples=2,seed=7,sets=fixed,oracle=1`
(`p_style` 0..1, default 0.9; `endgame` 0 off, 1 or 2 turns of `lookahead`'s search when both sides have two
or fewer left, default 2; `samples` draws per pair in that search, default 4; `seed`; `sets`, `oracle` below).
The endgame search is their only costly part: 0.6 to 1.8 ms per decision on average with `endgame=2`
(depending on the style and on `sets`), under 0.012 ms with `endgame=0`; `lookahead` takes about 0.36 ms
and `lookahead@depth=2` 2.3 ms (`bench/results/2026-11-22-pilots-speed.txt`, run under its former name `lookahead2`). Building a pool's usage table takes
0.4 ms for 430 teams and 1 ms for 2,310, once per pool. Pools that fit them:
`bench/data/pools/pilot_<style>.json` (picked from `tools/rig/data/teams.json` by `tools/pools/style_pools.py`).
`pilots_audit --a pilot_stall --b tower --games 2000` counts how often each rule fires and checks what the
rules promise; `--log FILE --log-games 5` writes games as readable text.

Two options work on every built-in name (`sets::Derived`, `env/src/sets.rs`): the Player reads a filled-in
copy of its Battle; what may be chosen still comes from the real Battle.
- `sets=pool`: the opponent's unrevealed moves (to four), item, ability, nature and stat points come from a
  usage table counted from the team pool in use, per species: its most common moves and its most common
  build. What the Battle has revealed always wins, and a revealed item or ability that differs from the
  common build drops it (a Mega form's own ability, shown since it Mega Evolved, is not the one it was
  brought with and drops nothing). Species the pool lacks keep the fixed rule. The table is static per pool (no
  belief updated from play) and built at run time from the pool `players_run --teams`, `BatchEnv`
  (`builtin_actions`, `act(opponent=)`) or `play_games(teams=)` uses; without a pool (a bare
  `builtin_player`, a live Session) the shipped pool's table is used. Default for the style pilots, off for
  every other name.
- `oracle=1`: the opponent's true brought sets (the game's truth, as `observe_tensors(oracle=...)` reveals
  them), where the caller has the truth: `players_run`, `builtin_actions`, `act(opponent=)`, and
  `play_games` and `BuiltinPlayer` on a `BatchEnv` Battle. Training only. Where there is no truth (a live
  Session, a Battle built by hand, `Game` views) it falls back silently to `sets`. Off by default.

Their rules, thresholds and sources are in each module's header under `players/src/` and `env/src/lookahead.rs`. Team pools that fit the
pilots are in `bench/data/pools/pilot_<style>.json` (converted with `tools/pools/showdown_to_cg.py`);
`players_run --teams-a FILE` gives player A its own pool.

A Player of your own subclasses `cg.Player` and implements `teampreview(battle)` (three roster indices,
lead first) and `choose_move(battle)` (an action 0..10 from `battle.legal_actions()`); `play_games`
accepts it in place of a name. `env.observe_tensors()` returns every game's observation for its pending
seat and `env.labels()` the labels of the decisions the last `act` completed; both are described in
`contracts/MODEL.md` and in the docstrings of `champions_gym.obs` and `champions_gym.env`.

The action space has 14 actions for every decision, the same for both players (`cg.N_ACTIONS`): 0-3 a
move, 4-7 the same move with Mega Evolution, 8-10 a switch to the first, second or third pick (rows 0-2 of
the observation; the active one is never legal), 11-13 never legal. Team preview is not an action: it is
`teampreview` (a Player) or the env's `picker`. A seat locked into a move, charging, recharging or left
with Struggle only is not asked.

## Doubles

`cg.DoublesEnv(teams=None, games=N, seed=0, threads=1, max_steps=1000, ruleset="regmd-doubles", per_seat=False,
picker=None)` runs N
doubles games of Regulation M-D (Showdown `[Gen 9 Champions] VGC 2026 Reg M-D`: bring 4 of 6, two leads,
level 50, one Mega Evolution per side; `teams` None: `cg.DOUBLES_TEAMS`, 2,500 legal doubles teams of 256 species,
all open team sheets from Showdown's M-D doubles games with stat points chosen by `tools/pools/showdown_sheets.py`;
the rig keeps its own 300 generated teams for engine checks), with the same guarantees as `BatchEnv`: one pending decision per game,
seeded, the same games for any thread count, a finished game reported by `results()` and restarted from the pool.

The built-in tower player against max damage, with the observation a model would read
(`docs/examples/doubles_quickstart.py`):

```python
import champions_gym as cg

env = cg.DoublesEnv(games=256, seed=1, threads=4)  # ruleset "regmd-doubles", the shipped 2,500-team pool
wins = done = 0
while done < 1000:
    seat, kind, pos = env.pending()  # who is asked: seat, 0 preview / 1 turn / 2 replace, 0 left / 1 right
    masks = env.masks()  # [256, 90] legal actions of each pending decision
    obs = env.observe()  # what a model would read (contracts/MODEL-DOUBLES.md)
    tower, max_damage = env.builtin_actions("tower"), env.builtin_actions("max_damage")
    actions = [tower[g] if seat[g] == 0 else max_damage[g] for g in range(env.games)]
    assert all(masks[g, actions[g]] for g in range(env.games))
    env.act(actions)
    r = env.results()  # games that ended in this act; they restart with new teams
    for g in range(env.games):
        if r.done[g]:
            done += 1
            wins += r.winner[g] == 0
print("tower vs max_damage: %d games, tower won %.1f%%" % (done, 100.0 * wins / done))
```

**Ruleset.** `ruleset` is a built-in name (`regmd-doubles`, compiled into the package) or the path of a ruleset
file; None only reads the teams. The pool's teams are checked against it (legal species, moves, items and
abilities, learnsets, clauses, stat points); a team that fails is dropped and listed in `team_errors`
(`strict_teams=True` refuses the pool instead), and battles start under its PP changes. A singles ruleset is
refused. A new regulation arrives as data: its ruleset file is generated from the Showdown format and passed
by path (or compiled in); `data/rulesets/README.md` ("How a new regulation is added") lists the steps and what
still needs work by hand (new effects, overrides other than PP).

**Decisions and masks.**

- `pending()` gives (seat, kind, position): kind 0 preview, 1 turn, 2 replace; position 0 left, 1 right. A
  seat with two Pokémon to command is asked twice in a row, left first; seat 0's positions come before seat
  1's. A position with nothing to decide (fainted with no replacement, locked into a move or recharging,
  the one choice a replace leaves) is filled by the environment.
- `masks()` is bool[N, 90]. Turn and replace use 45 actions: `m * 5 + t` move slot m at target t (t = 0..4:
  locations -2, -1, 0, +1, +2), 20..39 the same with Mega Evolution, 40..43 switch to brought slot 0..3, 44
  pass; Struggle or a move outside the slots (recharge) is action 2. Preview uses all 90:
  `lead_pair * 6 + back_pair` (`cg.doubles_preview_picks`, `cg.doubles_preview_action`,
  `cg.doubles_describe_action`). The second position's mask already excludes the same switch target, a
  second Mega and a wrong number of switches. Masks follow Showdown's request: a hidden trap or Imprison is
  offered, then refused, and the seat is asked again (`counters()['refusals']`).
- `results()` adds `stop` to the singles fields: why a truncated game stopped (step cap, or an engine panic,
  error or effect not implemented, which end the game instead of the environment; `counters()['problems']`).
- `view(g, seat)` is what that seat knows, as a dict: its own side in full; the opponent's six species, the
  Pokémon seen, their moves, items and abilities as far as the game has shown them, form, HP percent,
  status, boosts, shown volatiles and positions; field, side and slot conditions with the turn they were
  seen to start; what each Pokémon did last turn. No belief tracking; unknown opposing stats use the fixed
  rule. `cg.doubles_twin_check()` checks it against twins that differ only in what the seat was not shown.

**Observation.** `observe()` gives every pending decision's observation as fixed-shape arrays, defined by
its own contract, `contracts/MODEL-DOUBLES.md` (separate from the singles `MODEL.md`): Pokémon rows in
roster order, ids, field, positions, last turn, the decision with the left position's choice when the right
one is asked (as the engine plays it: a locked move at its slot, recharge as pass), and per-action damage
estimates and move facts for the 45 turn actions. `cg.doubles_obs_spec()` names every column and gives the
contract version. `labels()` gives the decision each `act` answered and whether the game refused it. An
opposing Illusion user is shown as the Pokémon it imitates.

**Built-in players** (`builtin_actions(name, seed=None)`, `cg.DOUBLES_BUILTIN_PLAYERS`), each from its seat's
view only:

- `random`: uniform over the mask.
- `max_damage`: per position the move and target with the highest estimated damage on the foes, with the
  doubles screen and spread modifiers; never a damaging move at its ally; Mega when offered; replacement by
  strongest attack; preview the four with the highest summed scores, the two best leading.
- `tower`: rules in order after the singles tower (`players/src/doubles/tower.rs`, DT-1..DT-15): Fake Out on
  the first turn out, Protect against expected lethal hits, KOs counting the partner's chosen damage, speed
  control, redirection, Helping Hand, Wide / Quick Guard, support, status and setup at high HP, else the best
  attack by expected damage share; preview and replacements by matchup.

Measured with `doubles_run` (20,000 games each, seats alternated): tower beats max_damage 57–58% and random
99%; max_damage beats random 96%.

**Snapshots.** `snapshot(g)` and `fork(g, seed)` copy a game at its pending decision (any kind, a seat's
half-made choice included) as a `cg.DoublesSnapshot`; `restore(slot, game, seed=None)` puts it into a slot
whose game has not started, of this or another environment with the same settings and teams. With `seed`
None a snapshot plays on exactly as the original game given the same actions; a seed draws all luck from
then on from it.

**Per-seat mode.** Everything above describes the default per-position mode. `per_seat=True` selects the
per-seat mode of `docs/doubles-interface.md` (the interface the doubles network is built against):

- One decision per seat. `pending()` gives (seat, kind): kind 1 turn or 2 replace, never 0. The action is a
  pair `left * 45 + right`, 0..2024, of the two positions' single actions above (`cg.doubles_pair(left,
  right)`, `cg.doubles_unpair(pair)`). The legal pairs come from the engine's true options: nothing is
  offered and then refused (`counters()['refusals']` stays 0). A seat is asked only when it has two or more
  legal pairs; a seat with one is filled, and a step in which no seat has a choice is played without asking.
  `legal_actions(g)` and `DoublesSnapshot.legal_actions()` give pair numbers; `builtin_actions(name)` gives
  each pending seat's pair.
- Team preview is answered by the environment: `picker` is a built-in player's name for both seats, or a pair
  of names (seat 0, seat 1); None means `"random"`. A game's first decision is on turn 1, and a game that ends
  before any decision is asked is counted in `counters()['unasked']` (and `'games'`) while the slot draws the
  next one. `picker` without `per_seat=True` is refused.
- `observe()` and `masks()` are per-position only and raise `CGError` here; the per-seat observation is
  `observe_open()` and the legal pairs `legal_actions(g)`. `labels()` gives the decision id answered (counted
  per game from 0) and refused 0.
- `observe_open(seat=None, out=None, threads=None)` gives the open (perfect-information) observation of
  `contracts/MODEL-DOUBLES-OPEN.md` (interface D2) as a `cg.DoublesOpenObs` of [N, ...] arrays: both team
  sheets in full, of the other side's four only those that have stood on the field, `context` (turn, replace
  at the end of a turn, replace in the middle of one), `actions` for both own positions and the seat's
  `pair_mask` [45, 45], with the batch entries `seat, kind, slot, episode, decision, turn, pending,
  has_decision`. `seat` None is each game's pending seat; 0 or 1 that seat in every game, pending or not
  (`pending` 0). `out` from `cg.new_doubles_open_obs(N)` is written into. The same for any thread count; the
  call changes nothing in the environment. `cg.doubles_open_spec()` gives the arrays, columns, id columns,
  vocabularies, type and volatile orders and their `hash`; `cg.doubles_open_check(obs)` checks a batch
  against the contract and raises `CGError` naming the first array that fails.
  `snapshot`, `fork` and `restore` work as above; a save restores only into an environment of its own mode,
  in per-seat mode into a slot whose game has not been acted on since it started.
- `doubles_run --per-seat [--picker own|random]` plays the built-in players in this mode (`own`: each player
  answers its own seat's preview; two environments with the same seed, A in seat 0 in one and in seat 1 in the
  other). `doubles_seat_check --games N --seed S` plays random legal pairs, checks every seat decision's 2,025
  pairs against the engine, and compares each game with the per-position mode fed the same picks and actions.
  A game kept after its end (`set_keep_end`) gives `kind` 255 and zeros. After a `CGError` the contents of
  `out` are undefined.
  `doubles_open_twin --games N --seed S` plays each game beside three twins whose unseen back members of the
  other side are exchanged for ones it did not bring (both back slots, or one of them), and compares the
  checked seat's open observation at every decision until an exchanged member is seen; it also answers
  seat 0 with up to six legal pairs and compares seat 1's observation, and edits the other side's queued
  moves in a copy. Which members have entered it records itself from the rows played; every open view and
  observation must show exactly those as brought.
- `doubles_collect_speed` (Rust) and `bench/python/doubles_collect_speed.py` time a training collection with
  no network: each step `observe_open` of every game's pending seat into reused arrays, a random legal pair per
  game drawn from `pair_mask` (the same seeded draw in both, so both play the same games), `act` and
  `results()`. Each cell prints one `key=value` line (asked decisions, games per second, seconds for 9,000
  games, time per decision and share of each section, bytes written, peak working set, machine load);
  `--sweep` runs a grid of games in flight and threads within `--max-minutes`. The Python tool's `--variant
  copy` adds a store's copy of every array and `gather` also the asked games' rows gathered for a network.
  The sections tile the counted loop by construction, so their shares add up to one by design; the draw runs
  on one thread and is the tool's own cost.
- `DoublesEnv.expand(pairs0, pairs1, seed)` (per-seat mode, `docs/doubles-interface.md` section 6.1) plays a
  table of candidate pairs: int32 [N, K0] and [N, K1], -1 padding, a row all -1 skips the game. Each (i, j)
  of a game at a turn becomes a cell of a `DoublesCells`, numbered by game, then i, then j: a copy of the game
  with the turn played with both pairs, stopped at its next asked decision (a replace, or the next turn) or
  finished. All cells of a game share the luck `doubles_cell_seed(seed, slot, episode, decision)` of the
  game's `observe_open` entries; a cell numbers its decisions as the game would have. The cells have
  `origin`, `done`, `winner`, `pending()`, `observe_open` (a finished cell all zero with `kind` 255), `act`
  (answer replaces; -1 leaves a cell as it is) and `expand` one level deeper. The environment is unchanged;
  everything is checked before anything is played; the cells' memory is limited to 4 GiB a call. The cells
  are played on the environment's worker threads, the same cells for any thread count.
  `doubles_expand_check --games N --seed S` plays random games and expands every third turn decision with
  random candidate lists; it compares every cell with the same turn played by hand (the per-seat calls) and
  its first step with the bare engine, plays depth 2 the same way, and prints decisions by numbering case,
  cells by how they stopped and mismatches (exit 1 on any). `doubles_expand_speed` times the copy, the play
  and one seat's observation per cell for K x K tables (K = 4, 8, 16) and depth 2, with the bytes per cell.

**Exactness.** The doubles rules were checked against Showdown by replaying recorded Showdown battles with
every random event forced to Showdown's draw: 4,637 doubles battles replay identically (200 ladder-team and
400 doubles-pool battles, 37 scripted scenarios, held-out batches of 1,000, 1,000 and 2,000 battles), as
`tools/rig/results/doubles-heldout.md` records. Five sets (1,637 battles) are kept, compressed, in
`tools/rig/data/doubles/`; the rest are made again by the commands in that file. To rerun the kept sets:
`python tools/rig/doubles_unpack.py` (unpacks them into `target/`), then `cargo test --offline --release
--workspace` (the tape test replays them) or `./target/release/rig_doubles.exe target/doubles-<set> --quiet`
for one set. Exactness is claimed only for what the tapes cover.

**Not in doubles.**

- No doubles phone or live play: the `Battle`, live session and LIVE contract are singles only.
- No lookahead, trees, pilots or game views for doubles.
- No opponent labels in the doubles observation (the singles `opp_action`, `opp_prior` and truth labels).
- Effects that had no legal holder in Reg M-C, when the tapes were recorded, are written after Showdown but not
  checked by any tape: Costar, Propeller Tail, Storm Drain, Dancer, Lunar Dance, Eject Pack. Reg M-D gives Costar
  (Flamigo) and Storm Drain (Tatsugiri) legal holders.

`./target/release/doubles_run.exe --a max_damage --b random --games 20000 --threads 16` prints a one-line
summary (win rates by seat, turns, truncations by cause, refusals, battles/s, decisions/s); `--ruleset NAME|PATH|none`
(default `regmd-doubles`) as in Python; `--per-seat [--picker own|random]` plays the per-seat mode.

## Tests

```
source tools/build/env.sh
cargo test --offline --release --workspace
for t in python/tests/*.py; do PYTHONPATH=python "/c/Program Files/Python312/python.exe" $t; done
```

The Python tests also run under pytest and need no numpy. Against an installed wheel, run them from a
virtual environment without `PYTHONPATH`. They include 100,000 random decisions all inside the legal
mask, same seed giving the same games for any thread count, and enumerated outcomes summing to one.

Longer checks (the built-in players with every Battle checked against the engine's state; numbers are
printed as counters that must be zero):

```
./target/release/players_run.exe --a tower --b max_damage --games 20000 --seed 5512 --threads 8 --cap 300
```

## Speed

Measured on 18 Nov 2026 on an Intel i9-14900HX with 4,096 games in one `BatchEnv`, through Python:

| Threads | Decisions/s without observations | Decisions/s with observations |
|---|---|---|
| 1 | 81,000 | 41,000 |
| 24 | 484,000 | 353,000 |

## Tuning lookahead with a scorer

`bench/python/tune_lookahead.py` plays `lookahead` option strings against each other in simulation with one
scorer for both (by default pcsa's network, read from a pcsa checkout), so `depth`, `blend`, `rootkeep`,
`keeptheirs`, `mass`, `keepours`, `keepswitches`, `worlds` and `budget_ms` can be chosen by measured strength. Each team pair is
played twice, seats and teams swapped, with one battle seed; every config of a sweep plays the same pairs. One
JSON line per game is appended to `--out` (a rerun skips finished games), and a summary table (A's score with a
95% interval over the pairs, ms per decision per side, decisions past the scaled live timeout, fallbacks, the
depth reached and the budget's cuts) goes to `<out>.summary.md` and `.summary.json`:

```
PY=/c/path/to/pcsa/.venv/Scripts/python.exe        # torch; used read-only
bash tools/build/python-ext.sh $PY                          # this repo's extension for that interpreter
export PYTHONPATH="python;C:/path/to/pcsa/src"
$PY bench/python/tune_lookahead.py compare --a pcsa+depth=2 --b pcsa --anchors --pairs 200 --budgets 4000 --out bench/results/d2.jsonl
$PY bench/python/tune_lookahead.py sweep --grid "blend=0.2,0.8;keeptheirs=2,4" --baseline pcsa --pairs 200 --budgets 4000 --out bench/results/sweep.jsonl
$PY bench/python/tune_lookahead.py summary --out bench/results/sweep.jsonl
```

`pcsa` is pcsa's live player with the harness's `budget_ms` (`--budgets`, a list plays each budget),
`previewplayouts=0` and `previewms` (`--previewms`, 1500); `pcsa+K=V,...` changes options; `tower`, `plain`
(lookahead without a scorer) and `builtin:NAME` are anchors. `--teams pcsa` uses pcsa's teams file,
`--pcsa-files` pcsa's `builds=`/`brings=` files, `--scorer material` CG's toy scorer (no torch). It runs
`--workers` processes (default 2) of `--torch-threads` (default 1) at below-normal priority: running it while
pcsa plays live slows pcsa down. Every scorer player it builds gets `threads=1` (and the workers
`CG_LOOKAHEAD_THREADS=1`): players run side by side must not build their positions on several threads each
(`contracts/SCORER.md` 0.7). A small budget reaches less depth than live play (results may not transfer);
the measured cost and the tuning plan are in bench/results/2026-12-05-tuning.md.

`rewardmix` (0.9.0.dev15) is tuned the same way, e.g. `sweep --grid "rewardmix=0,0.1,0.2,0.3"`: it adds no
position, so the budget reaches the same depth at every W, and only the values change (from depth 3 also which
root actions are searched deeper). Each decision's notes say which part decided (`score_scorer` and
`score_reward` per action); a W that helps in replays of pcsa's losses should still be checked here against
W = 0, since the reward alone is known to err (README "0.9.0.dev15").

## Live play

`champions_gym.live.Session` plays a live battle for a phone controller (`contracts/LIVE.md`): it takes the
controller's messages in order, builds the Battle with the same Builder as training, and answers team
preview with picks and each decision request with an order. Every argument is a keyword a config can pass:
`player` is a built-in name (`champions_gym.live.builtin_names()`: the eighteen of `cg.BUILTIN_PLAYERS`), a `"module:attr"` path to a class or
factory (called with `player_args`, a dict), or any object with `choose_move(battle)` and optionally
`teampreview(battle)` (three roster indices; it gets the same `Battle` as `cg.Player`); an unknown player
fails when the Session is made. A preview request goes to the player first: a built-in player answers
with its own `teampreview`; another Player's `teampreview(battle)` is asked, and the Session's `fallback`
built-in player (default "tower"; `fallback=None`: the first three roster indices) answers only when the
Player has no `teampreview`, raises in it, or returns picks that are not three different indices 0..5 (the
failure is listed in `anomalies`). `seed`
seeds the built-in players; `log_dir` keeps every message and reply as JSON lines per battle,
closed at `battle_end`. It never raises on bad input: it answers `{"error": ...}`. After a restart the
controller sends the battle again with the picks in `battle_start.picks` and each answered request marked
with the order the game took (`"played"`): the Player is not asked again (LIVE.md section 2, "Restart").
A Session may be made on one thread and used from any other, one call at a time; calls from several
threads at once wait for each other (a lock held for the whole call). `BatchEnv` may also be used from any
thread, one call at a time; a call while another thread's call is under way raises `RuntimeError`. Every
picks or order reply carries `notes.anomalies` and `notes.corrections` (running counts), an order `lookahead`
answered after a search also `notes.search` (what the search saw, LIVE.md section 3), and the message
`{"type": "status"}` is answered with what the Session holds (`Session.status()`; LIVE.md section 3), in
process or over stdin and stdout.

```python
import json
from champions_gym.live import Session

s = Session(player="tower")    # or Session(player="mypkg.net:NetPlayer", player_args={"ckpt": "a.pt"})
for line in open("python/tests/data/live-phone-battle.jsonl", encoding="utf-8"):  # one recorded phone battle
    reply = s.handle(json.loads(line))
    if reply: print(reply.get("picks") or reply["order"])
```

As a separate process: `python -m champions_gym.live --player tower [--player-args JSON] [--seed N]
[--log-dir D]` reads one message per line on stdin and writes one reply line per input line on stdout
(`null` when there is none).

## Neural player

`champions_gym.neural` puts a model behind the Player interface: the model supplies a small policy
(`decide(arrays, slots, battles)` returning scores over the 14 actions, or 11, an `info` dict naming the contract and
layout it was trained on, optionally `reset(slots)` and `observe(arrays, slots, actions)` for a model with
memory), and CG's shell does the rest: the arrays of
`cg.tensors(battle)`, the legal mask, argmax or seeded sampling, a built-in fallback when the policy fails or
is too slow, scores reused after a refused choice, a check of `info` against this build when the player is
made, a warm-up, and a JSON-lines decision log (`<log_dir>/<battle tag>.neural.jsonl`). Under a Session it
is told when a battle starts, is resent or ends, and is shown every request answered without asking it, so
a model with memory answers the same after a restart; replies carry `notes.model` (fallback, ms, reused) and
the `status` answer `player_status` (LIVE.md 0.9). The controller selects it with `player:
"champions_gym.neural:load"` and `player_args: {policy: "pkg.mod:Factory", checkpoint: ..., device: "cpu"}`.
`champions_gym.neural.evaluate(policy, opponent="tower", games=2000)` plays the same choice code over a
`BatchEnv`. Team preview is never the model's: a NeuralPlayer's `teampreview` gives its fallback player's
picks, and `evaluate` uses the env's picker. Neither needs numpy or torch; the policy may. Protocol, guarantees, log format and the checklist
before a model plays on the phone: `docs/neural-player.md`; an adapter for pcsa-former:
`docs/examples/pcsa_former_policy.py`.

## Contracts

- `contracts/MODEL.md`: the observation, the action space and the labels: everything a model needs.
- `contracts/LIVE.md`: the battle-log events a Battle is built from, in training (emitted by the engine)
  and live (from a phone controller).
- `contracts/SCORER.md`: what `lookahead` asks a caller's scorer and what the scorer returns.
- `contracts/MODEL-DOUBLES.md`, `contracts/MODEL-DOUBLES-OPEN.md`: the doubles observations, per position and
  per seat (open).

## Layout

| Path | What |
|---|---|
| `engine/` | Rust: the rules, the battle state, the outcome source, the generated data tables |
| `battle/` | Rust: the Battle and its builder from events; legal actions from a Battle |
| `emit/` | Rust: turns the engine's log rows into each seat's events |
| `players/` | Rust: the scripted built-in players (random, max damage, tower and the seven ports) |
| `obs/` | Rust: the observation and the learnset table |
| `env/` | Rust: the batched environment, labels, outcome enumeration, team pool; the `lookahead` player and the by-name registry of every built-in (`env/src/builtin.rs`) |
| `bindings/` | Rust + pyo3: the `_cg` extension |
| `python/champions_gym/` | the Python package; `data/teams.json` is the shipped singles pool of 1385 teams (legal in M-D: 869 undated, Reg M-C ladder teams, then teams for M-D's new Pokémon adapted from published doubles team sheets, a published rental team and ladder opponent teams whose members never seen in battle carry builds of their species drawn in proportion to how often each was seen; then 490 dated Reg M-D ladder teams of 4-9 Dec 2026 from pcsa with build alternatives and brings, and 26 dated op.gg teams of 2-7 Dec 2026 at weight 3, their provenance in `data/pool-sources/`); `data/teams_doubles.json` the shipped doubles pool of 2,500 open team sheets |
| `python/tests/` | Python tests |
| `bench/` | benchmarks and long checks, with recorded results |
| `rig/`, `tools/` | development only: the Showdown comparison rig, data generators, build scripts |
| `data/` | generated game data and the pinned Showdown commit |
| `contracts/` | the model and live contracts |
| `docs/`, `gaps/` | investigation notes and the register of rule differences (development evidence) |
| `PROJECT.md` | the project's goals, decisions and status |
