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
