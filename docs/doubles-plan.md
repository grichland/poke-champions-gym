# Plan: a doubles network player

Status 7 Dec 2026: **approved by the owner, nothing built.** Champions Gym is at 0.9.0.dev16. The decisions in
section 2 are the owner's answers of 6 and 7 Dec; choices marked *proposed* are mine and can still be changed. Numbers marked
*estimate* are not measured. The plan and the interface file were reviewed on 7 Dec by four independent readers
(facts, engine, Showdown data, the network side's chair); their corrections are in. Later the same day the owner
changed five points (preview, the Showdown ingestor, the Pokémon the network sees, the probability cap, the
table); those are in too.

## 1. Goal and scope

A neural network that plays Regulation M-D doubles (bring 4 of 6, two on the field), trained and judged in
Champions Gym and then played on the ladder.

In scope:

- Champions Gym: what the network needs from the doubles gym (decisions per seat, a perfect-information
  observation, an ingestor that turns Showdown replays into simulator games, speed), and later what ladder play
  needs (guessed builds, a doubles live session, a table of our choices against theirs).
- The network, its trainer and the player built on them, in the pcda repository (the doubles agent, outside this
  repository).
- Built-in doubles players: `tower` and `max_damage` only, both left as they are. `random` stays for tests.

Out of scope: reading doubles from the phone screen (someone else's work), a doubles `lookahead`, pilots, new
scripted players, tuning the tower.

### 1.1 Who owns what

Three repositories (owner, 6 Dec):

| Repository | Role | Holds |
|---|---|---|
| Champions Gym | The engine | The rules, the gym, following a battle from events, the Showdown ingestor, guessed builds, playing positions in bulk. No network code, no PyTorch |
| pcda | The doubles agent: what pcsa is for singles | The network, its training, the forward pass, the table of likeliest pairs and its solve, the final choice; later also the doubles screen reading and tapping |
| pcsa | The singles agent | Unchanged by this plan |

The network is built first, in the folder `pcda-modeling`, and moves into pcda once that repository exists (as
`pcsa-modeling` moved into pcsa). Where this plan says "in pcda" for Part B, the work starts in `pcda-modeling`.

Champions Gym offers general calls (step, copy, play these combinations, observe) and never asks for a value: the
agent drives the loop and calls the engine for positions. This differs from singles, where the engine's search
calls the agent's network through `contracts/SCORER.md`.

## 2. Decisions

| Id | Question | Decision |
|---|---|---|
| DP-Q1 | What the network is for | The simulator and the ladder. The screen reader is not part of this plan |
| DP-Q2 | Perfect information | Both team sheets in full: all six builds on both sides (moves, item, ability, nature, stat points), exact HP and PP. Hidden: the other seat's choice for the current turn, and which of their unseen members they brought (DP-Q35) |
| DP-Q3 | The two Pokémon's moves | One table of pairs: one pass per seat scores every legal pair (left action × right action, 45 × 45) and one pair is played. The gym takes both choices at once |
| DP-Q4 | Network outputs | The joint move and a win estimate. No table of ours × theirs inside the network and no opponent output: their joint move comes from running the same network from their seat |
| DP-Q5 | Ladder information | Several guessed versions of their team; the network runs on each and the scores are averaged |
| DP-Q6 | Choosing at play time | On the ladder, a table of our likeliest pairs against their likeliest pairs; its size is adjustable (8 by 8 to start). Each cell is the win estimate after playing that turn (depth 1; depth 2 must be possible). Solved as in singles. The table is not worked on before the push (changed 7 Dec) |
| DP-Q7 | Training | Imitation of Showdown games first, then self-play with an exploiter |
| DP-Q8 | Tower | Left as it is (it beats max damage 57–58%) |
| DP-Q9 | Which Showdown games | Only games where both team sheets are shown; more are downloaded |
| DP-Q10 | Exploiter | A second network of the same shape, trained only to beat the learner; its kept versions join the learner's opponents |
| DP-Q11 | Team preview | The network does not choose at preview. It is handled as in singles for now: the environment picks in training and evaluation games (changed 7 Dec) |
| DP-Q12 | Where the network lives | The folder `pcda-modeling` first; moved into pcda later (DP-Q24) |
| DP-Q13 | Gate before the ladder | The numbers are set after the imitation-only network has been measured |
| DP-Q14 | Size | Same shape as the singles network: token width 64, 4 layers, the last 16 decisions |
| DP-Q15 | Machines | The desktop only, under the memory caps already agreed; every training run needs the owner's go |
| DP-Q16 | Order | Everything needed in Champions Gym is built first, then pushed, then training starts |
| DP-Q17 | The ladder part of Champions Gym (Part C) | Built while training runs, if the machine has room |
| DP-Q21 | Rating floor for replays | None for now |
| DP-Q22 | Boundaries | Champions Gym is the engine; pcsa and pcda are the two agent repositories (section 1.1) |
| DP-Q23 | Doubles screen reading and tapping | In pcda, which has pcsa's functions for doubles. Not built by this plan |
| DP-Q24 | `pcda-modeling` and pcda | The network is built first in `pcda-modeling`; that folder is moved into pcda later |
| DP-Q25 | How the two plans meet | The network side has its own plan. The contracts for the network's inputs are agreed first, so both sides work in parallel |
| DP-Q26 | Coordination | In the plan, not left to the agents: the interface file and the hand-over points of section 5 |
| DP-Q27 | Tower and max damage against the network | They play with what a player would see, as today |
| DP-Q28 | How the pair scores are made | A table built from action vectors (4.3), not a flat list of 2,025 outputs |
| DP-Q29 | Added to the observation | First turn on the field, the count of protecting moves in a row, and whether a replace comes in the middle of a turn |
| DP-Q30 | Probability cap | None in the doubles network |
| DP-Q31 | Pokémon the network sees | Six on each side, the whole sheets: 12 Pokémon tokens |
| DP-Q32 | Showdown games | An ingestor turns them into simulator games, so the network always loads from the simulator. Nothing tells the network where a game came from |
| DP-Q33 | Play from the network alone | The ladder player also has a mode without the table: the best pair, or a sampled pair |
| DP-Q34 | How ingested games are handed over | Both ways: a replay environment with the simulator's calls, and row files written from it |
| DP-Q35 | Which four were brought | Ours are always marked. One of theirs is marked brought once it has stood on the field, the rest not brought once four of theirs are seen; unknown until then. The same in every game. In a Showdown game a fourth that never came out is filled in roster order and shown as brought only to its own side |

## 3. What exists and what is missing

| Piece | Today | Needed |
|---|---|---|
| Doubles rules | 4,637 battles replayed against Showdown with identical results | Nothing |
| `DoublesEnv` | One decision per position (left, then right); 45 turn actions, 90 preview actions; snapshot, fork, restore | One decision per seat with a pair of actions, preview answered by the environment (C1) |
| Observation | `MODEL-DOUBLES.md` 0.3: what a seat has been shown, per position | A perfect-information observation per seat (C2) |
| Players | `random`, `max_damage`, `tower` | The same players answering per seat (C1) |
| Showdown games | 2,095 replays on disk, 813 with both sheets (805 that started); a tool that reads team sheets | The ingestor: a reader that follows a whole game and builds simulator games from it (C3), a downloader, the replay environment and row files (C4) |
| Speed | Not measured for training | Measured and, if needed, fixed (C6) |
| Guessed builds, live session, table | Singles only; no search in doubles | Part C |
| Network, trainer, player | None | Part B, in pcda |

## 4. Design

### 4.1 One decision per seat

- A turn asks seat 0 once, then seat 1 once. The answer is one number `left * 45 + right` (0..2024).
- A seat is asked only when it has two or more legal pairs; otherwise the environment fills its one pair.
- The legal pairs are a mask of 45 × 45, not two lists: a second Mega Evolution, two switches to the same
  Pokémon and the number of switches a replace needs all depend on the pair.
- A position with nothing to decide (no Pokémon, commanding, locked into a move, recharging) has exactly one
  legal single action, so the table always has the same shape. The interface file gives the number for each case.
- With perfect information the mask is the true one: a trap or Imprison not yet shown is never offered and then
  refused.
- Team preview is answered by the environment, as singles training does it: seeded random picks by default, a
  built-in player's picks on request. The network side's first decision in a game is on turn 1.
- The mode is an option of `DoublesEnv`; the present per-position mode and its contract stay as they are.

### 4.2 The perfect-information observation

A new contract, `contracts/MODEL-DOUBLES-OPEN.md`, beside the present one. Its content is fixed now, in
`docs/doubles-interface.md`; phase C2 turns that into the contract and the code without changing it.

- One observation per seat and decision. Both sides use the same columns: what a seat sees of itself, it also
  sees of the other side.
- It can be made for either seat at the same position. This is what "one player at a time" rests on: the
  opponent's joint move is the network's answer to the other seat's observation.
- Twelve rows: six of ours and six of theirs, each with its full build.
- Which four were brought (DP-Q35): ours are marked. One of theirs is marked brought once it has stood on the
  field, and the rest not brought once four are seen; until then it is unknown. This is the same in a simulator
  game, an ingested Showdown game and a ladder position, so nothing has to be guessed for the observation.
- Per own position, 45 action rows with the damage estimates and move facts, computed from true stats.
- Three facts added (DP-Q29): whether a first-turn move would work for a Pokémon, its count of protecting moves
  in a row, and whether a replace comes in the middle of a turn.
- There is no preview observation.
- How it is built: today's observation code reads only what a seat has been shown. C2 gives that view a
  perfect-information switch (the hidden parts filled from the true state and the team lists, no disguise for
  Illusion); what the view collects turn by turn (last moves, when a weather started, who has been seen) stays
  as it is.
- Check (inside Champions Gym, on twin games started from one position): the observation of a seat is
  identical whatever the other seat chose this turn and whichever unseen members the other side brought.
- One function makes the observation for simulator games, ingested Showdown games and ladder positions, so
  training and play read the same thing.

### 4.3 The network

Same shape as singles (DP-Q14). This section, 4.4 and 4.7 are starting notes for the network side's own plan.

Inputs, against the singles network (sizes are hand counts from the layer widths, not measurements):

- Tokens per decision: the field and 12 Pokémon, 13 against 8 in singles (the field, 6 Pokémon and a last-turn
  token; here the last-turn facts go into the Pokémon tokens). A window of 16 decisions holds 208
  tokens against 128. The transformer and the encoders cost about twice what they do in singles (*estimate*).
- Kept from singles: the embeddings (the vocabularies are the same), the way move slots feed a Pokémon's token,
  the transformer, the window, the win estimate, the temperature and the loss forms.
- Dropped: the opponent output and its prior, the table of ours × theirs, the losses that need the opponent's
  action or a played table, the fills for unknown builds, the evidence and tendency columns.
- Changed: a row has 219 columns against 312 and a move slot 27 against 42; two Pokémon act, found through
  `pos_rows`; a token is tagged with its side and its position; the position facts and the last-turn facts are
  per Pokémon and are added to its token.
- No cap on a pair's probability (DP-Q30).

Outputs:

- **Pair table** (DP-Q28). Each own position gives 45 action vectors (width 32, as in singles). An action's
  vector is built from the acting Pokémon's token, the move slot, the target's token and the action's 46
  columns; a switch from the incoming Pokémon's token and the columns. A pair's score is the left action's own
  score, plus the right action's, plus a product of the two vectors through a 32 × 32 matrix: the singles
  ours-against-theirs form with left and right in its place. Masked by the pair mask, one softmax over the legal
  pairs.
  - Why not a flat list of 2,025 outputs: that last layer alone has 131,625 weights, each output means a slot
    and not a move, and nothing is shared between slots, Pokémon or left and right.
  - The left-against-right product is what can learn Helping Hand, redirection, Protect beside a partner's
    move: the damage columns are computed for each position by itself and leave these out.
  - An action must read who its target is, not the raw target number. Then exchanging left and right
    transposes the table, and a mirrored copy of a decision is a second training row.
  - Cost (*estimate*): 2 × 44 = 88 computed action vectors (pass is one learned vector), about 4.4 million
    multiply-adds a decision; about a quarter of that
    if a move's vector is computed once and the target added.
- **Win estimate.** One number from −1 to 1.

There is no preview output, no opponent output and no table of ours × theirs.

### 4.4 The table player

For the ladder only (DP-Q6), built after the push. It lives in pcda. Champions Gym supplies step 2 as one bulk
call (C5) and the guessed versions of step 6 (L2). The sizes are options of the player: 8 by 8 at depth 1 and
3 by 3 at depth 2 are where it starts.

At a turn decision:

1. Run the network from our seat and from their seat. Keep the K likeliest legal pairs of each.
2. Play each of the K × K combinations one turn in the engine, all with the same luck. A replacement that comes
   up inside the turn is answered by that seat's own best choice from the network (*proposed*).
3. Each cell is the win estimate of the position after the turn (a finished game is +1 or −1).
4. Our pair's score, as in singles: `blend` × the mean over their pairs weighted by their probabilities, plus
   (1 − `blend`) × the worst cell; `blend` 0.8. The best pair is played.
5. Depth 2 (*proposed*): at each cell the likeliest pairs of each seat are played one more turn and that
   smaller table, solved the same way, is the cell's value.
6. With guessed builds: the table is built per guessed version and our pairs' scores are averaged by the
   versions' weights. Our pairs are the same in every version; theirs are per version.

The likeliest pairs are often near-copies of each other (the same move with and without Mega Evolution, or at
the other target); the adjustable size is the first answer to that.

Cost per decision (*estimate*): at 8 by 8, depth 1 is about 70 to 130 positions and depth 2 about 700, each
times the number of guessed versions on the ladder. The singles network scores about 210 positions in 25 ms on
the processor.

**Play from the network alone** (DP-Q33) is the other mode of the same player: the best pair, or a pair sampled
from the pair table; on the ladder the pair probabilities are first averaged over the guessed versions.
Training and evaluation games play this way.

### 4.5 The Showdown ingestor

A Showdown replay is a log, not a list of positions. The ingestor turns it into a simulator game, so the network
reads Showdown games exactly as it reads simulator games (DP-Q32). The interface file, section 5, fixes what it
gives; this section says how.

- **Follow the log.** A doubles `Battle` follows a game from its log lines (two positions per side, targets,
  spread moves, redirection, Commander), as the singles `Battle` does for the phone log.
- **Build the game.** At each decision an ordinary simulator game is built from that Battle and the team
  sheets, in the state the log shows. The simulator's own observation function runs on it. This is the singles
  path (Battle, then State, then game) for doubles; nothing of it exists for doubles today.
- **Not by replaying.** Playing the whole game again inside the engine is not possible: a public log has no
  damage rolls and no speed-tie results, and the engine's forced-outcome mode needs every one of them.
- **Fill rules.** What a log does not give is set by fixed rules inside the ingestor, the same for every game of
  one sheet: stat points (`tools/pools/showdown_sheets.py`: usage data where it is clear, else its rule), exact
  HP from the shown percent, PP from the moves seen, and a fourth member that never came out (the first unseen
  one in roster order). The filled-in fourth is shown as brought only to its own side, and a switch to it is
  never a label. What was filled is recorded per game, never given to the network as an input.
- **No preview.** A log has no preview step: an ingested game starts on turn 1 with the four that stood on the
  field. A side whose leads stood the other way round than roster order is mirrored (35% of sides).
- **Labels.** The pair each side chose at each decision, and who won.
- **Partial labels.** A log does not show the move of a Pokémon that fainted, flinched, slept or was fully
  paralysed before acting, or when the game ended first; nor the original target of a redirected move. Such a
  label names every pair that fits what was seen; the loss sums their probability. A Mega Evolution is always
  seen, even when the move is not. This stays true whatever the ingestor does.
- **Whole histories.** Every asked decision stays in the game, also one where nothing of the choice was seen.
- Measured on the 805 started sheet games on disk (a reviewer's own log walker, approximate): 11,374 turn
  decisions, about 7 turns per game; the pair is fully known in 69%, partly in 7%, and has an unseen choice in
  24%. All four brought are seen on 81% of sides. About 19 rows per game.
- Things a reader must get right, found in the same logs: a spread move with one target left is logged like a
  single-target move; Emergency Exit and Eject Button switch without a tag; 4% of Pokémon have nicknames; a
  Commander pair stays passive across turns; 40% of best-of-three games end by forfeit, often in an empty last
  turn.
- A game is used up to its first line the reader cannot place; the rest is dropped.
- Best-of-three: the games of one series share both teams. The game's number in its series is a label, and the
  held-out split keeps teams that met, and whole series, on one side.
- Raw replays carry usernames and stay out of git. Ingested games and row files carry no names and no replay
  ids.
- **Checks.** Engine games written as log lines and read back give the engine's own state at every decision. On
  the real games, playing a decision's known pairs one turn from its ingested state lands inside what the next
  ingested state shows; the rate is reported. The same log ingested twice gives identical output.
- **One path.** "A followed battle, plus a rule for what is not known, gives an ordinary simulator game" is
  built once. The ladder session (4.6) uses it with a guessed version of their team as the rule.

### 4.6 Ladder play (Part C)

- A build table and bring rates for doubles from the team sheets (which four, which leads).
- Guessed versions of their team ("worlds"): their four and each build drawn from the tables, fixed through a
  battle, narrowed by what the game shows (moves, item, ability, Mega Stone). The singles checks on speed,
  damage and items are a later step.
- A doubles live contract and session in Champions Gym: the reader's events in, the Battle and the guessed
  versions out as ordinary simulator games. pcda's player wraps it into one entry point: events in, one action
  out.
- The observation marks their members only from what has been seen (DP-Q35), so play from the network alone
  needs only their builds guessed; their four must be guessed for the table.
- The Showdown log reader of 4.5 feeds the same Battle, so the live path can be exercised on replays before any
  phone game.
- Team preview on the ladder: a picker in the session to start with. Choosing by scoring first-turn positions
  with the win estimate, as singles does, is phase L5.
- The table (4.4) and its bulk call.

### 4.7 Training

1. **Imitation.** Pair and outcome losses on the ingested Showdown games; one tenth of the games held out.
   Reported: top-1 on the pair and on each position, and how often the played pair is inside the likeliest K, for
   several K including 8 (the table player depends on it).
2. **Self-play with an exploiter** (*proposed*, confirmed when the owner gives the go):
   - Learner: PPO as in singles, reward +1 / −1 at the end only. Opponents: its own kept snapshots, more games
     against those it loses to, and the exploiter's kept versions.
   - Exploiter: plays only the current learner and its newest snapshots. When it beats the learner clearly it
     is kept as an opponent and started again from the learner's weights.
   - Every 10 iterations: a snapshot and greedy games against `tower` and `max_damage` with true builds.
   - Teams: the shipped doubles pool plus the sheet teams from the new downloads.
   - Preview picks come from the environment in every game; each evaluation records which picker it used.

## 5. Phases

Each phase is its own branch and worktree, removed when merged. Every phase ends with my own run of the tests
and the reference lines, and with an independent read of the change.

### Coordination

The two sides do not coordinate by talking to each other (owner, 7 Dec). Everything they share is written down
before either builds:

- **The interface** is `docs/doubles-interface.md` (version D2): decisions, actions and the pair mask, every
  array of the observation, ingested Showdown games with their labels, replay environment and files, the
  simulator calls including the bulk table call, the spec, and the outline for the ladder. Approving this plan
  approves that file.
- **Changes** go through the owner: a side writes a numbered request into the interface file; it does not
  settle it with the other side.
- **Hand-overs** are fixed points, each with a check that needs no one's opinion:

| Id | From Champions Gym | Check | What the network side can do from then on |
|---|---|---|---|
| H1 | The interface file, approved | The owner's approval | Reader, model, losses and trainer on sample batches it makes from the column tables (interface file, section 7) |
| H2 | A local wheel after C1 and C2: decisions per seat, `observe_open`, the spec, `doubles_open_check` | `doubles_open_check` passes on the environment's own batches | Real simulator rows, self-play loop, its own speed tests |
| H3 | The ingested Showdown games after C4: the set for the replay environment, the row files and the manifest | The checks of the interface file, section 5.6; the manifest's counts | Loading, labels and loss on real games. The imitation run itself waits for H5 (DP-Q16) and the owner's go |
| H5 | The released wheel after C7, with the speed figures of C6 | Tests and wheel check in a clean environment | Training runs (owner's go) |
| H4 | After the push, a wheel after C5: `expand` | Cells equal the same turns played by hand | The table player |
| H6 | Guessed versions and the live session after L2 and L3. Their exact calls are added to the interface file before L2 starts | Replays played through the session | The ladder entry point |

Each hand-over is a file or a wheel put in a fixed place with a short note of what it holds. A hand-over that
fails its check is not a hand-over.

The network side's own plan covers its phases. This plan's Part B below is kept only as starting notes.

### Part A: Champions Gym, before the push

| Id | Phase | Done when |
|---|---|---|
| C0 | Baseline at dev16: tests, singles reference lines, doubles tower against max damage, doubles tapes | Numbers recorded in `bench/results` |
| C1 | Decisions per seat: pair mask, pair actions, players answering per seat, the environment's picker for preview, Python; snapshot, fork and restore still work | Every pair of the mask is accepted by the engine and no other is, over many positions (replaces and Revival Blessing included); seeded games identical to the per-position mode where that mode had no refusal; tower against max damage inside the margin of today's figure; random play never leaves the mask; no preview decision reaches the caller |
| C2 | Perfect-information observation and its contract, for either seat, with the three added facts | The twin check of 4.2 passes at turn and replace, also over the other side's unseen members; column tables in the contract; every value finite and in range; `doubles_open_check` passes |
| C3 | The ingestor's core: doubles `Battle` from log lines, the engine's own games written as such lines, an ordinary game built from the Battle with the fill rules | Over engine games on the shipped pool and the rig's coverage teams the Battle agrees with the engine State at every decision |
| C4 | The Showdown side: downloader, log reader into C3, labels, the replay environment, the row files and manifest | Every sheet replay on disk is ingested, cut or left out with a counted reason; the one-turn check on the real games reported; the same log twice gives identical output; a count of games, decisions and partial labels; first look at ratings |
| C6 | Speed of C1 + C2 for training | 9,000 games collected in about the time singles needs (about 130 s per iteration in its run logs), or the gap explained and reduced |
| C7 | README, contracts, version, wheel in a clean environment, privacy scan | Push and release on the owner's word |

Lanes that can run side by side: C1 → C2 → C6; C3 → C4. C1 and C2 come first because the first hand-over (H2)
waits on them. C3 with C4 is the largest piece: the singles `Battle` is about 13,000 lines with its tests, and
the State built from it about 1,000 more.

### Part B: the network, in pcda

Part B, and sections 4.3, 4.4 and 4.7, belong to the separate `pcda-modeling` plan. They stay here as starting
notes until that plan exists; where the two differ, that plan counts.

| Id | Phase | Done when |
|---|---|---|
| M1 | Model, input reader, pair choice rules (best and sampled), checkpoint format, tests | A forward pass on real rows; pair probabilities sum to 1 over the mask; partial-label loss tested |
| M2 | Imitation run (owner's go) | Held-out accuracy reported; games against tower and max damage, straight from the table of pairs |
| M3 | Gate numbers | The owner sets them from M2's results (DP-Q13) |
| M5 | Self-play with the exploiter (owner's go) | Evaluations every 10 iterations; stops at the agreed iteration count |
| M4 | Table player (4.4) for the ladder, after H4: adjustable size, depth 1 then depth 2 | Compared with playing straight from the pairs, same games and seeds; time per decision |
| M6 | Promotion | The gate of M3 passed with true builds and with guessed builds |

### Part C: ladder play, Champions Gym

Built while training runs, if the machine has room (DP-Q17).

| Id | Phase | Done when |
|---|---|---|
| C5 | Table expansion: many (our pair × their pair) combinations of many games played one turn in one call. Today's restore cannot do this: it needs a set of games built from copies, cells that stay finished, and a way to play a given pair for both seats at once | Same positions as playing each by hand; time and memory per decision measured for several table sizes and for depth 2 |
| L1 | Doubles build table and bring rates from the sheets | Tables written; how often the true build and the true four are among the candidates, on held-out replays |
| L2 | Guessed versions of their team with their weights, narrowed by what is shown, as ordinary simulator games through the ingestor's path | A true build is never excluded in simulator games |
| L3 | Doubles live contract and session | Replays played through the session end to end with zero unplaced lines |
| L4 | The player's entry point on top of L3 (built in `pcda-modeling`, moved into pcda with it), with both modes: from the network alone, and the table | Replays played through it end to end; the player answers every decision in both modes; a note on the events and the call for pcda's screen reader |
| L5 | Preview on the ladder by scoring first-turn positions, as singles does (*proposed*, not decided) | Compared with the session's picker over the same games |

## 6. Rules for the work

- Singles is untouched: every singles test and reference line stays identical after every doubles change.
- The doubles tapes still replay identically after every phase.
- Code is written by one kind of agent and checked by another; at most five at once. I run every gate myself.
- Benchmarks and evaluations run at most 10 minutes, with the margin stated.
- Nothing is pushed, released or trained without the owner's word.
- Every generated result is kept; result tables go into `bench/results`.

## 7. Risks

| Id | Risk | What the plan does about it |
|---|---|---|
| DP-R1 | Too few sheet games for imitation, or too weak. On disk: 805 games, about 15,500 rows; median rating 1,073; only 16% of sides at 1,200 or more. All 595 best-of-three games on disk show sheets; of the 1,500 ladder games, 15% do | More downloads in C4; no rating floor for now (DP-Q21), looked at again when C4 has the new downloads |
| DP-R2 | Many partial labels: about a third of turn decisions on disk | The loss handles them; a decision where nothing was seen stays for the history and adds nothing to the loss |
| DP-R3 | Stat points on sheets are filled by rule, so damage and speed in ingested positions are slightly off | Accepted; the one-turn check of C4 measures it; self-play uses true builds |
| DP-R4 | The network sees guessed builds as if true on the ladder | DP-Q19 |
| DP-R5 | The table costs too much time per decision with several guessed versions | Measured in C5 and M4; fewer versions, a smaller table, or play from the network alone |
| DP-R6 | A log reader that silently misreads a rare mechanic | The engine-game check of C3 on the coverage teams, the one-turn check of C4, the list in 4.5, cut at the first unplaced line |
| DP-R7 | The tower is a weak yardstick | Known and accepted (DP-Q8); max damage and self-play snapshots are reported beside it |
| DP-R8 | 40% of best-of-three games end by forfeit, so their win or loss says less | Flagged per decision; the network side decides how to weigh them |
| DP-R9 | Memory of the table: one full game copy per cell, K × K cells per game | Measured in C5; the network side sizes its batches from that |
| DP-R10 | The ingestor is the largest piece of Part A and has no doubles code to start from | C3 is gated on engine games before any real log is read; C1, C2 and the first hand-over do not wait for it |
| DP-R11 | A filled-in fourth can be the wrong Pokémon (19% of sides never show their fourth) | It appears only to its own side, as a bench option that was never used; never a label; marked per game so the network side can leave those games out |
| DP-R12 | Training games use the environment's preview picks, the ladder uses other picks | Each evaluation records its picker; L5 |

## 8. Open questions

| Id | Question | My proposal |
|---|---|---|
| DP-Q13 | Gate numbers | After M2 |
| DP-Q18 | Exploiter shares and restart rule | Set at the go for M5; start from 60% snapshots, 40% exploiter versions |
| DP-Q19 | Share of self-play rows with guessed builds | 10%, once L2 exists |
| DP-Q20 | Which doubles team or teams go to the ladder | Needed before M6 |
