# World accuracy (14 Dec 2026, branch `world-accuracy`)

How much of their weight `lookahead`'s worlds put on what the opponent turned out to hold, measured on
pcsa's live battles; then five candidate changes, each an option that is off by default, measured the
same way. Nothing live changes: no default moved, no release.

The earlier audit (2026-12-05-world-quality.md) checked the worlds for contradictions only. This one scores
them against the truth.

## Method

`env/tests/world_accuracy.rs`, test `world_accuracy` (ignored by default). It reads pcsa's logs
(`<runs>/<run>/battle-<n>/cg-messages.jsonl`, the reader of `world_quality.rs`'s `audit_pcsa_runs`).

1. **Truth.** Each battle is replayed to its end through `battle::Builder`. For each opposing member the
   final Battle gives: seen or not, the item shown (held, used up or knocked off; a Mega Evolution counts as
   its stone; no item truth once items may have changed hands), the ability shown (not a Mega form's own),
   and the moves used. pcsa's own files are not read for this.
2. **Scoring.** The battle is replayed again. At every turn decision the worlds are built as the live player
   builds them: `opponent_worlds_with(battle, fill 2, table, 16 worlds, pcsa's lookahead_brings.json,
   mix(key, 0), Checks::default())`. Each field that is hidden at that decision and shown by the end is
   scored for each opposing member:
   - item: the worlds' weight on the true item, among the worlds that hold the member;
   - ability: the same;
   - move: for each move shown later, the weight of the worlds whose build has it (each move one sample);
   - brought: for each preview member not yet seen, the weight of the worlds whose three hold it, against
     whether it was brought. Only battles where all three of theirs were seen count.

   Per sample: p (the probability given to the truth), the log score -ln max(p, 0.001), p = 0 (the truth is
   in no world), and for brought the Brier score (p - y)^2. Stages by the turn of the decision: 1-3, 4-8, 9+.
3. **Leakage.** The shipped pool holds these very battles' teams, with their confirmed parts. So for a battle
   on day D the table is built from a filtered pool (`sets::Weigh::before`): plain (undated) teams kept; a
   dated team only if one of its recorded battles (op.gg: its `date`) is on a day before D; of its sightings
   only those of days before D. D comes from the battle's `battle_id.json`. One table per day (per battle
   for `teammates`). Same-day battles are left out too, so the split errs on the strict side. `leaky` uses
   the full pool, as live does.

Data: pcsa's 98 runs to 13 Dec, 1,044 battle logs, 1,029 with at least one sample, 9,871 turn decisions. 820
battles had all three of theirs seen.

Remaining leaks the split does not remove. The bring rates (`lookahead_brings.json`) were counted over all
battles, so "brought" is still optimistic. A kept team's build shares and `confirmed` parts may have been
revised after a later sighting.

## Baseline

Each cell is mean p / log score / share with p = 0; for brought, also Brier. `base` is the time split with
the live settings (16 worlds, seenweight 5, op.gg 3). `leaky` is the same with the full pool. `base, 64
worlds` is the time split with 64 worlds.

| field | stage | n | base (time split) | leaky (full pool) | base, 64 worlds |
|---|---|---|---|---|---|
| item | turns 1-3 | 3458 | 0.614 / 1.123 / 0.085 | 0.648 / 0.885 / 0.053 | 0.612 / 0.979 / 0.051 |
| item | turns 4-8 | 1978 | 0.660 / 1.084 / 0.097 | 0.700 / 0.767 / 0.050 | 0.661 / 0.931 / 0.061 |
| item | turns 9+ | 408 | 0.716 / 1.000 / 0.100 | 0.779 / 0.576 / 0.044 | 0.723 / 0.764 / 0.049 |
| item | all | 5844 | 0.637 / 1.101 / 0.090 | 0.675 / 0.824 / 0.051 | 0.636 / 0.948 / 0.054 |
| ability | turns 1-3 | 1717 | 0.900 / 0.279 / 0.022 | 0.908 / 0.206 / 0.012 | 0.894 / 0.273 / 0.021 |
| ability | turns 4-8 | 928 | 0.892 / 0.390 / 0.041 | 0.902 / 0.274 / 0.024 | 0.887 / 0.369 / 0.036 |
| ability | turns 9+ | 168 | 0.779 / 1.175 / 0.155 | 0.839 / 0.819 / 0.107 | 0.779 / 1.173 / 0.155 |
| ability | all | 2813 | 0.890 / 0.369 / 0.036 | 0.902 / 0.265 / 0.021 | 0.885 / 0.358 / 0.034 |
| move | turns 1-3 | 11380 | 0.612 / 1.262 / 0.112 | 0.651 / 0.962 / 0.066 | 0.609 / 1.076 / 0.067 |
| move | turns 4-8 | 7957 | 0.625 / 1.347 / 0.133 | 0.680 / 0.899 / 0.064 | 0.624 / 1.164 / 0.090 |
| move | turns 9+ | 1880 | 0.594 / 1.589 / 0.168 | 0.670 / 1.005 / 0.081 | 0.588 / 1.455 / 0.136 |
| move | all | 21217 | 0.615 / 1.323 / 0.125 | 0.664 / 0.942 / 0.067 | 0.612 / 1.143 / 0.082 |
| brought | turns 1-3 | 11425 | 0.583 / 0.646 / 0 / 0.222 | 0.584 / 0.643 / 0 / 0.221 | 0.584 / 0.641 / 0 / 0.220 |
| brought | turns 4-8 | 13128 | 0.796 / 0.333 / 0 / 0.109 | 0.796 / 0.331 / 0 / 0.108 | 0.795 / 0.332 / 0 / 0.108 |
| brought | turns 9+ | 6640 | 0.940 / 0.108 / 0 / 0.033 | 0.941 / 0.108 / 0 / 0.033 | 0.940 / 0.107 / 0 / 0.033 |
| brought | all | 31193 | 0.749 / 0.400 / 0 / 0.134 | 0.749 / 0.398 / 0 / 0.133 | 0.749 / 0.397 / 0 / 0.133 |

**The leak is large.** With the battles' own teams in the pool, the log score is 0.28 lower for items, 0.10
lower for abilities and 0.38 lower for moves, and the p = 0 share is about halved. Brought hardly moves,
because the bring rates are leaky in both. Any measurement of the table on these battles without the
split overstates it.

**Why the truth is in no world (p = 0), time split.**

| | 16 worlds | 64 worlds | leaky, 16 worlds |
|---|---|---|---|
| item p = 0, of 5,844 | 528 (9.0%) | 316 (5.4%) | 300 (5.1%) |
| - item in no build of the species' table | 204 (3.5%) | 204 | 0 |
| - in builds that all contradict a reveal | 22 (0.4%) | 22 | 0 |
| - in builds that pass the reveals, drawn by no world (sampling, or excluded by evidence or Item Clause) | 302 (5.2%) | 90 (1.5%) | 300 |
| move p = 0, of 21,217 | 2,645 (12.5%) | 1,741 (8.2%) | 1,415 (6.7%) |
| - move in no build of the species' table | 918 (4.3%) | 918 | 0 |
| - in some build, drawn by no world | 1,727 (8.1%) | 823 (3.9%) | 1,415 |

The means of p hardly move from 16 to 64 worlds, because the draws are unbiased. The log score and the
p = 0 share do move: most of the misses at 16 worlds are builds the table holds that 16 points did not
reach. The rest come from the table itself: about 4% of the true items and moves were in no build that
pcsa had seen before that day.

Abilities late in the battle (turns 9+: 15% p = 0) are mostly abilities that show only in rare situations,
on species whose table holds the other ability.

### World count (time split, against 16 worlds)

| worlds | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ms/decision (worlds only) |
|---|---|---|---|---|---|---|---|---|---|
| 16 (live) | 0.637 | 1.101 | 0.090 | 0.369 | 0.615 | 1.323 | 0.125 | 0.400 | 0.10 |
| 24 | -0.002 | -0.041 ±0.046 | -0.010 | -0.006 ±0.026 | -0.003 | -0.059 ±0.030 | -0.014 | -0.000 ±0.002 | 0.11 |
| 32 | +0.000 | -0.107 ±0.054 | -0.025 | -0.007 ±0.027 | -0.003 | -0.101 ±0.026 | -0.025 | -0.001 ±0.002 | 0.13 |
| 64 | -0.000 | -0.153 ±0.050 | -0.036 | -0.011 ±0.026 | -0.003 | -0.180 ±0.028 | -0.043 | -0.002 ±0.002 | 0.22 |

The first row gives the absolute values. The others are differences from it (± is two standard errors,
clustered by battle). Building the worlds is cheap at any count. The cost is in the search, which plays
every world.


## Phase 1: the options

Each is off by default. With it off the code takes exactly the old path: `of_pool_weighed` is used only
when an option asks for it, and `archetype` and `likelihood` are `false` in `Checks::NONE`, `ALL` and the
defaults. `weighed_table_off_is_the_plain_table` pins that the weighed table with every part off equals
`of_pool`, count for count.

- **H2 `archetype`** (`lookahead@archetype=1`, `Checks::archetype`). Within an item, the strata order the
  builds by the attacking class of their moves (no damaging move, physical only, special only, both), then
  by move set, each group by its summed count, then the spreads (nature, points, ability) by count. The
  evenly spaced points then reach the move sets before the spreads. Each build's expected share of the
  worlds stays its count share; only which builds 16 points reach changes.
- **H3 `likelihood`** (`lookahead@likelihood=1`, `Checks::likelihood`, with soft `damage`). Per damage fact,
  a build's count is multiplied by the share of the 16 damage rolls that give the hit, at least
  `damage::SOFT` (0.05). The rolls are laid evenly between the estimate's lowest and highest
  (`damage::range`, the check `damage::fits` uses), and a hit the range fits only at its ends counts one
  roll. A failed fact counts 0.05, as before. The speed tie halving is kept.
- **H4 `teammates=W`** (`lookahead@teammates=W`, `sets::Weigh::teammates`). Per battle, a ladder or op.gg
  team's counts for a member, its own and its sightings, are multiplied by 1 + W x the species of the team,
  other than the member's own, that are in the opponent's preview six.
- **H5 `decay=D`** (`lookahead@decay=D`, `sets::Weigh::decay`). Per battle, a dated team's own count is
  multiplied by exp(-age / D), where age is the battle's day less its latest sighting by then (else its
  date). Each sighting is multiplied by exp(-its age / D). Live, the battle's day is today's UTC date.
  Also measured: `seenweight` 2 and 10 (default 5) and `opggweight=W` (new: the own count of a non-ladder
  team that gives a weight; op.gg's is 3).
- **H7 (adaptive worlds)**: not built. A world holds one build for each of the three members. With 16 worlds
  every member already gets 16 points, so a settled member wastes nothing that another could use: points
  cannot move between members at a fixed world count. The lever is the world count itself (below).

Deltas against the time-split baseline at the same world count, all stages together. A negative log score
is better. ± is two standard errors of the paired difference, clustered by battle. The last column is the
mean time to build the worlds for one decision (this machine, low priority; tables not counted).

At 16 worlds (the live count), against `base`:

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ms/decision |
|---|---|---|---|---|---|---|---|---|---|
| base | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | 0.103 |
| leaky | +0.038 | -0.278 ±0.078 | -0.039 | -0.104 ±0.078 | +0.049 | -0.380 ±0.064 | -0.058 | -0.002 ±0.002 | 0.120 |
| archetype | -0.000 | +0.006 ±0.009 | +0.001 | +0.008 ±0.026 | -0.002 | -0.003 ±0.028 | -0.001 | +0.000 ±0.001 | 0.164 |
| likelihood | -0.001 | +0.006 ±0.011 | +0.001 | +0.000 ±0.002 | -0.001 | -0.000 ±0.010 | -0.001 | -0.000 ±0.001 | 0.119 |
| teammates=0.5 | +0.001 | +0.008 ±0.034 | +0.002 | +0.025 ±0.046 | +0.002 | +0.009 ±0.027 | +0.003 | -0.001 ±0.001 | 0.151 |
| teammates=1 | +0.002 | -0.005 ±0.050 | -0.000 | -0.018 ±0.027 | +0.004 | +0.008 ±0.030 | +0.003 | -0.001 ±0.001 | 0.150 |
| teammates=2 | +0.000 | -0.000 ±0.051 | -0.000 | -0.005 ±0.033 | +0.004 | +0.007 ±0.031 | +0.004 | -0.001 ±0.001 | 0.149 |
| teammates=5 | +0.001 | +0.009 ±0.059 | +0.002 | -0.003 ±0.038 | +0.008 | +0.013 ±0.037 | +0.005 | -0.001 ±0.002 | 0.151 |
| decay=3 | +0.004 | +0.040 ±0.040 | +0.009 | +0.036 ±0.029 | -0.007 | +0.034 ±0.025 | +0.003 | +0.000 ±0.001 | 0.098 |
| decay=7 | +0.001 | +0.037 ±0.031 | +0.007 | +0.036 ±0.027 | -0.003 | +0.007 ±0.025 | +0.000 | +0.000 ±0.001 | 0.096 |
| decay=14 | -0.001 | +0.017 ±0.021 | +0.002 | +0.011 ±0.020 | -0.001 | -0.001 ±0.024 | +0.000 | +0.000 ±0.001 | 0.096 |
| seenweight=2 | +0.001 | +0.027 ±0.030 | +0.005 | +0.049 ±0.044 | -0.005 | +0.035 ±0.028 | +0.005 | +0.001 ±0.001 | 0.097 |
| seenweight=10 | -0.004 | +0.024 ±0.046 | +0.003 | +0.019 ±0.046 | +0.001 | +0.011 ±0.030 | +0.003 | -0.001 ±0.001 | 0.096 |
| opggweight=1 | -0.001 | +0.000 ±0.017 | -0.000 | +0.007 ±0.010 | +0.000 | -0.010 ±0.019 | -0.002 | +0.000 ±0.001 | 0.095 |
| teammates=1, opggweight=1 | +0.000 | -0.000 ±0.049 | +0.000 | -0.015 ±0.027 | +0.004 | -0.000 ±0.029 | +0.002 | -0.001 ±0.001 | 0.151 |
| all four (archetype, likelihood, teammates=1, opggweight=1) | +0.002 | +0.003 ±0.049 | +0.001 | +0.003 ±0.046 | +0.002 | -0.009 ±0.034 | -0.002 | -0.001 ±0.001 | 0.241 |

At 64 worlds, against `base, 64 worlds`. This shows the table options with less sampling noise:

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ms/decision |
|---|---|---|---|---|---|---|---|---|---|
| base | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | +0.000 | 0.239 |
| leaky | +0.036 | -0.289 ±0.072 | -0.042 | -0.118 ±0.074 | +0.052 | -0.409 ±0.062 | -0.063 | -0.002 ±0.001 | 0.254 |
| archetype | +0.000 | -0.002 ±0.004 | -0.000 | -0.007 ±0.007 | +0.001 | +0.000 ±0.009 | +0.000 | -0.000 ±0.000 | 0.308 |
| likelihood | +0.000 | -0.000 ±0.005 | +0.000 | +0.002 ±0.003 | -0.000 | -0.007 ±0.006 | -0.002 | -0.000 ±0.000 | 0.262 |
| teammates=0.5 | +0.002 | -0.003 ±0.015 | +0.000 | -0.002 ±0.016 | +0.003 | +0.005 ±0.012 | +0.002 | -0.000 ±0.000 | 0.297 |
| teammates=1 | +0.003 | -0.007 ±0.017 | +0.000 | -0.009 ±0.009 | +0.006 | +0.001 ±0.017 | +0.003 | -0.001 ±0.001 | 0.293 |
| teammates=2 | +0.002 | +0.010 ±0.020 | +0.002 | -0.016 ±0.010 | +0.008 | -0.001 ±0.015 | +0.003 | -0.001 ±0.001 | 0.292 |
| teammates=5 | +0.002 | +0.019 ±0.024 | +0.004 | -0.014 ±0.014 | +0.010 | +0.007 ±0.019 | +0.005 | -0.001 ±0.001 | 0.294 |
| teammates=10 | +0.002 | +0.034 ±0.028 | +0.006 | -0.007 ±0.016 | +0.012 | +0.027 ±0.026 | +0.008 | -0.001 ±0.001 | 0.293 |
| decay=3 | +0.004 | +0.010 ±0.015 | +0.002 | +0.003 ±0.010 | -0.004 | +0.023 ±0.014 | +0.002 | +0.001 ±0.001 | 0.243 |
| decay=7 | +0.004 | +0.002 ±0.014 | +0.002 | -0.004 ±0.011 | -0.001 | +0.001 ±0.012 | -0.001 | +0.001 ±0.001 | 0.240 |
| decay=14 | +0.002 | -0.001 ±0.012 | +0.002 | -0.002 ±0.007 | -0.001 | +0.015 ±0.012 | +0.001 | +0.000 ±0.001 | 0.238 |
| seenweight=2 | +0.003 | +0.000 ±0.017 | +0.002 | -0.001 ±0.014 | -0.002 | +0.019 ±0.013 | +0.002 | +0.000 ±0.001 | 0.239 |
| seenweight=10 | -0.003 | +0.014 ±0.015 | +0.002 | -0.011 ±0.009 | +0.002 | +0.010 ±0.012 | +0.002 | -0.001 ±0.001 | 0.240 |
| opggweight=1 | +0.000 | +0.002 ±0.006 | +0.001 | -0.001 ±0.003 | -0.000 | +0.023 ±0.014 | +0.004 | -0.000 ±0.000 | 0.238 |
| teammates=1, opggweight=1 | +0.003 | -0.006 ±0.017 | +0.001 | -0.007 ±0.008 | +0.007 | -0.000 ±0.016 | +0.003 | -0.001 ±0.001 | 0.292 |
| all four | +0.004 | -0.006 ±0.018 | +0.001 | -0.007 ±0.008 | +0.006 | -0.005 ±0.015 | +0.001 | -0.000 ±0.001 | 0.369 |

### What the options did

- **No option and no combination beats the baseline by more than its noise** on any field. The shipped
  settings (seenweight 5, op.gg 3, no decay) sit at or near the best of what was tried. The 7 Dec choice of
  5 and 3 holds up on data from after it.
- `archetype` changes nothing measurable. This is expected: with evenly spaced points, a build's share of
  the worlds is already its count share, and the order inside an item decides only which rare spread
  stands for its move set.
- `likelihood` acts only on members with damage facts, a small share of the samples. There its effect is
  within ±0.01.
- `teammates` raises the mean p of moves a little (+0.004 to +0.012), and more as W grows. But it raises
  the p = 0 share as much, because the weight piles onto the teams that share species with the preview. The
  log score does not improve. 17% of the battles had an earlier ladder team sharing at least five of the
  six species, yet that information is already in the counts.
- `decay` at 3 or 7 days is worse at 16 worlds (item and ability log +0.04, about one standard error
  each). It narrows the table and loses coverage. At 14 days it is neutral.
- `seenweight` 2 or 10 and `opggweight` 1 are neutral to slightly worse.
- Costs: `teammates` and `decay` build a table per battle (about 4 ms each from the shipped pool; once per
  battle live, kept while the preview and the day stay the same). `archetype` adds about 0.06 ms per
  decision to the worlds' 0.10 ms. All are small next to a search decision of seconds.

## Recommendation

Turn none of the options on. They stay in the code, off, for later measurement as the pool grows.

The one lever this measurement finds is the **number of worlds**. Going from 16 to 64 lowers the log score
by 0.15 on items and 0.18 on moves, and cuts the share of true items in no world from 9.0% to 5.4%, all at
equal mean p. 32 worlds already gets about two thirds of that (-0.11 and -0.10). But the search's cost grows with the worlds, so that is a trade for the search time budget,
not something this branch decides. The other lever is coverage: about 4% of true items and moves were in no
build pcsa had seen before that day. A smoothing step that gives such builds some weight is not among
these options.

## Checks that option-off is unchanged

The digest tests of the files touched were run on this branch and on unmodified main at 2e3d531 (a
separate worktree, its own target folder): `env/tests/scorer_budget.rs`, `scorer_depth.rs`,
`scorer_playouts.rs`, `world_quality.rs`, `world_shares.rs` and `lookahead.rs`.

- `world_quality`: all pass on the branch.
- These fail **identically on main and on the branch**, with the same digests and counts in every assertion
  message:
  - `scorer_budget`: 4 tests;
  - `scorer_depth`: 3 tests;
  - `scorer_playouts`: 3 tests;
  - `world_shares`: `glimmora_holds_focus_sash_as_often_as_the_pool` and
    `item_shares_follow_the_table_in_played_games`;
  - `lookahead`: `builds_files` and `search_notes_are_valid_json`, which pin the old pool's team counts.

  These failures come from the dev21 pool (1,885 teams), whose re-pinning is under way separately. They
  were not re-pinned here. A normalised diff of the two outputs differs only in the playouts' printed
  milliseconds.
- New: `world_accuracy::weighed_table_off_is_the_plain_table` passes. It checks that the weighed table
  with every part off equals `of_pool` for seenweight 0, 1 and 5, and that every recorded battle of the
  shipped pool has its day.


## To run it again

The measurement takes about a minute for all 1,044 battles at 16 worlds and five configurations, on one
thread.

```
source tools/build/env.sh
CG_PCSA_RUNS=C:/Users/<name>/Code/pcsa/output/runs \
CG_ACC_BRINGS=C:/Users/<name>/Code/pcsa/assets/sets/lookahead_brings.json \
CG_ACC_CONFIGS=base,leaky,arch,lik,tm1,dec7,sw2,opgg1,base+w64 CG_ACC_OUT=acc.tsv \
cargo test --offline --release -p env --test world_accuracy -- --ignored world_accuracy --nocapture
```

Configurations are comma-separated, each a `+`-joined list of tokens:

| token | meaning |
|---|---|
| `base` | the time split with the live settings |
| `leaky` | the full pool |
| `arch` | `archetype` |
| `lik` | `likelihood` |
| `tmW` | `teammates` W |
| `decD` | `decay` D |
| `swW` | `seenweight` W |
| `opggW` | `opggweight` W |
| `wN` | N worlds |

To split the run, `CG_ACC_FROM` and `CG_ACC_TO` select a range of battles from the sorted list. The output
file gets one tab-separated line per battle, configuration, field and stage: config, battle index, field,
stage, n, sum p, sum log score, zeros, sum Brier. The battle index is the position in the sorted list, not
an id. Then one `#time` line per configuration. The test prints totals per configuration. The deltas and
standard errors above were taken from that file by summing per battle.


## Phase 2: five ways of drawing and weighting the worlds (14 Dec 2026)

The owner asked for five approaches to be tried and measured. Each is an option that is off by default, and
nothing live changes. Same harness, same 1,044 battles and 9,871 turn decisions, same time split. Each table
gives `base` in absolute numbers, then each configuration's difference from it at the same world count: mean p /
log score / p = 0, ± two standard errors of the paired difference clustered by battle. A negative log score is
better. `ESS` is the mean per decision of the worlds' effective sample size, (Σw)² / Σw², and in brackets that
over the world count. The base is below 16 because the completions' weights differ. `ms` is the time to build
the worlds per decision. `table` is the per-battle share of the table builds, about 4 ms per table, 55 ms with
`backoff`, one table per day.

The harness already scores with the worlds' weights: p is the weight of the worlds that hold the truth over the
weight of those that hold the member. So importance weights and evidence weights count as they would in the
search.

### What was built

1. **Coverage draws with importance weights** (`lookahead@cover=T`, `coverfloor=F`; `Checks::cover`,
   `worlds::cover_ratios`). Per preview index the strata are laid out by a proposal q flatter than the counts p.
   Each item's share is raised to T and normalised, and so are each item's builds' counts within it. With F,
   every item whose count share is at least F gets at least 1/m of the proposal (m: the worlds holding the
   member), so the evenly spaced points give it a world. Each world's weight is multiplied by Π over its drawn
   members of p̃/q̃, both normalised over the candidates that pass the checks, and then all weights are scaled
   to sum as before. They are scaled together, not per completion: a completion of one or two worlds would
   cancel its own ratios and leave its draws from q uncorrected. A first version scaled per completion and lost
   0.03 of mean p. The search's cost is unchanged per world, but ESS drops.
2. **Whole builds plus parts (backoff)** (`lookahead@backoff=L`, `backoffk=K`; `sets::BuildTable::backoff`,
   `sets::Backoff`). Per species, each table build t keeps L·P(t). The other 1 - L goes, a third each, to t with
   one part changed:
   - its item, by P(i | species, t's attacking class): the species' counts plus alpha (1 team) times the share
     of all species' builds of that class, legal items only;
   - its ability, smoothed the same way;
   - one move (a quarter each), by the species' move count plus alpha times its share of all builds, times a
     pair-co-occurrence lift with each of the three kept, legal moves only. `fresh` (harness `bfN`) adds the N
     best moves the species was never seen with.

   Only the top `items` (6) items and `moves` (4) moves per slot are made, at most `cap` (120) made builds per
   species. With K above 0, L = N / (N + K) per species. Partial reveals need no special code: the worlds'
   checks drop every candidate that contradicts the battle, so the backed-off distribution is conditioned on
   the reveals.
3. **Fitted source weights** (`lookahead@ladderweight=X`, `plainweight=X`, with the existing `seenweight` and
   `opggweight`; `sets::Weigh::ladder`, `plain`; script `bench/python/world_accuracy_fit.py`). For every member
   seen in a battle and every item, ability and move it showed, the harness exports its count in four one-source
   tables of that battle's day: ladder teams' own counts, their live sightings, op.gg teams and CG's plain
   teams. The table is linear in the four weights, so the held-out log-likelihood is
   Σ ln max(Σ θ_s n_s(x) / Σ θ_s n_s, 0.001), with the ladder weight fixed at 1. The weights used on day D are
   fitted (L-BFGS) on the observations of days before D only, and the live weights are used while fewer than
   300 exist. `--kappa` also fits a per-species shrinkage κ toward all species' shares. The harness reads the
   per-day weights with token `fit`.
4. **Their choices as evidence** (`lookahead@choices=T`, `choicebeta=B`; `damage::choice_likelihood`). Each
   world's weight is multiplied, per member drawn from the table, by max(L, 0.05)^T, then all are scaled to sum
   as before. L is a stand-in policy: at each recorded hit of theirs (the battle's damage facts, the newest 4
   per Pokémon, with a verdict), take each of the build's moves' estimated mean damage as a share of our HP
   (capped at 1). A status move counts as good as the move they chose. L is the probability of the chosen move
   under a softmax with sharpness B. A build whose other moves would have done much more than the one they
   chose explains the choice less.
   - **Why not pcsa's network.** Its opponent head is reachable only through CG's scorer contract
     (contracts/SCORER.md sections 3 to 5): `odds` per world root, over 14 actions. The roots, and each world's
     15-request history, are built inside the lookahead search, and Python calls the search through
     `champions_gym` (bench/python/soak_scorer.py replays logs this way). Two things would be needed:
     - Evidence for worlds at decision t: their action at each earlier turn scored under the builds of worlds
       drawn at t. That means re-observing every earlier root with each new world, a new batch builder.
     - Running the search with the network on CPU over 9,871 decisions, which is hours of several threads
       while the live phone run shares this machine.

     Neither fits in a few hours at low load, so the stand-in was used. Nothing in pcsa was run.
5. **A small trained predictor** (`bench/python/world_accuracy_predictor.py`; harness tokens `modelE`,
   `mratioE`, `mitemE`, `sharpE`).
   - **Model.** Logistic regression on 2^17 hashed one-hot features: species; the other five preview species;
     their lead; the revealed item, ability and moves; the turn stage; each crossed with the species. It has
     a softmax over items, a softmax over abilities and a sigmoid per move, trained with Adagrad for 3 epochs
     (torch and numpy from cg-venv; nothing installed).
   - **Training data.** For each battle day D it is retrained from scratch on two sources only: every turn
     decision of the battles of earlier days, labelled with what the battle showed by its end (a move not shown
     is a weak negative, weight 0.3); and the pool's teams first met or dated before D, plus CG's undated
     plain teams, as preview rows with full sets.
   - **Use.** It writes, for each decision of day D, each member's item, ability and move probabilities. The
     harness multiplies each candidate's count by a factor (`worlds::worlds_scaled`, `lookahead::opponent_worlds_scaled`):
     - `modelE`: P(item)·P(ability)·Π odds(move), to the power E;
     - `mratioE`: that over the same product from the table's own shares for the species, so the predictor's
       marginals replace the table's;
     - `mitemE`: `mratioE` on the item and ability only;
     - `sharpE`, a control that learns nothing: the count share to the power E, the table sharpened.
   - Spread class was not modelled: the logs never show it and the harness does not score it.

### Results at 16 worlds (32 where noted)

**1. Coverage.**

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ESS |
|---|---|---|---|---|---|---|---|---|---|
| base (16) | 0.637 | 1.101 | 0.090 | 0.369 | 0.615 | 1.323 | 0.125 | 0.400 | 13.4 (0.84) |
| cover 0.5 | -0.021 ±0.007 | +0.091 ±0.052 | -0.014 ±0.010 | +0.023 ±0.027 | -0.008 ±0.005 | +0.067 ±0.032 | -0.008 ±0.006 | +0.045 ±0.008 | 7.2 (0.45) |
| cover 0.7 | -0.006 ±0.005 | +0.007 ±0.043 | -0.011 ±0.008 | +0.018 ±0.037 | -0.007 ±0.005 | +0.027 ±0.036 | -0.005 ±0.006 | +0.013 ±0.004 | 10.4 (0.65) |
| cover 0.85 | -0.003 ±0.004 | +0.002 ±0.041 | -0.003 ±0.008 | -0.011 ±0.029 | -0.004 ±0.004 | +0.018 ±0.033 | -0.001 ±0.006 | +0.003 ±0.002 | 12.5 (0.78) |
| cover 0.7, floor 0.02 | -0.011 ±0.007 | +0.054 ±0.055 | -0.008 ±0.010 | +0.030 ±0.031 | -0.008 ±0.005 | +0.066 ±0.038 | -0.002 ±0.007 | +0.020 ±0.006 | 9.4 (0.59) |
| cover 1, floor 0.05 (floor only) | -0.002 ±0.004 | -0.005 ±0.036 | -0.006 ±0.007 | +0.016 ±0.028 | +0.000 ±0.003 | +0.013 ±0.019 | +0.001 ±0.003 | +0.002 ±0.002 | 12.7 (0.79) |
| base (32) | 0.637 | 0.994 | 0.065 | 0.362 | 0.612 | 1.222 | 0.100 | 0.399 | 27.3 (0.85) |
| cover 0.7, 32 | -0.002 ±0.004 | +0.002 ±0.031 | -0.007 ±0.006 | -0.010 ±0.017 | +0.001 ±0.003 | -0.023 ±0.022 | -0.010 ±0.004 | +0.004 ±0.003 | 20.6 (0.64) |
| cover 0.85, 32 | -0.001 ±0.003 | -0.003 ±0.019 | -0.003 ±0.004 | +0.009 ±0.021 | +0.000 ±0.003 | -0.027 ±0.020 | -0.008 ±0.004 | +0.000 ±0.001 | 25.4 (0.79) |

- Coverage does what it is meant to do: true items drawn by no world fall from 5.2% to 3.8% (cover 0.5), and
  at 32 worlds from 2.6% to 1.2%.
- The log score does not improve at 16 worlds. A rare build drawn with its small importance weight still
  scores near the floor, while the common builds' weights become noisier. ESS falls from 0.84 to 0.45-0.78 of
  the world count.
- At 32 worlds, T 0.7-0.85 lowers the move log score by 0.02-0.03 (about one standard error) and the move
  p = 0 share by 0.8-1.0 points.
- The brought log score gets worse: the importance weights move weight between completions.
- Cost: none in building the worlds (0.09-0.10 ms per decision).

**2. Backoff.** It closes the table's gaps: true items in no build of the species' table fall from 3.5% to 2.4%
(about a third closed), and with `fresh` 3, alpha 10 and cap 300, true moves fall from 4.3% to 3.6% (a sixth).
Moves new to a species are hard: their median share of all builds is 1.4%, far below the species' own moves,
so even a made build carrying one gets little weight.

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | item in no build | move in no build |
|---|---|---|---|---|---|---|---|---|---|
| backoff 0.5 | +0.000 ±0.003 | -0.024 ±0.025 | -0.004 ±0.005 | -0.006 ±0.058 | -0.002 ±0.004 | -0.002 ±0.030 | -0.001 ±0.006 | 0.024 | 0.043 |
| backoff 0.8 | -0.001 ±0.003 | -0.017 ±0.021 | -0.004 ±0.004 | -0.008 ±0.041 | -0.001 ±0.003 | -0.004 ±0.024 | -0.001 ±0.004 | 0.024 | 0.043 |
| backoff 0.95 | -0.001 ±0.002 | -0.001 ±0.012 | +0.000 ±0.002 | -0.012 ±0.026 | -0.002 ±0.003 | +0.005 ±0.022 | +0.000 ±0.004 | 0.024 | 0.043 |
| backoffk 10 | -0.000 ±0.002 | -0.002 ±0.013 | +0.000 ±0.002 | -0.016 ±0.025 | +0.001 ±0.002 | -0.010 ±0.023 | -0.001 ±0.004 | 0.024 | 0.043 |
| backoff 0.8, fresh 2 | -0.001 ±0.003 | -0.019 ±0.018 | -0.004 ±0.003 | -0.011 ±0.042 | -0.001 ±0.003 | -0.000 ±0.024 | +0.000 ±0.004 | 0.024 | 0.042 |
| backoff 0.8, fresh 3, alpha 10, cap 300 | -0.002 ±0.003 | -0.004 ±0.022 | -0.002 ±0.004 | +0.015 ±0.056 | -0.002 ±0.004 | +0.010 ±0.031 | +0.002 ±0.005 | 0.023 | 0.036 |
| backoff 0.8, fresh 2, alpha 5, 32 worlds | -0.000 ±0.002 | -0.016 ±0.017 | -0.004 ±0.004 | -0.016 ±0.028 | -0.001 ±0.002 | -0.019 ±0.020 | -0.004 ±0.004 | 0.023 | 0.041 |

- In the worlds it changes little. Item log score falls by 0.02 (one standard error), item p = 0 by 0.4 points,
  and mean p costs at most 0.002.
- The builds it makes are rare, so 16 worlds seldom draw them: the "in no build" misses become "undrawn" misses
  (item undrawn 5.2% to 6.2%).
- λ tuned on the first half of the days (battles before 9 Dec): λ 0.5-0.8 best on items, nothing significant.
  On the later half, backoff 0.8 with fresh 2 gives item log -0.003 ±0.024 and move log -0.015 ±0.030.
- Cost: about 50 ms more per table build (once per battle live), and the worlds take 0.20 ms per decision
  instead of 0.10 (more candidates per species).

**3. Fitted source weights.**

| day fitted for | ladder team | sighting | op.gg team | plain team | κ (with `--kappa`) | observations |
|---|---|---|---|---|---|---|
| 4-5 Dec | live (1) | live (5) | live (3) | live (1) | - | fewer than 300 |
| 6 Dec | 1 | 0.00 | 0.03 | 0.04 | 0.00 | 988 |
| 8 Dec | 1 | 0.00 | 0.43 | 0.11 | 0.12 | 2,542 |
| 10 Dec | 1 | 0.00 | 2.11 | 0.17 | 0.10 | 3,525 |
| 12 Dec | 1 | 0.52 | 2.86 | 0.24 | 0.11 | 4,514 |
| 14 Dec | 1 | 1.91 | 3.81 | 0.40 | 0.18 | 6,478 |

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 |
|---|---|---|---|---|---|---|---|
| fit, 16 | -0.008 ±0.004 | +0.025 ±0.033 | +0.001 ±0.006 | +0.007 ±0.027 | +0.001 ±0.004 | +0.032 ±0.030 | +0.006 ±0.005 |
| fit, 32 | -0.007 ±0.003 | +0.026 ±0.026 | +0.003 ±0.005 | -0.008 ±0.010 | +0.004 ±0.003 | +0.026 ±0.020 | +0.005 ±0.004 |
| fit with κ, backoff 0.8 | -0.009 ±0.004 | +0.008 ±0.034 | -0.003 ±0.006 | +0.015 ±0.032 | +0.001 ±0.004 | +0.027 ±0.032 | +0.005 ±0.005 |

- The fitted weights drift. Early on they put nearly everything on the ladder teams' own counts. As the
  sightings pile up, their weight rises (0 to 1.9 against the live 5), op.gg settles near 3.8 (live 3) and
  CG's plain teams near 0.4 (live 1).
- Scored in the worlds, the fitted weights are slightly worse than the live ones (item mean p -0.008 ±0.004),
  for two reasons. A fit on the past lags a drifting optimum. And the fit's objective, each battle's parts
  before any reveal, is not the harness's score, which conditions on the reveals.
- The shrinkage κ comes out near 0.1 teams, almost none, so per-species shrinkage toward all species' shares
  is not supported by the data.
- The live 7 Dec choice (5 and 3) stands.

**4. Their choices (stand-in policy).**

| config | item mean p | item log | ability log | move mean p | move log | brought log | ESS |
|---|---|---|---|---|---|---|---|
| choices 0.5 | +0.000 ±0.000 | -0.001 ±0.001 | +0.001 ±0.001 | -0.000 ±0.000 | +0.002 ±0.001 | +0.001 ±0.001 | 13.2 (0.83) |
| choices 1 | +0.000 ±0.001 | +0.000 ±0.003 | +0.002 ±0.002 | -0.001 ±0.001 | +0.006 ±0.003 | +0.003 ±0.002 | 12.8 (0.80) |
| choices 2 | +0.000 ±0.002 | +0.005 ±0.006 | +0.005 ±0.006 | -0.002 ±0.002 | +0.021 ±0.006 | +0.008 ±0.004 | 12.0 (0.75) |
| choices 2, beta 20 | +0.000 ±0.002 | +0.009 ±0.007 | +0.007 ±0.008 | -0.002 ±0.002 | +0.029 ±0.008 | +0.011 ±0.005 | 12.0 (0.75) |
| choices 2, 32 worlds | -0.001 ±0.002 | +0.014 ±0.009 | +0.001 ±0.004 | -0.001 ±0.001 | +0.018 ±0.007 | +0.004 ±0.002 | 24.3 (0.76) |

- The stand-in makes the moves slightly worse, and more so the harder it is pushed (move log +0.02 to +0.03 at
  T 2, beyond noise). It never changes p = 0, since it only reweights the worlds drawn.
- Their move choices are not well explained by "the most damage now". A build whose unrevealed move would have
  hit harder is not less likely: players switch-predict, set up and keep coverage moves for other targets.
- The evidence is also thin. Only hits with a damage verdict count, at most the newest 4 per Pokémon.
- A policy that knows the game (pcsa's opponent head, top-1 50% on held-out rows) is the version worth
  building, as a CG-side batch of earlier roots per world. That is the plumbing described above.
- Cost: none measurable (0.09 ms per decision).

**5. Trained predictor.**

| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | item undrawn |
|---|---|---|---|---|---|---|---|---|
| model 0.5 (product) | +0.081 ±0.012 | +0.056 ±0.085 | +0.036 ±0.014 | +0.026 ±0.046 | +0.052 ±0.007 | +0.198 ±0.053 | +0.054 ±0.009 | 0.088 |
| model 1 (product) | +0.091 ±0.015 | +0.218 ±0.103 | +0.069 ±0.017 | +0.047 ±0.056 | +0.065 ±0.009 | +0.327 ±0.062 | +0.083 ±0.010 | 0.121 |
| sharp 0.25 (control) | +0.012 ±0.005 | +0.027 ±0.050 | +0.008 ±0.009 | +0.017 ±0.036 | +0.006 ±0.004 | +0.059 ±0.032 | +0.011 ±0.006 | 0.060 |
| sharp 0.5 (control) | +0.020 ±0.006 | +0.072 ±0.055 | +0.018 ±0.010 | +0.050 ±0.053 | +0.011 ±0.004 | +0.110 ±0.033 | +0.022 ±0.006 | 0.069 |
| ratio 0.5 (all fields) | +0.051 ±0.013 | +0.009 ±0.085 | +0.019 ±0.014 | +0.039 ±0.054 | +0.004 ±0.009 | +0.057 ±0.047 | +0.012 ±0.007 | 0.070 |
| ratio 0.5, item and ability only | +0.051 ±0.011 | -0.062 ±0.078 | +0.005 ±0.012 | +0.012 ±0.048 | +0.002 ±0.004 | +0.033 ±0.034 | +0.006 ±0.006 | 0.057 |
| ratio 0.75, item and ability only | +0.060 ±0.014 | -0.007 ±0.090 | +0.020 ±0.014 | +0.011 ±0.052 | +0.002 ±0.005 | +0.054 ±0.040 | +0.010 ±0.007 | 0.071 |
| ratio 0.5, item and ability only, 32 | +0.050 ±0.009 | -0.032 ±0.052 | +0.011 ±0.008 | +0.005 ±0.040 | +0.004 ±0.003 | +0.006 ±0.025 | +0.002 ±0.005 | |

- **Mean p is not a proper score.** Any sharpening of the worlds toward the likeliest item raises it. The
  product forms (`model`) multiply the table's counts by a predictor that already knows each species' item
  shares, so they sharpen twice. They raise mean p a lot (+0.08 to +0.09 items) but raise p = 0 and the log
  score even more.
- The control `sharp` shows the size of pure sharpening: +0.012 item mean p at E 0.25, for a worse log score.
- **The predictor knows something about items.** Its item and ability marginals in place of the table's
  (`ratio … item and ability only`, E 0.5) raise item mean p by +0.051 ±0.011, four times the control, at an
  equal or better log score (-0.062 ±0.078) and nearly the same p = 0.
- It gets better with data. E was chosen on the first half of the days (battles before 9 Dec), where mean p
  rose +0.028 ±0.014 (log -0.026). On the later half it gives +0.067 ±0.016 (log -0.086 ±0.117).
- Its move predictions do not help: only the moves shown are labels, so it learns "shown by the end", not
  "held".
- Cost: 0.11 ms per decision in the harness. The predictor runs in Python, offline: about 30 s to retrain for
  all eleven days, 2 threads.

### The best combination

1 + 2 + 5 (`mitem0.5+cov0.85+bo0.8+bf2`): the predictor's item and ability marginals, coverage at 0.85,
backoff 0.8 with fresh 2. Adding 3 (fitted weights) or 4 (choices 0.5) does not help.

| worlds | config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ESS |
|---|---|---|---|---|---|---|---|---|---|---|
| 16 | best | +0.048 ±0.011 | -0.081 ±0.072 | -0.003 ±0.011 | -0.016 ±0.061 | -0.001 ±0.005 | +0.013 ±0.036 | -0.001 ±0.006 | +0.002 ±0.003 | 12.1 (0.75) |
| 16 | best + fit | +0.047 ±0.011 | -0.099 ±0.072 | -0.009 ±0.011 | -0.004 ±0.064 | +0.003 ±0.005 | +0.027 ±0.035 | +0.000 ±0.006 | +0.002 ±0.003 | 12.0 (0.75) |
| 16 | best + choices 0.5 | +0.047 ±0.011 | -0.080 ±0.072 | -0.003 ±0.011 | -0.015 ±0.062 | -0.002 ±0.005 | +0.015 ±0.036 | -0.001 ±0.006 | +0.002 ±0.003 | 11.9 (0.74) |
| 32 | best | +0.049 ±0.009 | -0.083 ±0.053 | -0.003 ±0.009 | -0.017 ±0.058 | +0.003 ±0.004 | -0.022 ±0.028 | -0.008 ±0.005 | -0.001 ±0.002 | 24.5 (0.77) |
| 64 | best | +0.048 ±0.009 | -0.077 ±0.045 | -0.006 ±0.007 | -0.031 ±0.051 | +0.003 ±0.003 | -0.005 ±0.021 | -0.007 ±0.004 | -0.001 ±0.002 | 49.3 (0.77) |
| 16 | best, later half of the days | +0.068 ±0.014 | -0.119 ±0.107 | -0.003 ±0.016 | -0.064 ±0.090 | +0.003 ±0.006 | +0.012 ±0.048 | +0.001 ±0.008 | +0.001 ±0.005 | 12.0 (0.75) |

Without the predictor, the best that `lookahead` can run today is 32 worlds with `cover=0.85`, optionally with
`backoff=0.8`. Against 32 worlds alone it gives move log -0.021 to -0.027 (±0.020-0.024) and move p = 0 -0.8
points, at an ESS of 0.76-0.79.

### Summary

- **The world count is still the largest lever.** Going from 16 to 32 worlds lowers item log by 0.107 and move
  log by 0.101. No approach here comes near that at a fixed count.
- **The one clear new signal is the predictor's items.** It raises item mean p by +0.05 (+0.07 on the later
  days, growing with data) without hurting the log score. Using it live means porting a small linear model
  (hashed features, three heads) to Rust or calling it from Python. It is a baseline for what pcsa's network
  could do with an item head.
- **Coverage trades ESS for fewer zero-probability misses.** At 32 worlds it is a small gain on moves. At 16
  worlds it is neutral.
- **Backoff, fitted weights and the choices stand-in do not pay at 16 worlds.** Backoff closes a third of the
  table's item gap, but the builds it adds are too rare to be drawn.
- **Recommendation: no live change.** If anything goes to a tower match first, take
  `worlds=32,cover=0.85` (with or without `backoff=0.8`) against `worlds=32`, to see whether the move gain and
  the lower ESS show in play.

### Leaks

- The bring rates file was counted over all battles (as in phase 1), so "brought" stays optimistic in every
  configuration.
- A kept team's build shares and `confirmed` parts may have been revised after a later sighting (phase 1).
  The predictor's pool rows read those same sets.
- The predictor's exponent E, backoff's λ and coverage's T were chosen by looking at these battles. E and λ were
  chosen on the first half of the days, and the later half is reported for them. T's table is in-sample.
- The fitted weights and the predictor use only days before the scored battle. The battle's day is its UTC
  day, so a battle late on day D-1 (local time) can share D's UTC date. Same-day battles are excluded, as in
  phase 1.

### Checks that option-off is unchanged

Every new path is off by default:
- `cover`, `coverfloor` and `choices` are 0 in `Checks::NONE`, `ALL` and the defaults.
- `backoff`, `ladderweight` and `plainweight` are None in `Weigh::default()` and in `lookahead::Config`.
- `worlds` is `worlds_scaled` with no scale.

The checks run:
- New: `complete_builds::world_accuracy_options_off_are_as_before`. Over 20 games, the worlds with each option
  off, with `worlds_scaled` given no scale or a scale of 1, are the same as `worlds`, to the Debug print. And
  `cover` 1 with no floor (the counts as the proposal) gives the same builds and the same weights within 1e-9.
  `backoff` with λ 1 keeps the table's builds at their shares and makes none.
- `weighed_table_off_is_the_plain_table` still passes.
- The digest tests (`lookahead`, `scorer_depth`, `world_shares`, `scorer_budget`, `scorer_playouts`) print, to
  the line, the same results as phase 1's run of this branch at 90a10f6. That includes the 14 tests that fail
  there on the dev21 pool's re-pinning, which is on main and not on this branch.
- `evidence`, `world_quality` and `complete_builds` pass.

### To run phase 2 again

```
source tools/build/env.sh
R=C:/Users/<name>/Code/pcsa/output/runs B=C:/Users/<name>/Code/pcsa/assets/sets/lookahead_brings.json
# the export, once (base scores too)
CG_PCSA_RUNS=$R CG_ACC_BRINGS=$B CG_ACC_CONFIGS=base,base+w32 CG_ACC_OUT=base.tsv CG_ACC_EXPORT=export.tsv \
  cargo test --offline --release -p env --test world_accuracy -- --ignored world_accuracy --nocapture
# 3 and 5, offline (cg-venv: numpy, torch)
cg-venv/Scripts/python.exe bench/python/world_accuracy_fit.py export.tsv fit.tsv
cg-venv/Scripts/python.exe bench/python/world_accuracy_predictor.py export.tsv model.jsonl
# any configurations, then the deltas
CG_PCSA_RUNS=$R CG_ACC_BRINGS=$B CG_ACC_FIT=fit.tsv CG_ACC_MODEL=model.jsonl CG_ACC_OUT=acc.tsv \
CG_ACC_CONFIGS=base,cov0.85,bo0.8+bf2,fit,ch1,mitem0.5,mitem0.5+cov0.85+bo0.8+bf2,base+w32,cov0.85+w32 \
  cargo test --offline --release -p env --test world_accuracy -- --ignored world_accuracy --nocapture
python bench/python/world_accuracy_deltas.py base acc.tsv --gaps
```

New tokens (`+`-joined as before):

| token | meaning |
|---|---|
| `covT`, `cfF` | `cover` T, `coverfloor` F |
| `chT`, `cbB` | `choices` T, `choicebeta` B |
| `boL`, `bkK`, `baA`, `biN`, `bmN`, `bfN`, `bcN` | `backoff` λ, per-species K, alpha, items, moves, fresh moves, cap |
| `lwX`, `pwX` | `ladderweight`, `plainweight` |
| `fit` | the per-day source weights of `CG_ACC_FIT` (and its κ as `backoffk` with a `bo` token) |
| `modelE`, `mratioE`, `mitemE`, `sharpE` | the predictor of `CG_ACC_MODEL` as a product, as a ratio to the table's marginals, the ratio on the item and ability only; the sharpening control |

The whole set of runs above takes a few minutes on one thread. The output gains a field `ess` (n: decisions;
sum p: the ESS; sum log: the ESS over the world count).


## Phase 3: build predictors (14 Dec 2026)

The owner asked for a stronger model of each opposing member's build at every decision, with the battle's
evidence as features, measured with the same harness. The work ran under a hard time limit, so the scope was
cut: the trees model against the logistic baseline, standalone and in the worlds (items and abilities). **Not
done:** the MLP with species embeddings, pretraining on simulated games, a spread/nature target, a trees model
for moves, and ablations beyond one (evidence on/off). Nothing live changes.

### Dataset

`world_accuracy` with `CG_ACC_EXPORT` now also writes one `ev` row per (decision, opposing member seen by the
end) (`export_evidence`), computed from the Battle as a live decision has it:
- our active's species, the member's fact bits (`facts.mons`: choice lock, the entry announcements, Leftovers,
  Life Orb, Rocky Helmet, Sitrus, Sash), whether it Mega Evolved, its HP percent, its entries;
- damage: for each recorded damage fact with a verdict (`damage::range`), ln(HP taken / the estimate's mid roll)
  against the time-split table's most common build for the species, and against that build with no item; the
  means for its hits on ours and for ours on it, and their counts;
- speed: per speed fact, ln(our speed / its speed with neutral nature and no points in the fact's context:
  stage, status, weather, terrain, Tailwind); the highest among turns it moved first, the lowest among turns it
  moved second, their counts, and ln of its fastest raw speed (+Spe, 32 points) over the neutral one.

Sizes (1,044 battles, 9,871 decisions): 27,934 (decision, member) rows over 2,878 members seen. Labels shown by
the end: item 15,886 rows (1,542 members), of which 5,844 scored (not yet shown at the decision); ability 8,326
(848 members), 2,813 scored; moves 49,107 move labels (1.57 shown per member). 16,149 rows have a damage fact,
11,933 a speed fact. Plus 11,310 pool members as preview-only rows (marked `pool`), those first met or dated
before the scored day and CG's undated plain teams.

**Label bias.** A field counts only if the battle showed it. Items show more often when they act (berries,
Sash, Life Orb, Choice items seen through a lock are not shown), so the item labels lean to items with rows.
Abilities show mostly when they announce. Shown moves are the moves used, so a move head learns "used by the
end", not "held": the logistic model's move probabilities score -0.253 mean p and +0.78 log against the table
standalone (below). That is why no move head was trained for the trees.

### Models (retrained per battle day D on days before D only)

- (a) `lr`: the phase 2 logistic model, unchanged (`world_accuracy_predictor.py`).
- (b) `gb`: LightGBM 4.7.0 (installed into cg-venv with pip; nothing else), `bench/python/world_accuracy_builds.py`.
  One multiclass model per head (item, ability), classes with at least 3 training counts. Each row's
  `init_score` is ln of the species' smoothed prior (counts per member and battle, plus the pool members, with
  one pseudo-count spread by the global shares), so the trees learn corrections to the table-like prior from:
  stage, turn, the lead's and our active's species, revealed item, ability and move count, `pool`, and the
  evidence above. 60 rounds, learning rate 0.05, 15 leaves, at least 40 rows per leaf, L2 5, 3 threads.
  `gb30`: 30 rounds. `gbnoev`: no evidence columns (our species kept). The first day (fewer than 500 rows
  before it) gets no prediction.
- `blend`: the mean of `lr`'s and `gb`'s item and ability distributions.

### Standalone (`bench/python/world_accuracy_standalone.py`)

Each field not shown at the decision and shown by the end. Reference: the time-split live table's share of the
truth for the species (the export's `obs` rows). It is **not** conditioned on the decision's reveals (the
harness's worlds are), so it is a weaker reference than the worlds. Mean p / log score / p = 0, ±2 SE clustered by
battle; decisions every model covers (5,670 item, 2,678 ability samples).

| field | stage | reference | lr - ref | gb - ref | gb30 - ref | gbnoev - ref | blend - ref |
|---|---|---|---|---|---|---|---|
| item | 1-3 | 0.592 / 0.958 / 0.029 | -0.012 ±0.016 / +0.169 ±0.064 | +0.049 ±0.010 / +0.036 ±0.047 | +0.042 ±0.008 / +0.005 ±0.041 | +0.040 ±0.010 / +0.036 ±0.045 | +0.018 ±0.011 / -0.009 ±0.046 |
| item | 4-8 | 0.604 / 0.959 / 0.033 | -0.022 ±0.023 / +0.251 ±0.108 | +0.061 ±0.016 / +0.040 ±0.074 | +0.051 ±0.013 / +0.006 ±0.064 | +0.048 ±0.016 / +0.059 ±0.072 | +0.019 ±0.017 / +0.014 ±0.075 |
| item | 9+ | 0.636 / 0.827 / 0.040 | -0.012 ±0.076 / +0.259 ±0.268 | +0.096 ±0.036 / -0.115 ±0.102 | +0.079 ±0.028 / -0.119 ±0.089 | +0.085 ±0.034 / -0.105 ±0.103 | +0.042 ±0.046 / -0.086 ±0.113 |
| item | all | 0.599 / 0.949 / 0.031 | -0.015 ±0.019 / +0.203 ±0.080 | +0.056 ±0.012 / +0.026 ±0.052 | +0.048 ±0.010 / -0.004 ±0.046 | +0.046 ±0.012 / +0.034 ±0.051 | +0.020 ±0.013 / -0.007 ±0.053 |
| ability | all | 0.887 / 0.283 / 0.019 | -0.099 ±0.024 / +0.243 ±0.081 | +0.029 ±0.011 / -0.037 ±0.042 | +0.020 ±0.009 / -0.033 ±0.036 | +0.026 ±0.011 / -0.034 ±0.040 | -0.035 ±0.015 / +0.040 ±0.043 |
| move (lr only) | all | 0.593 / 1.022 / 0.044 | -0.253 ±0.011 / +0.778 ±0.051 | | | | |

p = 0 changes are within ±0.02 everywhere (models give every class some mass). Standalone, the trees raise mean
p on items by +0.05 and on abilities by +0.03 with an equal log score; the logistic model alone is worse than
the reference on the log score (its value in the worlds comes from the ratio to the table, which cancels its
miscalibration).

### In the worlds (harness, against `base` at the same world count)

`mionlyE`: the predictor's item over the table's item marginal, to the power E (new token); `mitemE`: item and
ability (phase 2); `mratioE`: with moves (for `gb`, which has no move head, this divides by the table's move odds
and is not a valid configuration).

| model | worlds | config | item mean p | item log | item p=0 | ability log | move log |
|---|---|---|---|---|---|---|---|
| lr | 16 | mionly0.25 | +0.030 ±0.006 | -0.068 ±0.049 | -0.001 ±0.008 | +0.038 ±0.041 | +0.020 ±0.030 |
| lr | 16 | mionly0.5 | +0.048 ±0.011 | -0.079 ±0.072 | +0.001 ±0.011 | +0.006 ±0.034 | +0.024 ±0.034 |
| lr | 16 | mionly0.75 | +0.056 ±0.013 | -0.025 ±0.087 | +0.014 ±0.014 | +0.026 ±0.037 | +0.038 ±0.040 |
| lr | 16 | mitem0.5 | +0.051 ±0.011 | -0.062 ±0.078 | +0.005 ±0.012 | +0.012 ±0.048 | +0.033 ±0.034 |
| lr | 16 | mratio0.5 (moves too) | +0.051 ±0.013 | +0.009 ±0.085 | +0.019 ±0.014 | +0.039 ±0.054 | +0.057 ±0.047 |
| gb | 16 | mionly0.25 | +0.022 ±0.005 | -0.029 ±0.044 | +0.003 ±0.007 | +0.009 ±0.024 | +0.020 ±0.027 |
| gb | 16 | mionly0.5 | +0.037 ±0.007 | -0.035 ±0.062 | +0.007 ±0.010 | +0.018 ±0.035 | +0.027 ±0.031 |
| gb | 16 | mionly0.75 | +0.047 ±0.009 | -0.003 ±0.067 | +0.016 ±0.011 | +0.014 ±0.030 | +0.038 ±0.031 |
| gb | 16 | mitem0.5 | +0.039 ±0.007 | -0.040 ±0.062 | +0.006 ±0.010 | -0.007 ±0.043 | +0.023 ±0.030 |
| gb30 | 16 | mitem0.5 | +0.030 ±0.006 | -0.025 ±0.051 | +0.006 ±0.009 | -0.010 ±0.039 | +0.016 ±0.028 |
| blend | 16 | mionly0.5 | +0.042 ±0.007 | -0.084 ±0.062 | +0.000 ±0.010 | +0.009 ±0.034 | +0.021 ±0.029 |
| blend | 16 | mitem0.5 | +0.044 ±0.007 | -0.081 ±0.063 | +0.001 ±0.011 | -0.017 ±0.043 | +0.015 ±0.030 |
| lr | 32 | mionly0.5 | +0.048 ±0.009 | -0.051 ±0.046 | +0.007 ±0.007 | +0.009 ±0.025 | +0.002 ±0.023 |
| lr | 32 | mitem0.5 | +0.050 ±0.009 | -0.032 ±0.052 | +0.011 ±0.008 | +0.005 ±0.040 | +0.006 ±0.025 |
| gb | 32 | mionly0.5 | +0.036 ±0.006 | +0.006 ±0.046 | +0.015 ±0.008 | -0.004 ±0.010 | +0.011 ±0.022 |
| gb | 32 | mitem0.5 | +0.035 ±0.006 | +0.012 ±0.046 | +0.016 ±0.008 | -0.030 ±0.025 | +0.009 ±0.023 |
| gb30 | 32 | mitem0.5 | +0.030 ±0.005 | -0.003 ±0.040 | +0.012 ±0.007 | -0.029 ±0.015 | +0.000 ±0.020 |
| blend | 32 | mionly0.5 | +0.040 ±0.006 | -0.046 ±0.038 | +0.009 ±0.007 | +0.003 ±0.023 | -0.000 ±0.020 |
| blend | 32 | mitem0.5 | +0.041 ±0.006 | -0.045 ±0.040 | +0.009 ±0.007 | -0.016 ±0.033 | -0.004 ±0.018 |

Later battles only (index 520 and up, about the second half in time), 16 worlds, `mionly0.5`: lr +0.069 ±0.017 /
-0.119 ±0.116; gb +0.047 ±0.012 / -0.038 ±0.098; gb30 +0.032 ±0.010 / -0.018 ±0.073; blend +0.054 ±0.012 / -0.100
±0.102 (item mean p / log). E was not tuned on early days in this phase: 0.5 is phase 2's choice, and the E sweep
above is in-sample.

### What drives it

LightGBM gain on the last day's models: item: lead species 17,042; fastest/neutral speed ratio 7,285 (a
numeric stand-in for the species' base Speed); species 5,277; stage 4,200; our species 2,946; turn 2,812; HP
1,218; damage on it vs the item-less reference 600 and vs the reference 571; entries 568; then the pool flag,
revealed move count, fact bits 13 (Sitrus), speed upper bound, fact bit 8, speed lower bound, their damage ratio.
Ability: speed ratio 1,876, lead 1,339, species 776, turn 711, stage 569, ours 398.

- The trees lean on **who is on the field and when** (lead, our species, stage, turn), not on the evidence.
- The evidence ablation (`gbnoev`) costs only +0.010 item mean p and -0.008 log (within noise), more in turns
  9+ (+0.011 mean p), where more damage and speed facts exist. The damage ratios and speed bounds are the
  evidence features the trees use most, but their gain is small.
- In the worlds the evidence matters even less: the worlds' own checks (damage, speed, item facts) already
  condition on the same evidence, so the predictor's item shares and the checks overlap.

### Pretraining on simulated games

Not done (cut for time).

### Costs

`gb`: 18 s training and 4.7 s prediction for all ten days together (3 threads, low priority), about 0.5 ms per
(decision, member) to predict in batch. `lr`: about 32 s for eleven days, 2 threads. The export is about 8 s
(1,044 battles). In the harness, the factor costs about 0.01 ms per decision.

### Leaks

- The brings file is not a feature. It reaches only the harness's "brought" field, as before.
- The pool's revised shares and `confirmed` parts reach the pool rows (as in phase 2) and the damage reference
  (the time-split table's most common build, whose parts may have been revised later).
- The trees' hyperparameters and the strength E were set while looking at these battles (in-sample); 60 vs 30
  rounds is the only choice compared.
- Training uses only days before the scored battle's UTC day, as in phase 2.

### Conclusion

- **Best model: the blend of lr and gb** at `mionly0.5` (item only): item log -0.084 ±0.062 at 16 worlds,
  -0.046 ±0.038 at 32, with mean p +0.04 and p = 0 unchanged. The trees alone are no better than the logistic
  model in the worlds, though they are better standalone.
- **None beats 32 worlds alone** (item log -0.107 ±0.054, move log -0.101 ±0.026 against 16 worlds). No model
  improves moves.
- **Use live:** the trees are a LightGBM model of a few hundred trees per head: a Rust port would read the
  dumped model (`Booster.dump_model` JSON) and walk the trees, with the features as `export_evidence` computes
  them from the Battle (they are all Battle state) and the species prior from the table; or the session calls
  Python once per decision (about 1 ms per member in batch, more per call). Either needs a daily retrain. Given
  the gain, no live change is recommended.

### To run phase 3 again

```
source tools/build/env.sh
R=C:/Users/<name>/Code/pcsa/output/runs B=C:/Users/<name>/Code/pcsa/assets/sets/lookahead_brings.json
CG_PCSA_RUNS=$R CG_ACC_BRINGS=$B CG_ACC_CONFIGS=base CG_ACC_OUT=base.tsv CG_ACC_EXPORT=export.tsv \
  cargo test --offline --release -p env --test world_accuracy -- --ignored world_accuracy --nocapture
P=cg-venv/Scripts/python.exe   # numpy, torch, lightgbm 4.7.0
$P bench/python/world_accuracy_predictor.py export.tsv lr.jsonl
$P bench/python/world_accuracy_builds.py export.tsv gb            # gb.jsonl, gb.std.tsv, gb.imp.tsv
$P bench/python/world_accuracy_builds.py export.tsv gbnoev --noev
$P bench/python/world_accuracy_standalone.py export.tsv lr=lr.jsonl gb=gb.jsonl gbnoev=gbnoev.jsonl
CG_PCSA_RUNS=$R CG_ACC_BRINGS=$B CG_ACC_MODEL=gb.jsonl CG_ACC_OUT=acc-gb.tsv \
CG_ACC_CONFIGS=base,mionly0.5,mitem0.5,base+w32,mionly0.5+w32,mitem0.5+w32 \
  cargo test --offline --release -p env --test world_accuracy -- --ignored world_accuracy --nocapture
$P bench/python/world_accuracy_deltas.py base acc-gb.tsv --only=base,mionly0.5,mitem0.5
$P bench/python/world_accuracy_deltas.py base+w32 acc-gb.tsv --only=base+w32,mionly0.5+w32,mitem0.5+w32
```

The blend is the mean of the two files' item and ability distributions per (battle, decision, slot). Feature
files hold battle indices only and stay outside the repository.
